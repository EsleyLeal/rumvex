//! Histórico de sessão em disco (ADR-0006).
//!
//! O texto fica em arquivos compactados e criptografados; o SQLite guarda só o índice. Uma sessão
//! é dividida em partes `<nome>.<n>.nphist`, para uma sessão enorme poder descartar o meio.
//!
//! Parte: `NPHIST1\0` · nonce (12) · chave da parte cifrada (48) · nonce do STREAM (7) · blocos.
//! Bloco: tamanho (u32 LE) · AES-256-GCM em modo STREAM de um texto compactado. O primeiro byte
//! do texto diz se o bloco é comum, o fim da parte ou o fim da sessão.
//!
//! - A chave mestra fica no cofre do sistema; cada parte tem a sua chave aleatória, cifrada com a
//!   mestra e amarrada ao nome e ao número da parte (não dá para trocar arquivos de lugar).
//! - O STREAM detecta bloco alterado, fora de ordem, e parte cortada.
//! - Sem cofre não há histórico: nunca grava texto aberto.

use std::collections::HashSet;
use std::fs::{File, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{SystemTime, UNIX_EPOCH};

use aead_stream::{DecryptorBE32, EncryptorBE32, Nonce as StreamNonce, StreamBE32};
use aes_gcm::Aes256Gcm;
use aes_gcm::aead::{Aead, KeyInit, Nonce, Payload};
use flate2::Compression;
use flate2::read::DeflateDecoder;
use flate2::write::DeflateEncoder;
use rusqlite::{OptionalExtension, params};
use zeroize::Zeroizing;

use crate::error::{Result, StoreError};
use crate::model::Id;
use crate::secret::SecretString;
use crate::store::Store;

const MAGIC: &[u8; 8] = b"NPHIST1\0";
const NONCE: usize = 12;
const KEY: usize = 32;
const TAG: usize = 16;
const STREAM_NONCE: usize = 7;
const HEADER: usize = MAGIC.len() + NONCE + KEY + TAG + STREAM_NONCE;
const EXTENSION: &str = "nphist";
const LOCK_FILE: &str = "em-uso.lock";
const MASTER_KEY: &str = "history:master";

/// Texto por bloco. Uma linha tem no máximo 4096 caracteres, então o bloco passa pouco disto.
const BLOCK_TEXT: usize = 64 * 1024;
/// Tetos ao ler: um arquivo adulterado não aloca memória sem limite.
const MAX_BLOCK_TEXT: usize = 256 * 1024;
const MAX_FRAME: usize = 512 * 1024;
const MAX_PART_FILE: u64 = 16 * 1024 * 1024;

const DATA: u8 = 0;
const PART_END: u8 = 1;
const SESSION_END: u8 = 2;

type Stream = StreamBE32<Aes256Gcm>;

#[derive(Debug, Clone, Copy)]
pub struct HistoryLimits {
    /// Sessões terminadas há mais tempo são apagadas (segundos).
    pub max_age: i64,
    /// Todas as sessões, em disco.
    pub max_total: u64,
    /// Uma parte, em disco e em texto. O que vier antes.
    pub part_bytes: u64,
    pub part_text: usize,
    /// Partes por sessão: a primeira e as mais recentes.
    pub max_parts: usize,
}

impl Default for HistoryLimits {
    fn default() -> Self {
        Self {
            max_age: 30 * 24 * 3600,
            max_total: 500 * 1024 * 1024,
            // 5 partes de 1 MB = 5 MB por sessão.
            part_bytes: 1024 * 1024,
            part_text: 5 * 1024 * 1024,
            max_parts: 5,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HistoryState {
    /// Sendo guardada agora.
    Open,
    Ended,
    /// O app fechou no meio: falta o final.
    Interrupted,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HistorySession {
    pub id: Id,
    /// Segundos desde 1970 (UTC).
    pub started_at: i64,
    pub ended_at: i64,
    pub bytes: i64,
    pub state: HistoryState,
}

/// Uma parte do texto, já aberta.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HistoryPage {
    /// Uma linha por linha do terminal: `<segundos desde 1970>\t<texto>\n`.
    pub text: String,
    /// Número da próxima parte.
    pub next: Option<u32>,
    /// Faltam partes antes desta (sessão muito grande).
    pub gap: bool,
    /// Arquivo cortado ou alterado: `text` tem só o que foi conferido.
    pub damaged: bool,
}

/// Histórico das sessões: índice no [`Store`], texto em `dir`.
#[derive(Debug)]
pub struct History {
    store: Arc<Store>,
    dir: PathBuf,
    limits: HistoryLimits,
    /// Trava da pasta, presa enquanto este processo vive. `None` = outro Rumvex já está com ela:
    /// as sessões "em andamento" são dele.
    _instance: Option<File>,
    /// Criar a chave mestra: uma vez só.
    key_lock: Mutex<()>,
}

fn io(_: std::io::Error) -> StoreError {
    StoreError::HistoryFile
}

fn sealed(_: aes_gcm::aead::Error) -> StoreError {
    StoreError::HistoryFile
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX))
}

fn random<const N: usize>() -> Result<[u8; N]> {
    let mut bytes = [0; N];
    getrandom::fill(&mut bytes).map_err(|_| StoreError::HistoryFile)?;
    Ok(bytes)
}

/// Chave aleatória, sem cópia fora do `Zeroizing`.
fn random_key() -> Result<Zeroizing<[u8; KEY]>> {
    let mut key = Zeroizing::new([0; KEY]);
    getrandom::fill(key.as_mut()).map_err(|_| StoreError::HistoryFile)?;
    Ok(key)
}

fn hex(bytes: &[u8]) -> String {
    let mut text = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        for nibble in [b >> 4, b & 0xf] {
            text.push(char::from_digit(u32::from(nibble), 16).unwrap_or('0'));
        }
    }
    text
}

fn parse_key(text: &SecretString) -> Option<Zeroizing<[u8; KEY]>> {
    let text = text.expose().as_bytes();
    if text.len() != KEY * 2 {
        return None;
    }
    let mut key = Zeroizing::new([0; KEY]);
    let (pairs, _) = text.as_chunks::<2>();
    for (byte, [high, low]) in key.iter_mut().zip(pairs) {
        let high = char::from(*high).to_digit(16)?;
        let low = char::from(*low).to_digit(16)?;
        *byte = u8::try_from(high * 16 + low).ok()?;
    }
    Some(key)
}

fn cipher(key: &[u8; KEY]) -> Result<Aes256Gcm> {
    Aes256Gcm::new_from_slice(key).map_err(|_| StoreError::HistoryFile)
}

/// Amarra a chave da parte ao nome da sessão e ao número da parte.
fn part_aad(file: &str, part: u32) -> Vec<u8> {
    let mut aad = MAGIC.to_vec();
    aad.extend_from_slice(file.as_bytes());
    aad.extend_from_slice(&part.to_le_bytes());
    aad
}

impl History {
    /// Abre o histórico em `dir`. Sessão que ficou aberta (o app caiu) vira "interrompida", e o
    /// que venceu é apagado.
    pub fn open(store: Arc<Store>, dir: PathBuf, limits: HistoryLimits) -> Result<Self> {
        std::fs::create_dir_all(&dir).map_err(io)?;
        let instance = OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(dir.join(LOCK_FILE))
            .ok()
            .filter(|file| file.try_lock().is_ok());
        let history = Self {
            store,
            dir,
            limits,
            _instance: instance,
            key_lock: Mutex::default(),
        };
        if history._instance.is_some() {
            history.store.conn().execute(
                "UPDATE history_sessions SET state = 'interrupted' WHERE state = 'open'",
                [],
            )?;
        }
        // Arquivo preso (ex.: antivírus) não pode desligar o histórico inteiro.
        let _ = history.clean();
        Ok(history)
    }

    pub fn is_enabled(&self, host_id: Id) -> Result<bool> {
        self.store
            .conn()
            .query_row("SELECT history FROM hosts WHERE id = ?1", [host_id], |r| {
                r.get(0)
            })
            .optional()?
            .ok_or(StoreError::NotFound)
    }

    pub fn set_enabled(&self, host_id: Id, enabled: bool) -> Result<()> {
        if enabled {
            // Falha aqui, na frente do usuário, e não no meio de uma sessão.
            self.master_key(true)?;
        }
        let changed = self.store.conn().execute(
            "UPDATE hosts SET history = ?2 WHERE id = ?1",
            params![host_id, enabled],
        )?;
        if changed == 0 {
            return Err(StoreError::NotFound);
        }
        Ok(())
    }

    /// Sessões guardadas de um host, da mais nova para a mais antiga.
    pub fn sessions(&self, host_id: Id) -> Result<Vec<HistorySession>> {
        let conn = self.store.conn();
        let mut query = conn.prepare(
            "SELECT id, started_at, ended_at, bytes, state FROM history_sessions \
             WHERE host_id = ?1 ORDER BY started_at DESC, id DESC",
        )?;
        let rows = query.query_map([host_id], |row| {
            Ok(HistorySession {
                id: row.get(0)?,
                started_at: row.get(1)?,
                ended_at: row.get(2)?,
                bytes: row.get(3)?,
                state: match row.get_ref(4)?.as_str()? {
                    "open" => HistoryState::Open,
                    "ended" => HistoryState::Ended,
                    _ => HistoryState::Interrupted,
                },
            })
        })?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }

    fn master_key(&self, create: bool) -> Result<Zeroizing<[u8; KEY]>> {
        let _once = lock(&self.key_lock);
        if let Some(saved) = self.store.secrets.get(MASTER_KEY)? {
            return parse_key(&saved).ok_or(StoreError::Secret);
        }
        if !create {
            return Err(StoreError::Conflict(
                "a chave do histórico não está mais no cofre do sistema: não dá para abrir",
            ));
        }
        let key = random_key()?;
        self.store
            .secrets
            .set(MASTER_KEY, &Zeroizing::new(hex(key.as_ref())))?;
        Ok(key)
    }

    fn part_path(&self, file: &str, part: u32) -> PathBuf {
        self.dir.join(format!("{file}.{part}.{EXTENSION}"))
    }

    /// Partes em disco de cada sessão: `(nome, número)`.
    fn parts_on_disk(&self) -> Result<Vec<(String, u32)>> {
        let entries = match std::fs::read_dir(&self.dir) {
            Ok(entries) => entries,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(e) => return Err(io(e)),
        };
        let mut parts = Vec::new();
        for entry in entries {
            let name = entry.map_err(io)?.file_name();
            let Some(name) = name.to_str() else { continue };
            let mut pieces = name.split('.');
            if let (Some(file), Some(part), Some(EXTENSION), None) =
                (pieces.next(), pieces.next(), pieces.next(), pieces.next())
                && let Ok(part) = part.parse()
            {
                parts.push((file.to_owned(), part));
            }
        }
        parts.sort();
        Ok(parts)
    }

    fn remove_parts(&self, pick: impl Fn(&str) -> bool) -> Result<()> {
        self.remove_listed(self.parts_on_disk()?, pick)
    }

    fn remove_listed(&self, parts: Vec<(String, u32)>, pick: impl Fn(&str) -> bool) -> Result<()> {
        let mut result = Ok(());
        for (file, part) in parts {
            if pick(&file) {
                match std::fs::remove_file(self.part_path(&file, part)) {
                    Err(e) if e.kind() != std::io::ErrorKind::NotFound => result = Err(io(e)),
                    _ => {}
                }
            }
        }
        result
    }

    /// Apaga o que venceu, o que passa do espaço total e arquivos sem índice (host apagado).
    pub fn clean(&self) -> Result<()> {
        {
            let conn = self.store.conn();
            conn.execute(
                "DELETE FROM history_sessions WHERE state <> 'open' AND ended_at < ?1",
                [now() - self.limits.max_age],
            )?;
            // Da mais nova para a mais antiga, somando: sai quem passa do teto.
            conn.execute(
                "DELETE FROM history_sessions WHERE state <> 'open' AND id IN ( \
                   SELECT id FROM (SELECT id, SUM(bytes) OVER \
                     (ORDER BY state = 'open' DESC, ended_at DESC, id DESC) AS total \
                     FROM history_sessions) WHERE total > ?1)",
                [i64::try_from(self.limits.max_total).unwrap_or(i64::MAX)],
            )?;
        }
        // A pasta é listada **antes** do índice: uma sessão que comece agora entra no índice antes
        // de criar o arquivo, então nunca parece sobra.
        let on_disk = self.parts_on_disk()?;
        let known: HashSet<String> = {
            let conn = self.store.conn();
            let mut query = conn.prepare("SELECT file FROM history_sessions")?;
            let rows = query.query_map([], |row| row.get(0))?;
            rows.collect::<std::result::Result<_, _>>()?
        };
        self.remove_listed(on_disk, |file| !known.contains(file))
    }

    fn file_of(&self, id: Id) -> Result<(String, String)> {
        self.store
            .conn()
            .query_row(
                "SELECT file, state FROM history_sessions WHERE id = ?1",
                [id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?
            .ok_or(StoreError::NotFound)
    }

    /// Apaga uma sessão terminada: primeiro os arquivos, depois o índice.
    pub fn delete(&self, id: Id) -> Result<()> {
        let (file, state) = self.file_of(id)?;
        if state == "open" {
            return Err(StoreError::Conflict(
                "essa sessão ainda está sendo guardada; feche a aba antes",
            ));
        }
        self.remove_parts(|f| f == file)?;
        self.store
            .conn()
            .execute("DELETE FROM history_sessions WHERE id = ?1", [id])?;
        Ok(())
    }

    /// Apaga as sessões terminadas de um host. As que estão sendo guardadas ficam.
    pub fn delete_all(&self, host_id: Id) -> Result<()> {
        for session in self.sessions(host_id)? {
            if session.state != HistoryState::Open {
                self.delete(session.id)?;
            }
        }
        Ok(())
    }

    /// Começa a guardar uma sessão do host.
    pub fn start(self: &Arc<Self>, host_id: Id) -> Result<HistoryRecording> {
        let master = self.master_key(true)?;
        std::fs::create_dir_all(&self.dir).map_err(io)?;
        // Falha na limpeza (ex.: antivírus segurando um arquivo) não impede guardar.
        let _ = self.clean();
        let file = hex(&random::<16>()?);
        let id = {
            let conn = self.store.conn();
            conn.execute(
                "INSERT INTO history_sessions (host_id, file, started_at, ended_at, state) \
                 VALUES (?1, ?2, ?3, ?3, 'open')",
                params![host_id, file, now()],
            )?;
            conn.last_insert_rowid()
        };
        let part = match Part::create(&self.part_path(&file, 0), &master, &file, 0) {
            Ok(part) => part,
            Err(e) => {
                let _ = self
                    .store
                    .conn()
                    .execute("DELETE FROM history_sessions WHERE id = ?1", [id]);
                let _ = self.remove_parts(|f| f == file);
                return Err(e);
            }
        };
        Ok(HistoryRecording {
            history: Arc::clone(self),
            id,
            file,
            master,
            number: 0,
            part: Some(part),
            closed: Vec::new(),
            buffer: String::new(),
        })
    }

    /// Lê uma parte da sessão. `part = None` = a primeira.
    pub fn read(&self, id: Id, part: Option<u32>) -> Result<HistoryPage> {
        let (file, state) = self.file_of(id)?;
        let parts: Vec<u32> = self
            .parts_on_disk()?
            .into_iter()
            .filter(|(f, _)| *f == file)
            .map(|(_, n)| n)
            .collect();
        let wanted = part.unwrap_or(0);
        // A parte pedida pode ter sido descartada enquanto a pessoa lia uma sessão em andamento.
        let Some(at) = parts.iter().position(|n| *n >= wanted) else {
            return Ok(HistoryPage {
                text: String::new(),
                next: None,
                gap: false,
                damaged: state == "ended",
            });
        };
        let number = parts[at];
        let next = parts.get(at + 1).copied();
        let master = self.master_key(false)?;
        let (text, end) = read_part(&self.part_path(&file, number), &master, &file, number)?;
        let damaged = match end {
            PartEnd::Damaged => true,
            // Sem o bloco final: normal só na última parte de uma sessão aberta ou interrompida.
            PartEnd::Cut => next.is_some() || state == "ended",
            PartEnd::Part => next.is_none() && state == "ended",
            PartEnd::Session => next.is_some(),
        };
        Ok(HistoryPage {
            text,
            next,
            gap: number != wanted || (at > 0 && parts[at - 1] + 1 != number),
            damaged,
        })
    }
}

/// Como uma parte termina.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PartEnd {
    Session,
    Part,
    /// Acabou sem o bloco final.
    Cut,
    Damaged,
}

/// Arquivo de uma parte sendo escrito.
struct Part {
    file: File,
    stream: EncryptorBE32<Aes256Gcm>,
    bytes: u64,
    text: usize,
}

impl Part {
    fn create(path: &Path, master: &[u8; KEY], name: &str, number: u32) -> Result<Self> {
        let key = random_key()?;
        let nonce = random::<NONCE>()?;
        let stream_nonce = random::<STREAM_NONCE>()?;
        let wrapped = cipher(master)?
            .encrypt(
                &Nonce::<Aes256Gcm>::from(nonce),
                Payload {
                    msg: key.as_ref(),
                    aad: &part_aad(name, number),
                },
            )
            .map_err(sealed)?;
        let mut header = MAGIC.to_vec();
        header.extend_from_slice(&nonce);
        header.extend_from_slice(&wrapped);
        header.extend_from_slice(&stream_nonce);
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(path)
            .map_err(io)?;
        file.write_all(&header).map_err(io)?;
        Ok(Self {
            file,
            stream: EncryptorBE32::from_aead(
                cipher(&key)?,
                &StreamNonce::<Aes256Gcm, Stream>::from(stream_nonce),
            ),
            bytes: header.len() as u64,
            text: 0,
        })
    }

    /// Bloco comum.
    fn append(&mut self, text: &str) -> Result<()> {
        let block = self
            .stream
            .encrypt_next(pack(DATA, text)?.as_slice())
            .map_err(sealed)?;
        self.bytes += write_frame(&mut self.file, &block)?;
        self.text += text.len();
        Ok(())
    }

    /// Bloco final, com o que faltava. Devolve o tamanho do arquivo.
    fn close(mut self, kind: u8, text: &str) -> Result<u64> {
        let block = self
            .stream
            .encrypt_last(pack(kind, text)?.as_slice())
            .map_err(sealed)?;
        Ok(self.bytes + write_frame(&mut self.file, &block)?)
    }
}

fn pack(kind: u8, text: &str) -> Result<Vec<u8>> {
    let mut encoder = DeflateEncoder::new(Vec::new(), Compression::default());
    encoder.write_all(&[kind]).map_err(io)?;
    encoder.write_all(text.as_bytes()).map_err(io)?;
    encoder.finish().map_err(io)
}

fn unpack(block: &[u8]) -> Option<(u8, String)> {
    let mut bytes = Vec::new();
    DeflateDecoder::new(block)
        .take(MAX_BLOCK_TEXT as u64 + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    if bytes.is_empty() || bytes.len() > MAX_BLOCK_TEXT {
        return None;
    }
    let kind = bytes.remove(0);
    Some((kind, String::from_utf8(bytes).ok()?))
}

/// Tamanho e bloco numa escrita só: uma queda no meio deixa no máximo o último bloco cortado.
fn write_frame(file: &mut File, block: &[u8]) -> Result<u64> {
    let len = u32::try_from(block.len()).map_err(|_| StoreError::HistoryFile)?;
    let mut frame = Vec::with_capacity(4 + block.len());
    frame.extend_from_slice(&len.to_le_bytes());
    frame.extend_from_slice(block);
    file.write_all(&frame).map_err(io)?;
    Ok(frame.len() as u64)
}

fn read_part(
    path: &Path,
    master: &[u8; KEY],
    name: &str,
    number: u32,
) -> Result<(String, PartEnd)> {
    let mut data = Vec::new();
    File::open(path)
        .and_then(|f| f.take(MAX_PART_FILE + 1).read_to_end(&mut data))
        .map_err(io)?;
    let damaged = |text| Ok((text, PartEnd::Damaged));
    if data.len() as u64 > MAX_PART_FILE || data.len() < HEADER || !data.starts_with(MAGIC) {
        return damaged(String::new());
    }
    let (header, mut rest) = data.split_at(HEADER);
    let header = &header[MAGIC.len()..];
    let (nonce, header) = header.split_at(NONCE);
    let (wrapped, stream_nonce) = header.split_at(KEY + TAG);
    let (Ok(nonce), Ok(stream_nonce)) = (
        Nonce::<Aes256Gcm>::try_from(nonce),
        StreamNonce::<Aes256Gcm, Stream>::try_from(stream_nonce),
    ) else {
        return damaged(String::new());
    };
    let opened = cipher(master)?.decrypt(
        &nonce,
        Payload {
            msg: wrapped,
            aad: &part_aad(name, number),
        },
    );
    let Ok(key) = opened.map(Zeroizing::new) else {
        return damaged(String::new());
    };
    let aead = Aes256Gcm::new_from_slice(&key).map_err(|_| StoreError::HistoryFile)?;
    let mut stream = DecryptorBE32::from_aead(aead.clone(), &stream_nonce);
    let mut text = String::new();
    let mut position = 0;
    loop {
        // Bloco cortado no fim do arquivo: o app caiu gravando, ou está gravando agora.
        let Some((len, tail)) = rest.split_first_chunk::<4>() else {
            return Ok((text, PartEnd::Cut));
        };
        let len = u32::from_le_bytes(*len) as usize;
        if len > MAX_FRAME {
            return damaged(text);
        }
        let Some((block, tail)) = tail.split_at_checked(len) else {
            return Ok((text, PartEnd::Cut));
        };
        rest = tail;
        if let Ok(plain) = stream.decrypt_next(block) {
            position += 1;
            match unpack(&plain) {
                Some((DATA, more)) => text.push_str(&more),
                _ => return damaged(text),
            }
            continue;
        }
        // Não é um bloco comum: só pode ser o final, e nada vem depois dele.
        let last = StreamBE32::<Aes256Gcm>::from_aead_at(aead, &stream_nonce, position, block);
        return match last.as_deref().and_then(unpack) {
            Some((kind @ (PART_END | SESSION_END), more)) if rest.is_empty() => {
                text.push_str(&more);
                let end = if kind == SESSION_END {
                    PartEnd::Session
                } else {
                    PartEnd::Part
                };
                Ok((text, end))
            }
            _ => damaged(text),
        };
    }
}

/// Abre o bloco `position` como **final** do STREAM.
trait LastBlock {
    fn from_aead_at(
        aead: Aes256Gcm,
        nonce: &StreamNonce<Aes256Gcm, Stream>,
        position: u32,
        block: &[u8],
    ) -> Option<Vec<u8>>;
}

impl LastBlock for Stream {
    fn from_aead_at(
        aead: Aes256Gcm,
        nonce: &StreamNonce<Aes256Gcm, Stream>,
        position: u32,
        block: &[u8],
    ) -> Option<Vec<u8>> {
        use aead_stream::{NewStream, StreamPrimitive};
        <Self as NewStream<Aes256Gcm>>::from_aead(aead, nonce)
            .decrypt(position, true, block)
            .ok()
    }
}

/// Sessão sendo guardada. Largar sem [`finish`](Self::finish) deixa a sessão como interrompida.
pub struct HistoryRecording {
    history: Arc<History>,
    id: Id,
    file: String,
    master: Zeroizing<[u8; KEY]>,
    number: u32,
    part: Option<Part>,
    /// Partes fechadas que continuam em disco: número e tamanho.
    closed: Vec<(u32, u64)>,
    buffer: String,
}

impl std::fmt::Debug for HistoryRecording {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HistoryRecording").finish_non_exhaustive()
    }
}

impl HistoryRecording {
    pub fn id(&self) -> Id {
        self.id
    }

    /// Uma linha do terminal. Vai para o disco quando junta um bloco ou no [`flush`](Self::flush).
    pub fn line(&mut self, at: i64, text: &str) -> Result<()> {
        self.buffer.push_str(&at.to_string());
        self.buffer.push('\t');
        // O texto não pode criar uma linha falsa.
        self.buffer
            .extend(text.chars().filter(|c| !matches!(c, '\n' | '\r')));
        self.buffer.push('\n');
        if self.buffer.len() >= BLOCK_TEXT {
            self.flush()?;
        }
        Ok(())
    }

    pub fn flush(&mut self) -> Result<()> {
        if self.buffer.is_empty() {
            return Ok(());
        }
        let limits = self.history.limits;
        let part = self.part.as_mut().ok_or(StoreError::HistoryFile)?;
        if part.bytes >= limits.part_bytes || part.text >= limits.part_text {
            self.next_part()?;
        } else {
            part.append(&self.buffer)?;
            self.buffer.clear();
        }
        self.update_index("open")
    }

    /// Fecha a parte com o que está esperando e abre outra. Parte demais: sai a mais antiga depois
    /// da primeira.
    fn next_part(&mut self) -> Result<()> {
        let part = self.part.take().ok_or(StoreError::HistoryFile)?;
        self.closed
            .push((self.number, part.close(PART_END, &self.buffer)?));
        self.buffer.clear();
        self.number += 1;
        let path = self.history.part_path(&self.file, self.number);
        self.part = Some(Part::create(&path, &self.master, &self.file, self.number)?);
        while self.closed.len() + 1 > self.history.limits.max_parts.max(2) {
            let (old, _) = self.closed.remove(1);
            std::fs::remove_file(self.history.part_path(&self.file, old)).map_err(io)?;
        }
        let _ = self.history.clean();
        Ok(())
    }

    fn update_index(&self, state: &str) -> Result<()> {
        let current = self.part.as_ref().map_or(0, |p| p.bytes);
        let bytes = current + self.closed.iter().map(|(_, b)| b).sum::<u64>();
        let changed = self.history.store.conn().execute(
            "UPDATE history_sessions SET ended_at = ?2, bytes = ?3, state = ?4 WHERE id = ?1",
            params![
                self.id,
                now(),
                i64::try_from(bytes).unwrap_or(i64::MAX),
                state
            ],
        )?;
        if changed == 0 {
            // O host foi apagado com a sessão aberta: o texto vai junto.
            return Err(StoreError::NotFound);
        }
        Ok(())
    }

    /// Fim da sessão.
    pub fn finish(mut self) -> Result<()> {
        if let Some(part) = self.part.take() {
            let bytes = part.close(SESSION_END, &self.buffer)?;
            self.closed.push((self.number, bytes));
            self.update_index("ended")?;
        }
        Ok(())
    }
}

impl Drop for HistoryRecording {
    fn drop(&mut self) {
        self.part = None;
        // Terminou com erro: não fica "em andamento" para sempre.
        let marked = self.history.store.conn().execute(
            "UPDATE history_sessions SET state = 'interrupted' WHERE id = ?1 AND state = 'open'",
            [self.id],
        );
        let exists = marked.is_ok_and(|n| n > 0) || self.history.file_of(self.id).is_ok();
        if !exists {
            let _ = self.history.remove_parts(|f| f == self.file);
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::model::Protocol;
    use crate::secret::MemorySecretStore;

    struct Cena {
        history: Arc<History>,
        host: Id,
        dir: PathBuf,
    }

    impl Drop for Cena {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    fn store() -> Arc<Store> {
        Arc::new(Store::open_in_memory(Box::new(MemorySecretStore::new())).unwrap())
    }

    fn cena(limits: HistoryLimits) -> Cena {
        let dir =
            std::env::temp_dir().join(format!("rumvex-hist-{}", hex(&random::<8>().unwrap())));
        let store = store();
        let host = store
            .ensure_host("192.0.2.1", 22, Protocol::Ssh)
            .unwrap()
            .id;
        let history = Arc::new(History::open(store, dir.clone(), limits).unwrap());
        Cena { history, host, dir }
    }

    impl Cena {
        fn guarda(&self, linhas: &[&str]) -> Id {
            let mut r = self.history.start(self.host).unwrap();
            for l in linhas {
                r.line(100, l).unwrap();
                r.flush().unwrap();
            }
            let id = r.id();
            r.finish().unwrap();
            id
        }
        fn arquivos(&self) -> Vec<PathBuf> {
            let mut v: Vec<_> = std::fs::read_dir(&self.dir)
                .unwrap()
                .map(|e| e.unwrap().path())
                .filter(|p| !p.ends_with(LOCK_FILE))
                .collect();
            v.sort();
            v
        }
        fn le(&self, id: Id) -> (String, bool, bool) {
            let (mut text, mut gap, mut damaged) = (String::new(), false, false);
            let mut next = None;
            loop {
                let page = self.history.read(id, next).unwrap();
                text.push_str(&page.text);
                gap |= page.gap;
                damaged |= page.damaged;
                next = page.next;
                if next.is_none() {
                    return (text, gap, damaged);
                }
            }
        }
        fn estado(&self, id: Id) -> HistoryState {
            let todas = self.history.sessions(self.host).unwrap();
            todas.iter().find(|s| s.id == id).unwrap().state
        }
    }

    #[test]
    fn desligado_por_padrao_e_liga_por_host() {
        let c = cena(HistoryLimits::default());
        assert!(!c.history.is_enabled(c.host).unwrap());
        c.history.set_enabled(c.host, true).unwrap();
        assert!(c.history.is_enabled(c.host).unwrap());
        assert!(matches!(
            c.history.is_enabled(999),
            Err(StoreError::NotFound)
        ));
        assert!(matches!(
            c.history.set_enabled(999, true),
            Err(StoreError::NotFound)
        ));
    }

    #[test]
    fn ida_e_volta_sem_texto_aberto_no_disco() {
        let c = cena(HistoryLimits::default());
        let id = c.guarda(&["SW-LAB-01# show ver", "community SEGREDO-LAB", "a\nb"]);
        let (text, gap, damaged) = c.le(id);
        assert_eq!(
            text,
            "100\tSW-LAB-01# show ver\n100\tcommunity SEGREDO-LAB\n100\tab\n"
        );
        assert!(!gap && !damaged);
        assert_eq!(c.estado(id), HistoryState::Ended);
        for arquivo in c.arquivos() {
            let bytes = std::fs::read(&arquivo).unwrap();
            assert!(!bytes.windows(7).any(|w| w == b"SEGREDO"));
            assert!(!arquivo.to_string_lossy().contains("192.0.2.1"));
        }
        let tamanho: u64 = c
            .arquivos()
            .iter()
            .map(|a| a.metadata().unwrap().len())
            .sum();
        let sessoes = c.history.sessions(c.host).unwrap();
        assert_eq!(sessoes[0].bytes, i64::try_from(tamanho).unwrap());
    }

    #[test]
    fn arquivo_alterado_cortado_ou_trocado_e_percebido() {
        let c = cena(HistoryLimits::default());
        let id = c.guarda(&["um", "dois", "tres"]);
        let outra = c.guarda(&["outra", "sessao", "aqui"]);
        let (file, _) = c.history.file_of(id).unwrap();
        let path = c.history.part_path(&file, 0);
        let bom = std::fs::read(&path).unwrap();
        // Um byte mudado, em qualquer lugar do arquivo.
        for i in 0..bom.len() {
            let mut ruim = bom.clone();
            ruim[i] ^= 1;
            std::fs::write(&path, &ruim).unwrap();
            assert!(c.le(id).2, "byte {i}");
        }
        // Cortado em qualquer ponto.
        for i in 0..bom.len() {
            std::fs::write(&path, &bom[..i]).unwrap();
            assert!(c.le(id).2, "corte {i}");
        }
        // Algo a mais no fim.
        let mut mais = bom.clone();
        mais.extend_from_slice(&[0; 8]);
        std::fs::write(&path, &mais).unwrap();
        assert!(c.le(id).2);
        // Dois primeiros blocos trocados de ordem.
        let tamanho =
            |at: usize| 4 + u32::from_le_bytes(bom[at..at + 4].try_into().unwrap()) as usize;
        let (a, b) = (HEADER, HEADER + tamanho(HEADER));
        let fim = b + tamanho(b);
        let mut troca = bom[..a].to_vec();
        troca.extend_from_slice(&bom[b..fim]);
        troca.extend_from_slice(&bom[a..b]);
        troca.extend_from_slice(&bom[fim..]);
        std::fs::write(&path, &troca).unwrap();
        assert!(c.le(id).2);
        // Arquivo de outra sessão no lugar.
        let (file2, _) = c.history.file_of(outra).unwrap();
        std::fs::copy(c.history.part_path(&file2, 0), &path).unwrap();
        assert_eq!(c.le(id), (String::new(), false, true));
        std::fs::write(&path, &bom).unwrap();
        assert!(!c.le(id).2);
    }

    #[test]
    fn app_que_caiu_deixa_a_sessao_interrompida_e_legivel() {
        let c = cena(HistoryLimits::default());
        let mut r = c.history.start(c.host).unwrap();
        let id = r.id();
        r.line(1, "antes").unwrap();
        r.flush().unwrap();
        r.line(2, "perdida").unwrap();
        // Lendo enquanto grava: sem alarme falso.
        assert_eq!(c.le(id), ("1\tantes\n".into(), false, false));
        assert!(matches!(c.history.delete(id), Err(StoreError::Conflict(_))));
        c.history.delete_all(c.host).unwrap();
        // Queda: nada roda no fim.
        std::mem::forget(r);
        // Com o primeiro Rumvex vivo, um segundo não mexe na sessão dele.
        let limits = HistoryLimits::default();
        let segundo = History::open(Arc::clone(&c.history.store), c.dir.clone(), limits).unwrap();
        assert_eq!(
            segundo.sessions(c.host).unwrap()[0].state,
            HistoryState::Open
        );
        assert!(matches!(segundo.delete(id), Err(StoreError::Conflict(_))));
        drop(segundo);
        // O sistema solta a trava quando o processo morre.
        c.history._instance.as_ref().unwrap().unlock().unwrap();
        let depois = History::open(Arc::clone(&c.history.store), c.dir.clone(), limits).unwrap();
        assert_eq!(
            depois.sessions(c.host).unwrap()[0].state,
            HistoryState::Interrupted
        );
        assert_eq!(c.le(id), ("1\tantes\n".into(), false, false));
        depois.delete(id).unwrap();
        assert!(c.arquivos().is_empty());
    }

    #[test]
    fn sessao_enorme_perde_o_meio_e_guarda_comeco_e_fim() {
        let c = cena(HistoryLimits {
            part_bytes: 300,
            max_parts: 3,
            ..HistoryLimits::default()
        });
        let linhas: Vec<String> = (0..60).map(|i| format!("linha {i}")).collect();
        let id = c.guarda(&linhas.iter().map(String::as_str).collect::<Vec<_>>());
        assert!(c.arquivos().len() <= 3, "{}", c.arquivos().len());
        let (text, gap, damaged) = c.le(id);
        assert!(text.contains("linha 0\n") && text.contains("linha 59\n"));
        assert!(!text.contains("linha 25\n"));
        assert!(gap && !damaged);
    }

    #[test]
    fn prazo_espaco_total_e_arquivo_sem_indice() {
        let c = cena(HistoryLimits::default());
        let velha = c.guarda(&["velha"]);
        let nova = c.guarda(&["nova"]);
        c.history
            .store
            .conn()
            .execute(
                "UPDATE history_sessions SET ended_at = ?2 WHERE id = ?1",
                params![velha, now() - 31 * 24 * 3600],
            )
            .unwrap();
        let solto = c.dir.join("abc.0.nphist");
        std::fs::write(&solto, b"x").unwrap();
        // Arquivo que não é do histórico: não mexe.
        let alheio = c.dir.join("leia-me.txt");
        std::fs::write(&alheio, b"x").unwrap();
        c.history.clean().unwrap();
        let ids: Vec<Id> = c
            .history
            .sessions(c.host)
            .unwrap()
            .iter()
            .map(|s| s.id)
            .collect();
        assert_eq!(ids, [nova]);
        assert!(!solto.exists() && alheio.exists());
        assert_eq!(c.arquivos().len(), 2);

        let c = cena(HistoryLimits {
            max_total: 400,
            ..HistoryLimits::default()
        });
        let ids: Vec<Id> = (0..6).map(|_| c.guarda(&["x"])).collect();
        c.history.clean().unwrap();
        let sobrou = c.history.sessions(c.host).unwrap();
        assert!(sobrou.iter().map(|s| s.bytes).sum::<i64>() <= 400);
        assert_eq!(sobrou[0].id, ids[5], "fica a mais nova");
    }

    #[test]
    fn apagar_o_host_leva_o_historico_mesmo_gravando() {
        let c = cena(HistoryLimits::default());
        c.guarda(&["um"]);
        let mut r = c.history.start(c.host).unwrap();
        r.line(1, "dois").unwrap();
        c.history.store.delete_host(c.host).unwrap();
        c.history.clean().unwrap();
        assert!(r.flush().is_err());
        drop(r);
        assert!(c.arquivos().is_empty());
    }

    #[test]
    fn outro_equipamento_no_mesmo_ip_nao_herda_o_historico() {
        let c = cena(HistoryLimits::default());
        let store = &c.history.store;
        c.history.set_enabled(c.host, true).unwrap();
        c.guarda(&["do cliente antigo"]);
        store
            .trust_host_key("192.0.2.1", 22, "ssh-ed25519", "SHA256:a")
            .unwrap();
        let antiga = store.known_host("192.0.2.1", 22).unwrap().unwrap();
        store
            .replace_equipment(&antiga, "ssh-ed25519", "SHA256:b")
            .unwrap();
        c.history.clean().unwrap();
        assert!(!c.history.is_enabled(c.host).unwrap());
        assert!(c.history.sessions(c.host).unwrap().is_empty());
        assert!(c.arquivos().is_empty());
    }

    #[test]
    fn varias_sessoes_comecando_juntas_nao_perdem_arquivo() {
        let c = cena(HistoryLimits::default());
        std::thread::scope(|scope| {
            for _ in 0..8 {
                scope.spawn(|| {
                    for _ in 0..10 {
                        c.guarda(&["x"]);
                    }
                });
            }
        });
        let todas = c.history.sessions(c.host).unwrap();
        assert_eq!((todas.len(), c.arquivos().len()), (80, 80));
    }

    #[test]
    fn sem_a_chave_do_cofre_nao_abre() {
        let c = cena(HistoryLimits::default());
        let id = c.guarda(&["um"]);
        c.history.store.secrets.delete(MASTER_KEY).unwrap();
        assert!(matches!(
            c.history.read(id, None),
            Err(StoreError::Conflict(_))
        ));
        // Chave nova não abre o que é antigo.
        c.history.master_key(true).unwrap();
        assert_eq!(c.le(id), (String::new(), false, true));
    }

    /// Medição (ADR-0006): `cargo test -p rumvex-store --release medir -- --ignored --nocapture`.
    #[test]
    #[ignore = "medição, não teste"]
    fn medir_tamanho() {
        let c = cena(HistoryLimits::default());
        for total in [2_000u32, 30_000] {
            let mut r = c.history.start(c.host).unwrap();
            let mut texto = 0;
            let mut semente = 7u32;
            for i in 0..total {
                semente = semente.wrapping_mul(1_103_515_245).wrapping_add(12_345);
                let n = semente >> 16;
                let linha = match i % 6 {
                    0 => format!(
                        "GigabitEthernet0/{}/{} is up, line protocol is up",
                        n % 8,
                        n % 48
                    ),
                    1 => format!("  Internet address is 192.0.2.{}/30", n % 255),
                    2 => format!(
                        "  5 minute input rate {} bits/sec, {} packets/sec",
                        n * 971,
                        n % 9999
                    ),
                    3 => format!(
                        "     {} input errors, {} CRC, 0 frame, 0 overrun",
                        n % 77,
                        n % 50
                    ),
                    4 => format!(
                        " neighbor 198.51.100.{} remote-as {}",
                        n % 255,
                        64_512 + n % 1000
                    ),
                    _ => format!(
                        "  MTU 1500 bytes, BW 1000000 Kbit/sec, reliability {}/255",
                        n % 256
                    ),
                };
                texto += linha.len() + 1;
                r.line(1_800_000_000 + i64::from(i / 40), &linha).unwrap();
            }
            let id = r.id();
            r.finish().unwrap();
            let s = c.history.sessions(c.host).unwrap();
            let bytes = s.iter().find(|s| s.id == id).unwrap().bytes;
            println!("{total} linhas: texto {texto} B, em disco {bytes} B");
        }
    }
}
