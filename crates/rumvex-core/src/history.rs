//! Histórico de sessão: transforma a saída do terminal em texto limpo e entrega a quem grava,
//! sem nunca segurar o terminal (ADR-0006).
//!
//! - [`TextCleaner`]: bytes do terminal → linhas de texto (sem cores, sem `--More--`, com o que
//!   foi apagado por backspace já apagado).
//! - [`HistoryTap`]: liga, desliga e alimenta a gravação de uma sessão, numa thread própria.
//! - [`HistorySink`]: embrulha o sink da sessão. O lote vai **primeiro** para a tela.
//!
//! O que o usuário digita não passa por aqui; o que aparece é o eco do equipamento.

use std::borrow::Cow;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use crate::prompt::LOGIN_WORDS;
use crate::session::{OutputSink, SessionEnd};

/// Linha maior que isto é quebrada: `ESC[999999C` de um equipamento hostil não aloca memória.
const MAX_COL: usize = 4096;
/// Maior salto do cursor (acima da largura de qualquer janela).
const MAX_JUMP: usize = 512;
const MAX_PARAMS: usize = 64;
/// Sequência de texto (OSC, DCS…) sem fim: depois disto, volta ao texto normal.
const MAX_STRING: usize = 4096;
/// Saída esperando a gravação. Acima disso, descarta e marca no histórico.
const MAX_QUEUED: usize = 8 * 1024 * 1024;
/// De quanto em quanto tempo o que já chegou vai para o disco.
const FLUSH_INTERVAL: Duration = Duration::from_secs(5);

const FULL_SCREEN: &str = "[programa de tela cheia: conteúdo não guardado]";
const PAUSED: &str = "[o histórico ficou desligado neste ponto]";
const DROPPED: &str = "[parte da saída não foi guardada: chegou mais rápido do que a gravação]";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Esc {
    None,
    Start,
    /// `ESC ( B` e parecidos: falta o byte final.
    Charset,
    Csi,
    /// OSC, DCS, APC, PM e SOS: texto até BEL ou `ESC \`.
    Text,
    StringEnd,
}

/// Desenha a saída como o terminal faria, uma linha por vez, e devolve as linhas prontas.
#[derive(Debug)]
pub struct TextCleaner {
    line: Vec<char>,
    col: usize,
    esc: Esc,
    params: String,
    string_len: usize,
    /// Caractere UTF-8 cortado entre dois lotes.
    partial: Vec<u8>,
    full_screen: bool,
    out: Vec<String>,
}

impl Default for TextCleaner {
    fn default() -> Self {
        Self::new()
    }
}

impl TextCleaner {
    pub fn new() -> Self {
        Self {
            line: Vec::new(),
            col: 0,
            esc: Esc::None,
            params: String::new(),
            string_len: 0,
            partial: Vec::new(),
            full_screen: false,
            out: Vec::new(),
        }
    }

    /// Processa um lote e devolve as linhas que terminaram nele.
    pub fn feed(&mut self, bytes: &[u8]) -> Vec<String> {
        for &b in bytes {
            self.push(b);
        }
        std::mem::take(&mut self.out)
    }

    /// Fim da sessão: a linha que ficou sem quebra (normalmente o prompt).
    pub fn finish(&mut self) -> Vec<String> {
        self.end_line();
        std::mem::take(&mut self.out)
    }

    /// Joga fora o que está à direita do cursor: pode ser resto do login (`Username: …\rSW#`).
    fn drop_after_cursor(&mut self) {
        self.line.truncate(self.col);
    }

    fn push(&mut self, b: u8) {
        // CAN e SUB cancelam qualquer sequência.
        if matches!(b, 0x18 | 0x1a) {
            self.esc = Esc::None;
            return;
        }
        self.esc = match self.esc {
            Esc::None if b == 0x1b => Esc::Start,
            Esc::None => {
                self.text(b);
                Esc::None
            }
            Esc::Start => match b {
                b'[' => {
                    self.params.clear();
                    Esc::Csi
                }
                b']' | b'P' | b'_' | b'^' | b'X' => {
                    self.string_len = 0;
                    Esc::Text
                }
                0x20..=0x2f => Esc::Charset,
                0x1b => Esc::Start,
                b'c' => {
                    self.full_screen = false;
                    Esc::None
                }
                _ => Esc::None,
            },
            Esc::Charset if (0x20..=0x2f).contains(&b) => Esc::Charset,
            Esc::Charset => Esc::None,
            Esc::Csi => match b {
                0x40..=0x7e => {
                    self.csi(b);
                    Esc::None
                }
                0x1b => Esc::Start,
                // Como no terminal: quebra de linha no meio da sequência vale.
                0x00..=0x1f => {
                    self.text(b);
                    Esc::Csi
                }
                _ if self.params.len() >= MAX_PARAMS => Esc::None,
                _ => {
                    self.params.push(char::from(b));
                    Esc::Csi
                }
            },
            Esc::Text => {
                self.string_len += 1;
                match b {
                    0x07 => Esc::None,
                    0x1b => Esc::StringEnd,
                    _ if self.string_len > MAX_STRING => Esc::None,
                    _ => Esc::Text,
                }
            }
            Esc::StringEnd if b == b'\\' => Esc::None,
            // ESC sem `\`: o texto acabou e outra sequência começou.
            Esc::StringEnd => {
                self.esc = Esc::Start;
                self.push(b);
                self.esc
            }
        };
    }

    fn csi(&mut self, last: u8) {
        if let Some(mode) = self.params.strip_prefix('?') {
            if mode.split(';').any(|m| matches!(m, "47" | "1047" | "1049")) {
                match last {
                    b'h' if !self.full_screen => {
                        self.end_line();
                        self.out.push(FULL_SCREEN.to_owned());
                        self.full_screen = true;
                    }
                    b'l' => self.full_screen = false,
                    _ => {}
                }
            }
            return;
        }
        if self.full_screen {
            return;
        }
        let first = self.params.split(';').next().unwrap_or("");
        let n = first.parse::<usize>().unwrap_or(1).clamp(1, MAX_JUMP);
        let at = self.col.min(self.line.len());
        match last {
            b'D' => self.col = self.col.saturating_sub(n),
            b'C' => self.col = (self.col + n).min(MAX_COL - 1),
            b'G' => self.col = n - 1,
            b'K' => match first {
                "" | "0" => self.line.truncate(self.col),
                "1" => {
                    let end = (self.col + 1).min(self.line.len());
                    self.line[..end].fill(' ');
                }
                "2" => self.line.clear(),
                _ => {}
            },
            // Apagar e inserir caracteres no meio da linha (edição de comando no bash).
            b'P' => {
                let end = (at + n).min(self.line.len());
                self.line.drain(at..end);
            }
            b'@' if at < self.line.len() => {
                let n = n.min(MAX_COL - at);
                self.line.splice(at..at, std::iter::repeat_n(' ', n));
                self.line.truncate(MAX_COL);
            }
            b'X' => {
                let end = (at + n).min(self.line.len());
                self.line[at..end].fill(' ');
            }
            // Vai para outro lugar da tela ou limpa a tela: o que está na linha fica.
            b'H' | b'f' => self.end_line(),
            b'J' if matches!(first, "2" | "3") => self.end_line(),
            // Do cursor até o fim da tela: inclui o resto da linha (BusyBox usa no backspace).
            b'J' if matches!(first, "" | "0") => self.line.truncate(self.col),
            _ => {}
        }
    }

    fn text(&mut self, b: u8) {
        if b >= 0x80 {
            self.partial.push(b);
            self.decode();
            return;
        }
        // Byte comum depois de um caractere incompleto: o que faltava não vem mais.
        for bad in std::mem::take(&mut self.partial) {
            self.put(latin1(bad));
        }
        match b {
            b'\n' => {
                if !self.full_screen {
                    self.newline();
                }
            }
            b'\r' => self.col = 0,
            0x08 => self.col = self.col.saturating_sub(1),
            b'\t' => self.col = ((self.col / 8 + 1) * 8).min(MAX_COL - 1),
            0x20..=0x7e => self.put(char::from(b)),
            _ => {}
        }
    }

    /// Junta os bytes de um caractere UTF-8. O que não é UTF-8 é lido como Latin-1, comum em
    /// equipamento antigo (`ç`, `ã`).
    fn decode(&mut self) {
        loop {
            let (chars, bad) = match std::str::from_utf8(&self.partial) {
                Ok(text) => (text.chars().next(), None),
                Err(e) if e.error_len().is_none() && self.partial.len() < 4 => return,
                Err(_) => (None, self.partial.first().copied()),
            };
            if let Some(c) = chars {
                self.partial.clear();
                self.put(c);
                return;
            }
            let Some(bad) = bad else { return };
            self.partial.remove(0);
            self.put(latin1(bad));
        }
    }

    fn put(&mut self, c: char) {
        // Controles e marcas de direção (texto que se lê diferente do que é).
        let hidden = c.is_control()
            || matches!(c, '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}');
        if self.full_screen || hidden {
            return;
        }
        if self.col >= MAX_COL {
            self.newline();
        }
        if self.line.len() < self.col {
            self.line.resize(self.col, ' ');
        }
        if self.col < self.line.len() {
            self.line[self.col] = c;
        } else {
            self.line.push(c);
        }
        self.col += 1;
    }

    fn newline(&mut self) {
        let text: String = self.line.iter().collect();
        let text = text.trim_end();
        if !is_pager(text) {
            self.out.push(text.to_owned());
        }
        self.line.clear();
        self.col = 0;
    }

    /// Fecha a linha atual só se houver algo nela.
    fn end_line(&mut self) {
        if self.line.iter().any(|c| *c != ' ') {
            self.newline();
        }
        self.line.clear();
        self.col = 0;
    }
}

fn latin1(b: u8) -> char {
    if b < 0xa0 {
        char::REPLACEMENT_CHARACTER
    } else {
        char::from(b)
    }
}

/// Linha que é só a pausa de paginação, para o equipamento que não a apaga da tela.
fn is_pager(line: &str) -> bool {
    let line = line.trim();
    if line.starts_with("-- [Q quit|") {
        return true;
    }
    let word = line.trim_matches(|c: char| matches!(c, '-' | '<' | '>' | '(' | ')' | ' '));
    word.len() < line.len() && word.eq_ignore_ascii_case("more")
}

const HIDDEN: &str = "[não guardado]";

/// Tira o que foi digitado num pedido de usuário (`Username: xxx`): quem erra o campo digita a
/// senha ali, e o equipamento a repete na tela. Vale para o login que volta no meio da sessão e
/// para outro equipamento aberto a partir deste.
fn hide_login(line: &str) -> Cow<'_, str> {
    // Além de `LOGIN_WORDS`.
    const ASKS: &[&str] = &["user", "user name", "user password", "usuário"];
    // `>>User name: …`
    let start = line.len() - line.trim_start_matches(['>', ' ']).len();
    let Some(at) = line[start..].find([':', '>']).map(|at| start + at) else {
        return Cow::Borrowed(line);
    };
    let (ask, typed) = (&line[start..at], &line[at + 1..]);
    // `User>` também é prompt de fábrica: esconder tiraria todos os comandos.
    let prompt = line[at..].starts_with('>') && ask.eq_ignore_ascii_case("user");
    if typed.trim().is_empty() || prompt {
        return Cow::Borrowed(line);
    }
    let label = ask.to_lowercase();
    // `Enter username`, `Username (1-32 chars)`.
    let label = label.strip_prefix("enter ").unwrap_or(&label);
    let label = label.split('(').next().unwrap_or(label).trim();
    // `SW-LAB-01 login:`; `Last login: Mon…` é texto comum.
    let named = label
        .rsplit_once(' ')
        .is_some_and(|(name, rest)| rest == "login" && !name.ends_with("last"));
    if named || ASKS.contains(&label) || LOGIN_WORDS.contains(&label) {
        Cow::Owned(format!("{} {HIDDEN}", &line[..=at]))
    } else {
        Cow::Borrowed(line)
    }
}

/// Situação do histórico de uma sessão, para a tela.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HistoryStatus {
    Off,
    /// Ligado, esperando reconhecer o prompt (Telnet): ainda não guarda nada.
    Waiting,
    Recording,
    /// Não deu para gravar. O terminal não é afetado.
    Failed,
}

/// A gravação falhou. Sem detalhe: pode ter caminho do usuário.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WriteFailed;

/// Onde as linhas são gravadas.
pub trait HistoryWriter: Send {
    /// `at` = segundos desde 1970 (UTC).
    fn line(&mut self, at: i64, text: &str) -> Result<(), WriteFailed>;
    /// Manda para o disco o que está esperando.
    fn flush(&mut self) -> Result<(), WriteFailed>;
    fn finish(self: Box<Self>) -> Result<(), WriteFailed>;
}

type Opener = dyn Fn() -> Result<Box<dyn HistoryWriter>, WriteFailed> + Send + Sync;
type Notify = dyn Fn(HistoryStatus) + Send + Sync;

enum Msg {
    Output(Vec<u8>, i64),
    Arm,
    Enable { armed: bool },
    Disable,
    End,
}

#[derive(Default)]
struct TapState {
    enabled: bool,
    armed: bool,
    ended: bool,
    tx: Option<Sender<Msg>>,
}

/// Fila entre o terminal e a gravação.
#[derive(Default)]
struct Queue {
    bytes: AtomicUsize,
    dropped: AtomicBool,
    done: Mutex<bool>,
    done_signal: Condvar,
}

/// Gravação de **uma** sessão. Ligar e desligar pode ser feito a qualquer momento.
///
/// Nenhum método espera o disco: a saída vai para uma fila com limite, lida por outra thread.
pub struct HistoryTap {
    state: Mutex<TapState>,
    queue: Arc<Queue>,
    open: Arc<Opener>,
    notify: Arc<Notify>,
}

impl std::fmt::Debug for HistoryTap {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HistoryTap").finish_non_exhaustive()
    }
}

impl HistoryTap {
    /// `armed` = pode guardar desde já. No Telnet começa `false`: o login acontece na tela, e uma
    /// senha digitada no campo de usuário apareceria. [`arm`](Self::arm) libera no primeiro prompt.
    pub fn new(
        armed: bool,
        open: impl Fn() -> Result<Box<dyn HistoryWriter>, WriteFailed> + Send + Sync + 'static,
        notify: impl Fn(HistoryStatus) + Send + Sync + 'static,
    ) -> Self {
        Self {
            state: Mutex::new(TapState {
                armed,
                ..TapState::default()
            }),
            queue: Arc::default(),
            open: Arc::new(open),
            notify: Arc::new(notify),
        }
    }

    fn state(&self) -> MutexGuard<'_, TapState> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn set_enabled(&self, enabled: bool) {
        let mut state = self.state();
        if state.ended || state.enabled == enabled {
            return;
        }
        if enabled && state.tx.is_none() {
            let (tx, rx) = channel();
            let worker = Worker {
                queue: Arc::clone(&self.queue),
                open: Arc::clone(&self.open),
                notify: Arc::clone(&self.notify),
                cleaner: TextCleaner::new(),
                writer: None,
                enabled: false,
                armed: false,
                last_flush: Instant::now(),
            };
            let spawned = std::thread::Builder::new()
                .name("rumvex-history".into())
                .spawn(move || worker.run(&rx));
            if spawned.is_err() {
                (self.notify)(HistoryStatus::Failed);
                return;
            }
            state.tx = Some(tx);
        }
        state.enabled = enabled;
        let armed = state.armed;
        state.send(if enabled {
            Msg::Enable { armed }
        } else {
            Msg::Disable
        });
    }

    /// O prompt do equipamento apareceu: o login terminou.
    pub fn arm(&self) {
        let mut state = self.state();
        if !state.armed {
            state.armed = true;
            state.send(Msg::Arm);
        }
    }

    fn is_enabled(&self) -> bool {
        self.state().enabled
    }

    fn output(&self, bytes: Vec<u8>) {
        let state = self.state();
        if !state.enabled {
            return;
        }
        let len = bytes.len();
        if self.queue.bytes.load(Ordering::Relaxed) + len > MAX_QUEUED {
            self.queue.dropped.store(true, Ordering::Relaxed);
            return;
        }
        self.queue.bytes.fetch_add(len, Ordering::Relaxed);
        state.send(Msg::Output(bytes, now()));
    }

    /// Fim da sessão: grava o que falta (em segundo plano).
    pub fn end(&self) {
        let mut state = self.state();
        if !state.ended {
            state.ended = true;
            state.enabled = false;
            state.send(Msg::End);
        }
    }

    /// Encerrada e com tudo no disco.
    pub fn is_finished(&self) -> bool {
        let state = self.state();
        state.ended
            && (state.tx.is_none()
                || *self
                    .queue
                    .done
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner))
    }

    /// Espera a gravação terminar, até `timeout` (só ao sair do app).
    pub fn wait_finished(&self, timeout: Duration) {
        if self.state().tx.is_none() {
            return;
        }
        let done = self
            .queue
            .done
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let _ = self
            .queue
            .done_signal
            .wait_timeout_while(done, timeout, |done| !*done);
    }
}

impl TapState {
    fn send(&self, msg: Msg) {
        if let Some(tx) = &self.tx {
            let _ = tx.send(msg);
        }
    }
}

struct Worker {
    queue: Arc<Queue>,
    open: Arc<Opener>,
    notify: Arc<Notify>,
    cleaner: TextCleaner,
    writer: Option<Box<dyn HistoryWriter>>,
    enabled: bool,
    armed: bool,
    last_flush: Instant,
}

impl Worker {
    fn run(mut self, rx: &Receiver<Msg>) {
        loop {
            match rx.recv_timeout(FLUSH_INTERVAL) {
                Ok(Msg::Output(bytes, at)) => {
                    self.queue.bytes.fetch_sub(bytes.len(), Ordering::Relaxed);
                    self.output(&bytes, at);
                    if self.last_flush.elapsed() >= FLUSH_INTERVAL {
                        self.flush();
                    }
                }
                Ok(Msg::Arm) => {
                    self.armed = true;
                    self.cleaner.drop_after_cursor();
                    self.start();
                }
                Ok(Msg::Enable { armed }) => {
                    self.enabled = true;
                    self.armed |= armed;
                    self.cleaner = TextCleaner::new();
                    if self.writer.is_some() {
                        self.write(&[PAUSED.to_owned()], now());
                    }
                    self.start();
                }
                Ok(Msg::Disable) => {
                    let rest = self.cleaner.finish();
                    self.write(&rest, now());
                    self.flush();
                    self.enabled = false;
                    (self.notify)(HistoryStatus::Off);
                }
                Err(RecvTimeoutError::Timeout) => self.flush(),
                Ok(Msg::End) | Err(RecvTimeoutError::Disconnected) => break,
            }
        }
        if self.enabled {
            let rest = self.cleaner.finish();
            self.write(&rest, now());
        }
        if let Some(writer) = self.writer.take() {
            let _ = writer.finish();
        }
        (self.notify)(HistoryStatus::Off);
        *self
            .queue
            .done
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = true;
        self.queue.done_signal.notify_all();
    }

    fn start(&mut self) {
        if !self.enabled {
            return;
        }
        if !self.armed {
            (self.notify)(HistoryStatus::Waiting);
            return;
        }
        if self.writer.is_none() {
            match (self.open)() {
                Ok(writer) => self.writer = Some(writer),
                Err(WriteFailed) => {
                    (self.notify)(HistoryStatus::Failed);
                    return;
                }
            }
        }
        (self.notify)(HistoryStatus::Recording);
    }

    fn output(&mut self, bytes: &[u8], at: i64) {
        let lines = self.cleaner.feed(bytes);
        // Antes do prompt, o texto passa pelo limpador (para o prompt não se perder) e é jogado
        // fora.
        if self.armed {
            if self.queue.dropped.swap(false, Ordering::Relaxed) {
                self.write(&[DROPPED.to_owned()], at);
            }
            self.write(&lines, at);
        }
    }

    fn write(&mut self, lines: &[String], at: i64) {
        self.attempt(|writer| {
            lines
                .iter()
                .try_for_each(|line| writer.line(at, &hide_login(line)))
        });
    }

    fn flush(&mut self) {
        self.last_flush = Instant::now();
        self.attempt(|writer| writer.flush());
    }

    /// Falhou: larga a gravação e avisa. Ligar de novo tenta outra vez.
    fn attempt(
        &mut self,
        work: impl FnOnce(&mut Box<dyn HistoryWriter>) -> Result<(), WriteFailed>,
    ) {
        if let Some(writer) = &mut self.writer
            && work(writer).is_err()
        {
            self.writer = None;
            (self.notify)(HistoryStatus::Failed);
        }
    }
}

fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX))
}

/// [`OutputSink`] que entrega tudo ao sink da tela e depois manda uma cópia ao histórico. Largar o
/// sink encerra a gravação, mesmo que a sessão nem tenha chegado a abrir.
pub struct HistorySink {
    inner: Arc<dyn OutputSink>,
    tap: Arc<HistoryTap>,
}

impl std::fmt::Debug for HistorySink {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HistorySink").finish_non_exhaustive()
    }
}

impl HistorySink {
    pub fn new(inner: Arc<dyn OutputSink>, tap: Arc<HistoryTap>) -> Self {
        Self { inner, tap }
    }
}

impl Drop for HistorySink {
    fn drop(&mut self) {
        self.tap.end();
    }
}

impl OutputSink for HistorySink {
    fn output(&self, bytes: Vec<u8>) {
        let copy = self.tap.is_enabled().then(|| bytes.clone());
        self.inner.output(bytes);
        if let Some(copy) = copy {
            self.tap.output(copy);
        }
    }

    fn exited(&self, end: SessionEnd) {
        self.inner.exited(end);
        self.tap.end();
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn limpo(saida: &str) -> Vec<String> {
        limpo_bytes(saida.as_bytes())
    }

    fn limpo_bytes(saida: &[u8]) -> Vec<String> {
        let mut inteiro = TextCleaner::new();
        let mut linhas = inteiro.feed(saida);
        linhas.extend(inteiro.finish());
        // Byte a byte dá o mesmo resultado: o corte entre lotes não importa.
        let mut picado = TextCleaner::new();
        let mut aos_poucos = Vec::new();
        for b in saida {
            aos_poucos.extend(picado.feed(&[*b]));
        }
        aos_poucos.extend(picado.finish());
        assert_eq!(linhas, aos_poucos);
        linhas
    }

    #[test]
    fn tira_cores_titulos_e_charset() {
        assert_eq!(
            limpo("\x1b]0;titulo\x07\x1b[1;32mRTR-LAB-01#\x1b[0m show \x1b(Bver\r\nok\r\n"),
            ["RTR-LAB-01# show ver", "ok"]
        );
        assert_eq!(limpo("\x1bP1;2|abc\x1b\\x\r\n"), ["x"]);
    }

    #[test]
    fn backspace_e_edicao_no_meio_da_linha() {
        assert_eq!(limpo("SW# shw\x08 \x08ow\r\n"), ["SW# show"]);
        // bash: apaga um caractere e insere outro no meio.
        assert_eq!(limpo("$ pinng\x08\x08\x1b[P\r\n"), ["$ ping"]);
        assert_eq!(limpo("$ pig\x08\x1b[1@n\r\n"), ["$ ping"]);
        // BusyBox: apaga até o fim da tela.
        assert_eq!(limpo("$ pingx\x08\x1b[J\r\n"), ["$ ping"]);
        // Seta para cima: volta ao começo e redesenha (MikroTik).
        assert_eq!(
            limpo("[a@RB] > /ip\r[a@RB] > /log\x1b[K\r\n"),
            ["[a@RB] > /log"]
        );
        assert_eq!(
            limpo("[a@RB] > /interface\r[a@RB] > /ip\x1b[K\r\n"),
            ["[a@RB] > /ip"]
        );
    }

    #[test]
    fn pausa_de_paginacao_some() {
        // Cisco: apaga com backspace.
        let bs = "\x08".repeat(10);
        assert_eq!(
            limpo(&format!("a\r\n --More-- {bs}{}{bs}b\r\n", " ".repeat(10))),
            ["a", "b"]
        );
        // Huawei: volta o cursor e cobre com espaços.
        assert_eq!(
            limpo(&format!(
                "a\r\n  ---- More ----\x1b[16D{}\x1b[16Db\r\n",
                " ".repeat(16)
            )),
            ["a", "b"]
        );
        // Não apaga: a linha que é só a pausa sai.
        assert_eq!(limpo("a\r\n--More--\r\nb\r\n"), ["a", "b"]);
        assert_eq!(limpo("a\r\n-- [Q quit|D dump|down]\r\nb\r\n"), ["a", "b"]);
        // Texto de verdade fica.
        assert_eq!(
            limpo("more\r\nno more routes\r\n"),
            ["more", "no more routes"]
        );
    }

    #[test]
    fn acentos_em_utf8_e_latin1() {
        assert_eq!(limpo("configuração ✓\r\n"), ["configuração ✓"]);
        assert_eq!(limpo_bytes(b"conex\xe3o\r\n"), ["conexão"]);
        assert_eq!(limpo_bytes(b"\xe3\xe7x\r\n"), ["ãçx"]);
        assert_eq!(limpo("a\u{202e}b\r\n"), ["ab"]);
    }

    #[test]
    fn tela_cheia_vira_uma_marca() {
        assert_eq!(
            limpo("$ vim x\r\n\x1b[?1049h\x1b[2J~\r\n~\r\n\x1b[?1049l$ ls\r\n"),
            ["$ vim x", FULL_SCREEN, "$ ls"]
        );
    }

    #[test]
    fn saida_hostil_nao_cresce_nem_engole_tudo() {
        let linhas = limpo("\x1b[999999999Cx\r\n");
        assert!(linhas[0].chars().count() <= MAX_COL);
        // Linha sem fim é quebrada.
        let linhas = limpo(&"a".repeat(MAX_COL * 2 + 5));
        assert_eq!(linhas.len(), 3);
        // OSC sem fim: o texto volta a aparecer.
        let linhas = limpo(&format!(
            "\x1b]0;{}\r\nfim\r\n",
            "z".repeat(MAX_STRING + 10)
        ));
        assert_eq!(linhas.last().unwrap(), "fim");
        let presa = format!(
            "\x1b]0;{}\x1b[1{}\r\nfim\r\n",
            "\x1bz".repeat(50),
            "1;".repeat(100)
        );
        assert_eq!(limpo(&presa).last().unwrap(), "fim");
        for (i, saida) in ["\x1b[5P", "\x1b[5X", "\x1b[1K", "\x1b[9@", "\x1b[0G"]
            .iter()
            .enumerate()
        {
            limpo(&format!("{saida}ab\x1b[50C{saida}{i}\r\n"));
        }
    }

    #[test]
    fn linha_vazia_fica_e_prompt_final_tambem() {
        assert_eq!(limpo("a\r\n\r\nb\r\nSW#"), ["a", "", "b", "SW#"]);
    }

    type Gravado = Arc<Mutex<Vec<String>>>;

    struct Memoria {
        linhas: Gravado,
        falha: Arc<AtomicBool>,
        espera: Duration,
    }

    impl HistoryWriter for Memoria {
        fn line(&mut self, _: i64, text: &str) -> Result<(), WriteFailed> {
            std::thread::sleep(self.espera);
            if self.falha.load(Ordering::Relaxed) {
                return Err(WriteFailed);
            }
            self.linhas.lock().unwrap().push(text.to_owned());
            Ok(())
        }
        fn flush(&mut self) -> Result<(), WriteFailed> {
            Ok(())
        }
        fn finish(self: Box<Self>) -> Result<(), WriteFailed> {
            self.linhas.lock().unwrap().push("<fim>".into());
            Ok(())
        }
    }

    #[derive(Default)]
    struct Tela(Mutex<Vec<u8>>);
    impl OutputSink for Tela {
        fn output(&self, bytes: Vec<u8>) {
            self.0.lock().unwrap().extend(bytes);
        }
        fn exited(&self, _: SessionEnd) {}
    }

    struct Cena {
        sink: HistorySink,
        tap: Arc<HistoryTap>,
        tela: Arc<Tela>,
        linhas: Gravado,
        falha: Arc<AtomicBool>,
        avisos: Arc<Mutex<Vec<HistoryStatus>>>,
    }

    fn cena(armed: bool, espera: Duration) -> Cena {
        let linhas: Gravado = Arc::default();
        let falha: Arc<AtomicBool> = Arc::default();
        let avisos: Arc<Mutex<Vec<HistoryStatus>>> = Arc::default();
        let (l, f, a) = (Arc::clone(&linhas), Arc::clone(&falha), Arc::clone(&avisos));
        let tap = Arc::new(HistoryTap::new(
            armed,
            move || {
                Ok(Box::new(Memoria {
                    linhas: Arc::clone(&l),
                    falha: Arc::clone(&f),
                    espera,
                }) as Box<dyn HistoryWriter>)
            },
            move |s| a.lock().unwrap().push(s),
        ));
        let tela: Arc<Tela> = Arc::default();
        Cena {
            sink: HistorySink::new(Arc::clone(&tela) as Arc<dyn OutputSink>, Arc::clone(&tap)),
            tap,
            tela,
            linhas,
            falha,
            avisos,
        }
    }

    impl Cena {
        fn sai(&self, texto: &str) {
            self.sink.output(texto.as_bytes().to_vec());
        }
        fn fim(&self) -> Vec<String> {
            self.sink.exited(SessionEnd {
                code: None,
                connection_lost: false,
            });
            self.tap.wait_finished(Duration::from_secs(10));
            self.linhas.lock().unwrap().clone()
        }
    }

    #[test]
    fn desligado_nao_guarda_nada() {
        let c = cena(true, Duration::ZERO);
        c.sai("SW# show ver\r\n");
        assert!(c.fim().is_empty());
        assert!(!c.tela.0.lock().unwrap().is_empty());
    }

    #[test]
    fn telnet_so_guarda_depois_do_prompt() {
        let c = cena(false, Duration::ZERO);
        c.tap.set_enabled(true);
        // Senha digitada no campo de usuário: o equipamento repete na tela.
        c.sai("Username: S3nhaErrada\r\nPassword: \r\n\r\nSW-LAB-01#");
        c.tap.arm();
        c.sai(" show ver\r\nv1\r\n");
        assert_eq!(c.fim(), ["SW-LAB-01# show ver", "v1", "<fim>"]);
        assert_eq!(
            *c.avisos.lock().unwrap(),
            [
                HistoryStatus::Waiting,
                HistoryStatus::Recording,
                HistoryStatus::Off
            ]
        );
    }

    #[test]
    fn resto_do_login_na_linha_do_prompt_nao_e_guardado() {
        let bs = "\x08".repeat(20);
        for volta in ["\r", bs.as_str()] {
            let c = cena(false, Duration::ZERO);
            c.tap.set_enabled(true);
            c.sai(&format!("Username: S3nhaSecreta{volta}SW-01#"));
            c.tap.arm();
            c.sai("\r\nok\r\n");
            let linhas = c.fim().join("|");
            assert!(!linhas.contains("S3nha"), "{linhas}");
            assert!(!linhas.contains("creta"), "{linhas}");
            assert!(linhas.contains("SW-01#"), "{linhas}");
        }
    }

    #[test]
    fn login_no_meio_da_sessao_tem_o_usuario_escondido() {
        for (linha, esperado) in [
            ("Username: S3nha#1", "Username: [não guardado]"),
            (
                "SW-LAB-02 login: S3nha#1",
                "SW-LAB-02 login: [não guardado]",
            ),
            (
                "LOJA CENTRO 01 login: S3nha#1",
                "LOJA CENTRO 01 login: [não guardado]",
            ),
            ("  User: x", "  User: [não guardado]"),
            ("login> x", "login> [não guardado]"),
            (">>User name: S3nha#1", ">>User name: [não guardado]"),
            ("Enter username: S3nha#1", "Enter username: [não guardado]"),
            (
                "Username (1-32 chars): S3nha#1",
                "Username (1-32 chars): [não guardado]",
            ),
            ("userid: S3nha#1", "userid: [não guardado]"),
            ("User> show version", "User> show version"),
            (">> ", ">> "),
            ("Password: ", "Password: "),
            ("Last login: Mon Dec 21", "Last login: Mon Dec 21"),
            ("Interface: Gi0/1", "Interface: Gi0/1"),
            ("sem pedido", "sem pedido"),
        ] {
            assert_eq!(hide_login(linha), esperado);
        }
    }

    #[test]
    fn desligar_no_meio_para_na_hora_e_deixa_marca() {
        let c = cena(true, Duration::ZERO);
        c.tap.set_enabled(true);
        c.sai("um\r\n");
        c.tap.set_enabled(false);
        c.sai("segredo\r\n");
        c.tap.set_enabled(true);
        c.sai("dois\r\n");
        assert_eq!(c.fim(), ["um", PAUSED, "dois", "<fim>"]);
    }

    #[test]
    fn falha_de_gravacao_avisa_e_o_terminal_segue() {
        let c = cena(true, Duration::ZERO);
        c.falha.store(true, Ordering::Relaxed);
        c.tap.set_enabled(true);
        c.sai("a\r\n");
        c.sai("b\r\n");
        assert!(c.fim().is_empty());
        assert_eq!(*c.tela.0.lock().unwrap(), b"a\r\nb\r\n");
        assert!(c.avisos.lock().unwrap().contains(&HistoryStatus::Failed));
    }

    #[test]
    fn disco_lento_nao_segura_o_terminal() {
        let c = cena(true, Duration::from_millis(300));
        c.tap.set_enabled(true);
        let inicio = Instant::now();
        // 12 MB: passa do teto da fila (8 MB).
        let lote = format!("{}\r\n", "x".repeat(64 * 1024 - 2));
        for _ in 0..192 {
            c.sai(&lote);
        }
        assert!(
            inicio.elapsed() < Duration::from_secs(3),
            "{:?}",
            inicio.elapsed()
        );
        assert_eq!(c.tela.0.lock().unwrap().len(), 192 * 64 * 1024);
        assert!(c.tap.queue.dropped.load(Ordering::Relaxed));
        // Não esvazia a fila (levaria minutos): só confere que descartou em vez de esperar.
    }
}
