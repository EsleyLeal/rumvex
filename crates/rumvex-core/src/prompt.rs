//! Detecção do nome do equipamento pelo prompt (ADR-0003, Fase 2 etapa 5).
//!
//! Depois do login, quase todo equipamento mostra o próprio hostname no prompt. Este módulo
//! reconhece os formatos conhecidos e devolve o nome, que vira a description do host (nunca
//! sobrescreve uma description manual; quem garante isso é o store).
//!
//! Formatos reconhecidos (baseados na documentação/uso comum de cada fabricante; **sem amostra
//! real da frota ainda** — validar na etapa 8):
//!
//! | Fabricante | Exemplos |
//! |---|---|
//! | Cisco IOS/IOS-XE/NX-OS, Datacom, Intelbras, Raisecom, Fiberhome (switch) | `NOME>` `NOME#` `NOME(config-if)#` |
//! | Cisco IOS-XR | `RP/0/RSP0/CPU0:NOME#` |
//! | Huawei VRP | `<NOME>` (os modos `[...]` são ambíguos e são ignorados) |
//! | Juniper Junos | `usuario@NOME>` `usuario@NOME#` |
//! | MikroTik RouterOS | `[usuario@NOME] >` `[usuario@NOME] /interface>` |
//! | Extreme EXOS | `NOME.1 #` `* NOME.12 >` |
//! | Extreme VOSS/BOSS | `NOME:1>` `NOME:1(config)#` |
//! | Fortinet | `NOME #` `NOME $` `NOME (global) #` |
//! | Nokia SR OS | `A:NOME#` `*A:NOME>config#` `A:usuario@NOME#` |
//! | Ubiquiti EdgeSwitch | `(NOME) >` `(NOME) (Config)#` |
//! | Ciena | `NOME*>` |
//! | Linux, EdgeOS, VyOS | `usuario@NOME:~$` `[usuario@NOME ~]#` `NOME:~$` |
//!
//! Para não salvar lixo:
//! - só olha a **última linha incompleta** de cada bloco de saída (o prompt não termina com
//!   quebra de linha) e só se ela começar no início de uma linha;
//! - exige o formato inteiro; nome com espaço (menos no RouterOS), caractere fora de `A-Z a-z 0-9 . _ -`, sem
//!   letra, só IP ou fora de 2–64 caracteres é descartado;
//! - prompts genéricos (`Admin#`, `Switch>`, `<HUAWEI>`, `[admin@MikroTik] >`, `OLT#`…) nunca
//!   viram nome ([`GENERIC_NAMES`]);
//! - o que o **usuário digitou** nunca vira nome ([`TypedGuard`]): o equipamento ecoa a
//!   digitação, e uma senha digitada no campo de usuário poderia parecer um prompt.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use zeroize::{Zeroize, Zeroizing};

use crate::session::{OutputSink, SessionEnd};
use crate::transport::{Transport, TransportError};

/// Nomes padrão de fábrica ou genéricos: nunca viram description (comparação sem maiúsculas).
pub const GENERIC_NAMES: &[&str] = &[
    "admin",
    "administrator",
    "user",
    "guest",
    "root",
    "enable",
    "config",
    "switch",
    "router",
    "olt",
    "onu",
    "gpon",
    "epon",
    "console",
    "localhost",
    "default",
    "cisco",
    "huawei",
    "quidway",
    "juniper",
    "junos",
    "mikrotik",
    "datacom",
    "dmos",
    "fiberhome",
    "raisecom",
    "intelbras",
    "extreme",
    "sw",
    "rt",
    "ap",
    "fw",
    "g16",
    "intelbras-olt",
    "fortigate",
    "edgerouter",
];

/// Tamanho máximo do nome (igual ao limite do store).
pub const MAX_NAME: usize = 64;
/// Linha maior que isto não é prompt; o resto até a próxima quebra é ignorado.
const MAX_LINE: usize = 256;

/// Pedido de login com cara de prompt (`login>`, `Password>`): nunca é um equipamento pronto.
pub(crate) const LOGIN_WORDS: &[&str] = &[
    "login",
    "logon",
    "username",
    "userid",
    "usuario",
    "password",
    "passwd",
    "passcode",
    "passphrase",
    "senha",
];

/// Resultado da análise de uma linha.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Detection {
    /// Prompt reconhecido, com o nome do equipamento.
    Name(String),
    /// Prompt reconhecido, mas o nome é genérico/de fábrica (não salvar).
    Generic(String),
    /// Não parece um prompt conhecido (ou o nome é inválido).
    NotPrompt,
}

/// Analisa uma linha que já é candidata a prompt (sem escapes ANSI nem quebras de linha).
pub fn classify(line: &str) -> Detection {
    let line = line.trim_end_matches([' ', '\t']);
    let Some(raw) = extract(line) else {
        return Detection::NotPrompt;
    };
    // Só o RouterOS aceita nome com espaço, e o formato entre colchetes não deixa dúvida.
    let valid = if line.starts_with('[') {
        let words = raw.split(' ');
        words.clone().all(|word| !word.is_empty()) && valid_name(&words.collect::<String>())
    } else {
        valid_name(raw)
    };
    if !valid || raw.len() > MAX_NAME || LOGIN_WORDS.iter().any(|w| w.eq_ignore_ascii_case(raw)) {
        return Detection::NotPrompt;
    }
    if GENERIC_NAMES.iter().any(|g| g.eq_ignore_ascii_case(raw)) {
        return Detection::Generic(raw.to_owned());
    }
    Detection::Name(raw.to_owned())
}

/// Atalho: só o nome, se houver.
pub fn detect_name(line: &str) -> Option<String> {
    match classify(line) {
        Detection::Name(name) => Some(name),
        _ => None,
    }
}

/// Tenta cada formato e devolve o trecho que deveria ser o nome (ainda não validado).
fn extract(line: &str) -> Option<&str> {
    // MikroTik `[user@NOME] >` / `[user@NOME] /ip/address>` e Linux RHEL `[user@NOME ~]$`.
    if let Some(rest) = line.strip_prefix('[') {
        let (inner, after) = rest.split_once(']')?;
        let spaced = after.starts_with(' ');
        let after = after.trim_start();
        let mikrotik = after == ">" || (after.starts_with('/') && after.ends_with('>'));
        let linux = after == "$" || after == "#";
        if mikrotik {
            // Nome com espaço só com o `] ` do RouterOS: `[user@host pasta]>` é prompt de Linux.
            return after_at(inner).filter(|name| !name.contains(' ') || spaced);
        }
        if linux {
            let (who, _path) = inner.split_once(' ')?;
            return after_at(who);
        }
        return None;
    }

    // Huawei VRP: `<NOME>`.
    if let Some(inner) = line.strip_prefix('<').and_then(|l| l.strip_suffix('>')) {
        return Some(inner);
    }

    let body = line.strip_suffix(['#', '>', '$', '%'])?;

    // EdgeSwitch: `(NOME) >`, `(NOME) (Config)#`.
    if let Some(rest) = body.strip_prefix('(') {
        let (name, after) = rest.split_once(')')?;
        let after = after.trim();
        let mode = after.is_empty() || (after.starts_with('(') && after.ends_with(')'));
        return Some(name).filter(|name| mode && host_like(name));
    }

    // Nokia SR OS: `A:NOME`, `*A:NOME>config>router`, `A:usuario@NOME` (A a D = placa ativa).
    let sros = body.strip_prefix('*').unwrap_or(body);
    if let Some(rest) = sros
        .strip_prefix(['A', 'B', 'C', 'D'])
        .and_then(|r| r.strip_prefix(':'))
    {
        let name = rest.split_once('>').map_or(rest, |(name, _)| name);
        return Some(name.split_once('@').map_or(name, |(_, host)| host));
    }

    // Extreme EXOS: `NOME.1 #`, `* NOME.12 >` (asterisco = config não salva).
    if let Some(body) = body.strip_suffix(' ') {
        let body = body.strip_prefix("* ").unwrap_or(body);
        if let Some((name, counter)) = body.rsplit_once('.')
            && !counter.is_empty()
            && counter.bytes().all(|b| b.is_ascii_digit())
        {
            return Some(name);
        }
        // Fortinet: `NOME #`, `NOME $` (só leitura), `NOME (global) #`.
        let name = match body.strip_suffix(')') {
            Some(b) => b.split_once(" (")?.0,
            None => body,
        };
        return Some(name).filter(|name| !line.ends_with('>') && host_like(name));
    }

    // Juniper `user@NOME>` e Linux `user@NOME:~$` (o `:caminho` sai).
    if body.contains('@') {
        let host = after_at(body)?;
        // `:caminho` do Linux; `(active)` do Palo Alto em par.
        return Some(host.split_once([':', '(']).map_or(host, |(h, _)| h));
    }

    // Linux sem usuário (Alpine/BusyBox): `NOME:~$`, `NOME:/etc#`.
    if let Some((name, path)) = body.split_once(':')
        && (path.starts_with('~') || path.starts_with('/'))
        && (line.ends_with('$') || line.ends_with('#'))
    {
        return Some(name);
    }

    // Ciena: `NOME*>` (asterisco = config não salva).
    let body = body.strip_suffix('*').unwrap_or(body);
    // airOS: `XM.v6.3.11#` é a versão do rádio, não o nome.
    if body.split_once('.').is_some_and(|(model, rest)| {
        model.len() == 2
            && rest.starts_with(['v', 'V'])
            && rest[1..].starts_with(|c: char| c.is_ascii_digit())
    }) {
        return None;
    }

    // Modo de configuração: `(config)`, `(config-if)`…
    let body = match body.strip_suffix(')') {
        Some(b) => b.rsplit_once('(')?.0,
        None => body,
    };

    // Intelbras 2.2.0 e BDCOM: `NOME_config#`, `NOME_config_g0/1#`.
    let body = match body.split_once("_config") {
        Some((name, mode)) if mode.is_empty() || mode.starts_with('_') => name,
        _ => body,
    };

    // Cisco IOS-XR: `RP/0/RSP0/CPU0:NOME#`.
    if body.starts_with("RP/") || body.starts_with("LC/") {
        return body.rsplit_once(':').map(|(_, name)| name);
    }

    // Genérico `NOME#`, com sufixo de slot do VOSS `:1`.
    match body.rsplit_once(':') {
        Some((name, slot)) if !slot.is_empty() && slot.bytes().all(|b| b.is_ascii_digit()) => {
            Some(name)
        }
        Some(_) => None,
        None => Some(body),
    }
}

/// Nome com cara de equipamento (tem número, `-` ou `_`): nos formatos com espaço, `Porta #` no
/// cabeçalho de uma tabela pareceria prompt.
fn host_like(name: &str) -> bool {
    name.bytes()
        .any(|b| b.is_ascii_digit() || matches!(b, b'-' | b'_'))
}

fn after_at(s: &str) -> Option<&str> {
    // `Username: algo@texto#` não é prompt: usuário não tem espaço nem dois-pontos.
    s.rsplit_once('@')
        .filter(|(user, _)| !user.contains([' ', ':']))
        .map(|(_, host)| host)
}

fn valid_name(name: &str) -> bool {
    (2..=MAX_NAME).contains(&name.len())
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
        && name.bytes().any(|b| b.is_ascii_alphabetic())
        && !looks_like_ip(name)
}

/// IPv4 com letras não existe; isto pega formatos como `198.51.100.101` só por garantia de futuro
/// (hoje já cai na regra "precisa de letra"), e IPv6 não passa na lista de caracteres.
fn looks_like_ip(name: &str) -> bool {
    name.parse::<std::net::Ipv4Addr>().is_ok()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum EscState {
    /// Texto normal.
    None,
    /// Logo depois de ESC.
    Start,
    /// Dentro de `ESC [ … final`.
    Csi,
    /// Dentro de `ESC ] … BEL` ou `ESC ] … ESC \`.
    Osc,
    /// ESC dentro de um OSC (talvez o `\` final).
    OscEsc,
}

/// Lê a saída de uma sessão aos pedaços e avisa quando aparecer o primeiro nome válido.
///
/// Remove escapes ANSI (cores, movimentos de cursor), trata `\r` e `\n` como início de linha
/// e analisa a linha incompleta no fim de cada bloco. Depois do primeiro nome, para de
/// trabalhar. Prompts genéricos não encerram a busca.
#[derive(Debug)]
pub struct PromptDetector {
    line: Vec<u8>,
    overflow: bool,
    esc: EscState,
    done: bool,
    /// Prompt genérico visto (avisado uma vez por sessão).
    generic: GenericSeen,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum GenericSeen {
    No,
    Pending(String),
    Reported,
    /// Só `User>` foi avisado: pode ter sido o pedido de usuário, então o próximo ainda conta.
    ReportedUser,
}

impl Default for PromptDetector {
    fn default() -> Self {
        Self::new()
    }
}

impl PromptDetector {
    pub fn new() -> Self {
        Self {
            line: Vec::with_capacity(MAX_LINE),
            overflow: false,
            esc: EscState::None,
            done: false,
            generic: GenericSeen::No,
        }
    }

    /// Já encontrou um nome (não analisa mais nada).
    pub fn is_done(&self) -> bool {
        self.done
    }

    /// Processa um bloco de saída. Devolve o nome na primeira vez que ele aparece.
    pub fn feed(&mut self, bytes: &[u8]) -> Option<String> {
        self.feed_unless(bytes, |_| false)
    }

    /// Como [`feed`](Self::feed), mas ignora o nome que `reject` recusar (a busca continua).
    fn feed_unless(&mut self, bytes: &[u8], reject: impl Fn(&str) -> bool) -> Option<String> {
        if self.done {
            return None;
        }
        for &b in bytes {
            self.push(b);
        }
        if self.overflow || self.line.is_empty() {
            return None;
        }
        let line = std::str::from_utf8(&self.line).ok()?;
        match classify(line) {
            Detection::Name(name) | Detection::Generic(name) if reject(&name) => None,
            Detection::Name(name) => {
                self.done = true;
                self.line = Vec::new();
                Some(name)
            }
            Detection::Generic(name) => {
                let user = name.eq_ignore_ascii_case("user");
                if self.generic == GenericSeen::No
                    || (self.generic == GenericSeen::ReportedUser && !user)
                {
                    self.generic = GenericSeen::Pending(name);
                }
                None
            }
            Detection::NotPrompt => None,
        }
    }

    /// Prompt genérico (`Router#`) visto no último bloco. Devolve só na primeira vez; a busca
    /// por um nome de verdade continua.
    pub fn take_generic(&mut self) -> Option<String> {
        let GenericSeen::Pending(name) = &mut self.generic else {
            return None;
        };
        let name = std::mem::take(name);
        self.generic = if name.eq_ignore_ascii_case("user") {
            GenericSeen::ReportedUser
        } else {
            GenericSeen::Reported
        };
        Some(name)
    }

    fn push(&mut self, b: u8) {
        self.esc = match (self.esc, b) {
            (EscState::None, 0x1b) => EscState::Start,
            (EscState::None, b'\r' | b'\n') => {
                self.line.clear();
                self.overflow = false;
                EscState::None
            }
            (EscState::None, 0x08) => {
                self.line.pop();
                EscState::None
            }
            (EscState::None, b) if b < 0x20 || b == 0x7f => EscState::None,
            (EscState::None, b) => {
                if self.line.len() < MAX_LINE {
                    self.line.push(b);
                } else {
                    self.overflow = true;
                }
                EscState::None
            }
            (EscState::Start, b'[') => EscState::Csi,
            (EscState::Start, b']') => EscState::Osc,
            (EscState::Start, _) => EscState::None,
            (EscState::Csi, 0x40..=0x7e) => EscState::None,
            (EscState::Csi, _) => EscState::Csi,
            (EscState::Osc, 0x07) => EscState::None,
            (EscState::Osc, 0x1b) => EscState::OscEsc,
            (EscState::Osc, _) => EscState::Osc,
            (EscState::OscEsc, b'\\') => EscState::None,
            (EscState::OscEsc, _) => EscState::Osc,
        };
    }
}

/// Linhas digitadas lembradas (só para comparar com o eco).
const TYPED_LINES: usize = 8;

/// Impede que o eco do que o usuário digitou seja tomado por nome do equipamento.
///
/// Guarda **só em memória** as últimas linhas digitadas, que podem conter senha: o conteúdo é
/// zerado ao ser descartado, nunca sai daqui (sem `Debug` do conteúdo) e tudo é apagado assim que
/// o nome é encontrado. Comparar o texto, e não só o momento, cobre o eco que chega atrasado.
#[derive(Default)]
pub struct TypedGuard(Mutex<Typed>);

#[derive(Default)]
struct Typed {
    line: Zeroizing<Vec<u8>>,
    recent: VecDeque<Zeroizing<Vec<u8>>>,
    released: bool,
}

impl std::fmt::Debug for TypedGuard {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TypedGuard").finish_non_exhaustive()
    }
}

impl TypedGuard {
    fn lock(&self) -> MutexGuard<'_, Typed> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Entrada enviada ao equipamento. Chamar **antes** de enviar.
    pub fn record(&self, data: &[u8]) {
        let mut typed = self.lock();
        // Setas e respostas automáticas do terminal; texto colado (`ESC [200~`) conta.
        if typed.released || (data.starts_with(b"\x1b") && !data.starts_with(b"\x1b[200~")) {
            return;
        }
        for &b in data {
            match b {
                // Enter, Ctrl+C, Ctrl+D e Ctrl+Z terminam a linha.
                b'\r' | b'\n' | 0x03 | 0x04 | 0x1a => typed.end_line(),
                0x08 | 0x7f => {
                    typed.line.pop();
                }
                b => typed.push(b),
            }
        }
    }

    /// Não precisa mais (nome encontrado ou sessão sem host salvo): apaga e para de guardar.
    pub fn release(&self) {
        let mut typed = self.lock();
        typed.released = true;
        typed.line.zeroize();
        typed.recent.clear();
    }

    /// O nome pode ser eco: há linha sendo digitada, ou ele aparece no que foi digitado.
    fn rejects(&self, name: &str) -> bool {
        let typed = self.lock();
        let name = name.as_bytes();
        typed.line.iter().any(|b| !b.is_ascii_whitespace())
            || typed.recent.iter().any(|line| {
                line.windows(name.len())
                    .any(|part| part.eq_ignore_ascii_case(name))
            })
    }
}

impl Typed {
    fn push(&mut self, b: u8) {
        // Capacidade fixa: crescer o `Vec` deixaria uma cópia não zerada para trás.
        if self.line.capacity() < MAX_LINE {
            self.line = Zeroizing::new(Vec::with_capacity(MAX_LINE));
        }
        if self.line.len() == MAX_LINE {
            self.line.remove(0);
        }
        self.line.push(b);
    }

    fn end_line(&mut self) {
        if self.line.is_empty() {
            return;
        }
        if self.recent.len() == TYPED_LINES {
            self.recent.pop_front();
        }
        self.recent.push_back(std::mem::take(&mut self.line));
    }
}

/// [`Transport`] que mostra ao [`TypedGuard`] o que é enviado.
pub struct TypedTransport {
    inner: Box<dyn Transport>,
    guard: Arc<TypedGuard>,
}

impl TypedTransport {
    pub fn new(inner: Box<dyn Transport>, guard: Arc<TypedGuard>) -> Self {
        Self { inner, guard }
    }
}

impl Transport for TypedTransport {
    fn write(&self, data: &[u8]) -> Result<(), TransportError> {
        self.guard.record(data);
        self.inner.write(data)
    }

    fn resize(&self, cols: u16, rows: u16) -> Result<(), TransportError> {
        self.inner.resize(cols, rows)
    }

    fn close(&self) -> Result<(), TransportError> {
        self.inner.close()
    }
}

/// [`OutputSink`] que repassa tudo a outro sink e, de passagem, procura o nome no prompt.
///
/// `on_name` é chamado **uma vez** com o primeiro nome válido ([`Detection::Name`]) e, antes
/// disso, com um prompt genérico ([`Detection::Generic`]; uma vez, ou duas se o primeiro for `User>`), sempre depois de
/// o lote ter sido entregue (o terminal não espera a gravação do nome). O nome vem do equipamento remoto:
/// quem grava ainda valida (o store aceita só caracteres de hostname).
pub struct NameDetectingSink<F> {
    inner: Arc<dyn OutputSink>,
    detector: Mutex<PromptDetector>,
    typed: Arc<TypedGuard>,
    on_name: F,
}

impl<F> std::fmt::Debug for NameDetectingSink<F> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NameDetectingSink").finish_non_exhaustive()
    }
}

impl<F: Fn(Detection) + Send + Sync + 'static> NameDetectingSink<F> {
    /// `typed` precisa ver tudo o que o usuário envia nesta sessão ([`TypedTransport`]).
    pub fn new(inner: Arc<dyn OutputSink>, typed: Arc<TypedGuard>, on_name: F) -> Self {
        Self {
            inner,
            detector: Mutex::new(PromptDetector::new()),
            typed,
            on_name,
        }
    }
}

impl<F: Fn(Detection) + Send + Sync + 'static> OutputSink for NameDetectingSink<F> {
    fn output(&self, bytes: Vec<u8>) {
        let name = {
            let mut detector = self.detector.lock().unwrap_or_else(PoisonError::into_inner);
            if detector.is_done() {
                None
            } else {
                detector
                    .feed_unless(&bytes, |name| self.typed.rejects(name))
                    .inspect(|_| self.typed.release())
                    .map(Detection::Name)
                    .or_else(|| detector.take_generic().map(Detection::Generic))
            }
        };
        self.inner.output(bytes);
        if let Some(name) = name {
            (self.on_name)(name);
        }
    }

    fn exited(&self, end: SessionEnd) {
        self.inner.exited(end);
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use std::sync::Mutex as StdMutex;

    fn nome(line: &str) -> Option<String> {
        detect_name(line)
    }

    struct Descarta;
    impl OutputSink for Descarta {
        fn output(&self, _: Vec<u8>) {}
        fn exited(&self, _: SessionEnd) {}
    }

    /// Nomes achados com `passos` de (digitado, saída do equipamento), na ordem.
    fn com_digitacao(passos: &[(&str, &str)]) -> Vec<Detection> {
        let typed: Arc<TypedGuard> = Arc::default();
        let achados: Arc<StdMutex<Vec<Detection>>> = Arc::default();
        let guarda = Arc::clone(&achados);
        let sink = NameDetectingSink::new(Arc::new(Descarta), Arc::clone(&typed), move |d| {
            guarda.lock().unwrap().push(d);
        });
        for (digitado, saida) in passos {
            if !digitado.is_empty() {
                typed.record(digitado.as_bytes());
            }
            if !saida.is_empty() {
                sink.output(saida.as_bytes().to_vec());
            }
        }
        achados.lock().unwrap().clone()
    }

    #[test]
    fn user_nao_gasta_o_aviso_de_prompt_generico() {
        let mut d = PromptDetector::new();
        let mut ve = |saida: &str| {
            d.feed(saida.as_bytes());
            d.take_generic()
        };
        assert_eq!(ve("User>").as_deref(), Some("User"));
        assert_eq!(ve("\r\nUser>"), None);
        assert_eq!(ve("\r\nAdmin#").as_deref(), Some("Admin"));
        assert_eq!(ve("\r\nSwitch#"), None);
        assert_eq!(ve("\r\nUser>"), None);
    }

    #[test]
    fn pedido_de_login_nao_e_prompt() {
        for pedido in ["login>", "Username>", "Password#", "<Senha>", "PASSWD> "] {
            assert_eq!(classify(pedido), Detection::NotPrompt, "{pedido}");
        }
        assert_eq!(nome("login-lab-01#").as_deref(), Some("login-lab-01"));
    }

    #[test]
    fn senha_no_campo_de_usuario_nunca_vira_nome() {
        for (pedido, senha) in [
            ("Username: ", "Senha@Forte123#"),
            ("Username: ", "a@Forte123#xyz"),
            // Pedido numa linha e eco na de baixo.
            ("User name\r\n", "Senha123#"),
            ("login\r\n", "<Senha123>"),
            ("login\r\n", "Senha123$"),
        ] {
            // Eco letra por letra, no ritmo da digitação.
            let letras: Vec<String> = senha.chars().map(String::from).collect();
            let mut passos = vec![("", pedido)];
            passos.extend(letras.iter().map(|c| (c.as_str(), c.as_str())));
            passos.extend([("\r", "\r\nPassword: "), ("x\r", "\r\nSW-01#")]);
            assert_eq!(
                com_digitacao(&passos),
                [Detection::Name("SW-01".into())],
                "{senha}"
            );
            // Link lento: todo o eco chega depois do Enter.
            let enviado = format!("{senha}\r");
            let atrasado = [("", pedido), (enviado.as_str(), senha), ("", "\r\nSW-01#")];
            assert_eq!(
                com_digitacao(&atrasado),
                [Detection::Name("SW-01".into())],
                "{senha}"
            );
        }
    }

    #[test]
    fn digitacao_corrigida_colada_e_resposta_do_terminal() {
        // Backspace no meio e texto colado.
        assert!(com_digitacao(&[("Senx\u{7f}ha9#\r", "Senha9#")]).is_empty());
        assert!(com_digitacao(&[("\u{1b}[200~Senha9#\u{1b}[201~", "Senha9#")]).is_empty());
        // Resposta automática do terminal e espaço do `--More--` não travam a detecção.
        for tecla in ["\u{1b}[24;80R", " "] {
            assert_eq!(
                com_digitacao(&[(tecla, "SW-01#")]),
                [Detection::Name("SW-01".into())]
            );
        }
    }

    #[test]
    fn guarda_do_digitado_tem_teto_e_apaga_ao_achar_o_nome() {
        let g = TypedGuard::default();
        g.record(&vec![b'a'; 10_000]);
        assert_eq!(g.lock().line.len(), MAX_LINE);
        g.record("linha\r".repeat(50).as_bytes());
        assert_eq!(g.lock().recent.len(), TYPED_LINES);
        g.release();
        g.record(b"senha\r");
        assert!(g.lock().line.is_empty() && g.lock().recent.is_empty());
    }

    #[test]
    fn cisco_datacom_intelbras_raisecom() {
        for (line, esperado) in [
            ("RTR-LAB-01#", "RTR-LAB-01"),
            ("RTR-LAB-01>", "RTR-LAB-01"),
            ("RTR-LAB-01(config)#", "RTR-LAB-01"),
            ("RTR-LAB-01(config-if)#", "RTR-LAB-01"),
            ("N9K-CORE-01(config-router-bgp)#", "N9K-CORE-01"),
            ("SW-ACESSO-01# ", "SW-ACESSO-01"),
            ("dm4170-pop-a#", "dm4170-pop-a"),
            ("ISCOM2924GF-POP01>", "ISCOM2924GF-POP01"),
        ] {
            assert_eq!(nome(line).as_deref(), Some(esperado), "{line}");
        }
    }

    #[test]
    fn cisco_ios_xr() {
        assert_eq!(
            nome("RP/0/RSP0/CPU0:RTR-XR-01#").as_deref(),
            Some("RTR-XR-01")
        );
        assert_eq!(
            nome("RP/0/RP0/CPU0:ASR9K_LAB(config)#").as_deref(),
            Some("ASR9K_LAB")
        );
    }

    #[test]
    fn huawei_vrp() {
        assert_eq!(nome("<RTR-HW-NE40-01>").as_deref(), Some("RTR-HW-NE40-01"));
        // Modos de sistema/interface são ambíguos com hostname que tem "-".
        assert_eq!(nome("[RTR-HW-NE40-01]"), None);
        assert_eq!(nome("[~RTR-HW-NE40-01-GigabitEthernet0/3/0]"), None);
        assert_eq!(classify("<HUAWEI>"), Detection::Generic("HUAWEI".into()));
        assert_eq!(classify("<Quidway>"), Detection::Generic("Quidway".into()));
    }

    #[test]
    fn juniper() {
        assert_eq!(nome("noc@MX204-LAB-01>").as_deref(), Some("MX204-LAB-01"));
        assert_eq!(nome("noc@MX204-LAB-01# ").as_deref(), Some("MX204-LAB-01"));
        assert_eq!(nome("{master:0}"), None);
    }

    #[test]
    fn mikrotik() {
        assert_eq!(
            nome("[admin@CCR-BORDA-01] > ").as_deref(),
            Some("CCR-BORDA-01")
        );
        assert_eq!(
            nome("[admin@CCR-BORDA-01] /ip/address> ").as_deref(),
            Some("CCR-BORDA-01")
        );
        assert_eq!(
            classify("[admin@MikroTik] > "),
            Detection::Generic("MikroTik".into())
        );
        // O nome (identity) pode ter espaço.
        for prompt in [
            "[suporte@LOJA CENTRO 01] > ",
            "[suporte@LOJA CENTRO 01] /ip/address> ",
        ] {
            assert_eq!(nome(prompt).as_deref(), Some("LOJA CENTRO 01"));
        }
        for ruim in [
            "[suporte@LOJA  CENTRO] >",
            "[suporte@ LOJA] >",
            "[suporte@LOJA ] >",
            "[su porte@LOJA CENTRO] >",
            "[suporte@LOJA; CENTRO] >",
            "[LOJA CENTRO] >",
            "[user@servidor pasta]>",
        ] {
            assert_eq!(classify(ruim), Detection::NotPrompt, "{ruim}");
        }
        let longo = format!("[a@{}b] >", "a ".repeat(MAX_NAME / 2));
        assert_eq!(classify(&longo), Detection::NotPrompt);
    }

    #[test]
    fn extreme() {
        assert_eq!(nome("X460-CORE-01.1 #").as_deref(), Some("X460-CORE-01"));
        assert_eq!(nome("* X460-CORE-01.23 >").as_deref(), Some("X460-CORE-01"));
        assert_eq!(nome("VSP-7254-01:1>").as_deref(), Some("VSP-7254-01"));
        assert_eq!(
            nome("VSP-7254-01:1(config)#").as_deref(),
            Some("VSP-7254-01")
        );
    }

    #[test]
    fn linux() {
        assert_eq!(
            nome("noc@srv-monit-01:~$ ").as_deref(),
            Some("srv-monit-01")
        );
        assert_eq!(nome("[root@srv-dns-02 ~]# ").as_deref(), Some("srv-dns-02"));
        assert_eq!(nome("srv-alpine-01:~$ ").as_deref(), Some("srv-alpine-01"));
        assert_eq!(
            nome("srv-alpine-01:/etc# ").as_deref(),
            Some("srv-alpine-01")
        );
        assert_eq!(
            classify("root@localhost:/etc#"),
            Detection::Generic("localhost".into())
        );
    }

    /// Formatos conferidos nos modelos do Oxidized; nomes fictícios.
    #[test]
    fn nome_de_fabrica_nao_vira_nome_do_equipamento() {
        for line in [
            "User>",
            "Admin#",
            "INTELBRAS#",
            "intelbras-olt>",
            "GPON(config)#",
        ] {
            assert!(matches!(classify(line), Detection::Generic(_)), "{line}");
        }
        assert_eq!(detect_name("Admin\\gpononu# "), None);
        assert_eq!(detect_name("INTELBRAS_config_g0/1#"), None);
        assert_eq!(
            detect_name("SW-LAB-01_config_g0/1#").as_deref(),
            Some("SW-LAB-01")
        );
    }

    #[test]
    fn outros_fabricantes() {
        for (line, esperado) in [
            // Fortinet: só leitura (`$`) e com VDOM.
            ("FW-LAB-01 # ", Some("FW-LAB-01")),
            ("FW-LAB-01 $ ", Some("FW-LAB-01")),
            ("FW-LAB-01 (global) # ", Some("FW-LAB-01")),
            // Nokia SR OS: CPM ativo, config não salva, dentro de um contexto e MD-CLI.
            ("A:RTR-LAB-01# ", Some("RTR-LAB-01")),
            ("*A:RTR-LAB-01# ", Some("RTR-LAB-01")),
            ("*A:RTR-LAB-01>config>router# ", Some("RTR-LAB-01")),
            ("A:noc@RTR-LAB-01# ", Some("RTR-LAB-01")),
            // Ubiquiti EdgeSwitch e parecidos.
            ("(SW-LAB-01) >", Some("SW-LAB-01")),
            ("(SW-LAB-01) #", Some("SW-LAB-01")),
            ("(SW-LAB-01) (Config)#", Some("SW-LAB-01")),
            // Ciena (asterisco = config não salva) e Palo Alto em par.
            ("SW-LAB-01*> ", Some("SW-LAB-01")),
            ("noc@FW-LAB-01(active)> ", Some("FW-LAB-01")),
            ("SSH@SW-LAB-01#", Some("SW-LAB-01")),
            // airOS mostra a versão, não o nome.
            ("XM.v6.3.11# ", None),
            ("WA.V8.7.11# ", None),
            // Texto solto.
            ("total de portas # ", None),
            ("preco US $ ", None),
            ("(1) #", None),
        ] {
            assert_eq!(nome(line).as_deref(), esperado, "{line:?}");
        }
    }

    #[test]
    fn prompts_genericos_de_olt_e_fabrica() {
        for line in [
            "Admin#",
            "admin>",
            "User>",
            "OLT#",
            "Switch>",
            "Router#",
            "Switch(config)#",
        ] {
            assert!(
                matches!(classify(line), Detection::Generic(_)),
                "{line}: {:?}",
                classify(line)
            );
        }
    }

    #[test]
    fn linhas_que_nao_sao_prompt() {
        for line in [
            "",
            "#",
            ">",
            "Password:",
            "Username:",
            "Login incorrect",
            "interface GigabitEthernet0/1",
            "  description link para cliente#",
            "Building configuration...",
            "!",
            "################",
            "198.51.100.101#",
            "123#",
            "R#",
            "Press any key to continue>",
            "Admin\\gpon#",
            "nome com espaço#",
            "RTR-01;rm -rf#",
            "\u{202e}RTR-01#",
            "RTR-AÇÃO-01#",
        ] {
            assert_eq!(nome(line), None, "{line:?}");
        }
        let longo = format!("{}#", "A".repeat(65));
        assert_eq!(nome(&longo), None);
        let limite = format!("{}#", "A".repeat(64));
        assert!(nome(&limite).is_some());
    }

    #[test]
    fn detector_acha_prompt_no_fim_do_bloco() {
        let mut d = PromptDetector::new();
        assert_eq!(d.feed(b"Bem-vindo\r\nAcesso restrito\r\n"), None);
        assert_eq!(d.feed(b"\r\nRTR-LAB-01#").as_deref(), Some("RTR-LAB-01"));
        assert!(d.is_done());
        // Depois do primeiro nome, não avisa de novo.
        assert_eq!(d.feed(b"\r\nOUTRO-NOME#"), None);
    }

    #[test]
    fn detector_junta_blocos_e_remove_escapes() {
        let mut d = PromptDetector::new();
        assert_eq!(d.feed(b"\r\n\x1b[m\x1b[1m[admin@CCR-"), None);
        assert_eq!(
            d.feed(b"BORDA-01\x1b[m] > \x1b[K").as_deref(),
            Some("CCR-BORDA-01")
        );

        let mut d = PromptDetector::new();
        // OSC de título de janela no meio.
        assert_eq!(
            d.feed(b"\x1b]0;titulo\x07noc@srv-01:~$ ").as_deref(),
            Some("srv-01")
        );
    }

    #[test]
    fn detector_ignora_saida_comum_e_generico() {
        let mut d = PromptDetector::new();
        assert_eq!(d.feed(b"OLT#"), None);
        assert!(!d.is_done());
        assert_eq!(
            d.feed(b"show run\r\nhostname X\r\n interface Gi0/1\r\n"),
            None
        );
        // `\r` volta ao início da linha (redesenho de prompt).
        assert_eq!(d.feed(b"lixo\rOLT-LAB-01#").as_deref(), Some("OLT-LAB-01"));
    }

    #[test]
    fn detector_linha_gigante_nao_vira_prompt() {
        let mut d = PromptDetector::new();
        let mut bloco = vec![b'A'; 300];
        bloco.push(b'#');
        assert_eq!(d.feed(&bloco), None);
        assert_eq!(d.feed(b"\r\nSW-01#").as_deref(), Some("SW-01"));
    }

    #[test]
    fn backspace_apaga() {
        let mut d = PromptDetector::new();
        assert_eq!(d.feed(b"SW-01X\x08#").as_deref(), Some("SW-01"));
    }

    /// Sink que só guarda o que recebeu.
    #[derive(Default)]
    struct Guarda {
        lotes: StdMutex<Vec<Vec<u8>>>,
        fim: StdMutex<Option<SessionEnd>>,
    }

    impl OutputSink for Guarda {
        fn output(&self, bytes: Vec<u8>) {
            self.lotes.lock().unwrap().push(bytes);
        }
        fn exited(&self, end: SessionEnd) {
            *self.fim.lock().unwrap() = Some(end);
        }
    }

    #[test]
    fn sink_repassa_tudo_e_avisa_o_nome_uma_vez() {
        let guarda = Arc::new(Guarda::default());
        let nomes: Arc<StdMutex<Vec<Detection>>> = Arc::default();
        let anotados = Arc::clone(&nomes);
        let sink = NameDetectingSink::new(guarda.clone(), Arc::default(), move |nome| {
            anotados.lock().unwrap().push(nome);
        });

        sink.output(b"Last login: ...\r\n".to_vec());
        sink.output(b"Router>".to_vec());
        sink.output(b"\r\nRouter#".to_vec());
        sink.output(b"\r\nRTR-LAB-01#".to_vec());
        sink.output(b"\r\nOUTRO-NOME#".to_vec());
        sink.exited(SessionEnd {
            code: Some(0),
            connection_lost: false,
        });

        assert_eq!(
            *nomes.lock().unwrap(),
            vec![
                Detection::Generic("Router".into()),
                Detection::Name("RTR-LAB-01".into()),
            ],
            "genérico uma vez, depois o nome de verdade"
        );
        assert_eq!(
            guarda.lotes.lock().unwrap().len(),
            5,
            "nenhum lote é retido"
        );
        assert_eq!(
            *guarda.fim.lock().unwrap(),
            Some(SessionEnd {
                code: Some(0),
                connection_lost: false
            })
        );
    }

    #[test]
    fn sink_sem_prompt_reconhecido_nao_avisa() {
        let guarda = Arc::new(Guarda::default());
        let chamado = Arc::new(StdMutex::new(false));
        let flag = Arc::clone(&chamado);
        let sink = NameDetectingSink::new(guarda, Arc::default(), move |_| {
            *flag.lock().unwrap() = true
        });
        sink.output(b"Acesso restrito\r\n".to_vec());
        sink.output(b"\r\nPassword: ".to_vec());
        assert!(!*chamado.lock().unwrap());
    }
}
