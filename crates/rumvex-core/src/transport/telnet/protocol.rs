//! Protocolo Telnet sem rede: separa o texto dos comandos (IAC) e decide as respostas.
//!
//! Só aceitamos o necessário para um terminal (RFC 854, 855, 857, 858, 1073, 1091):
//! - do servidor: ECHO e SUPPRESS-GO-AHEAD;
//! - nossas: SUPPRESS-GO-AHEAD, TERMINAL-TYPE e NAWS (tamanho da janela).
//!
//! Todo o resto é recusado, inclusive ENVIRON (o servidor não lê variáveis deste computador).
//! Opção aceita só é respondida quando muda de estado (RFC 1143), e cada recusa é dita uma vez:
//! servidor que insiste não gera laço.

pub(super) const IAC: u8 = 255;
const DONT: u8 = 254;
const DO: u8 = 253;
const WONT: u8 = 252;
const WILL: u8 = 251;
const SB: u8 = 250;
const SE: u8 = 240;

const ECHO: u8 = 1;
const SUPPRESS_GO_AHEAD: u8 = 3;
const TERMINAL_TYPE: u8 = 24;
const NAWS: u8 = 31;

const TTYPE_IS: u8 = 0;
const TTYPE_SEND: u8 = 1;

/// Tipo de terminal anunciado. `xterm` e não `xterm-256color`: equipamento antigo conhece.
const TERM: &[u8] = b"xterm";
/// Maior subnegociação guardada; o que passar disso é descartado.
const MAX_SUBNEGOTIATION: usize = 256;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum State {
    Data,
    /// Depois de um CR: um NUL em seguida faz parte do fim de linha e sai.
    Cr,
    Iac,
    Option(u8),
    Sub,
    SubIac,
}

/// O que saiu de um bloco recebido. `Debug` não existe de propósito (tem conteúdo da sessão).
#[derive(Default)]
pub(super) struct Received {
    /// Texto para o terminal.
    pub data: Vec<u8>,
    /// Bytes a devolver ao servidor.
    pub reply: Vec<u8>,
    /// O servidor passou a querer (ou deixou de querer) o tamanho da janela.
    pub naws: Option<bool>,
}

/// Estado da negociação de uma conexão.
pub(super) struct Negotiator {
    state: State,
    sub: Vec<u8>,
    /// Opções ligadas do nosso lado e do lado do servidor.
    local: [bool; 256],
    remote: [bool; 256],
    /// Opções já recusadas, dos dois lados.
    refused_local: [bool; 256],
    refused_remote: [bool; 256],
}

impl Negotiator {
    pub fn new() -> Self {
        Self {
            state: State::Data,
            sub: Vec::new(),
            local: [false; 256],
            remote: [false; 256],
            refused_local: [false; 256],
            refused_remote: [false; 256],
        }
    }

    /// Processa um bloco da rede. Comandos podem vir partidos entre blocos.
    pub fn receive(&mut self, bytes: &[u8]) -> Received {
        let mut out = Received {
            data: Vec::with_capacity(bytes.len()),
            ..Received::default()
        };
        for &b in bytes {
            self.state = match (self.state, b) {
                (State::Data | State::Cr, IAC) => State::Iac,
                (State::Cr, 0) => State::Data,
                (State::Data | State::Cr, b) => {
                    out.data.push(b);
                    if b == b'\r' { State::Cr } else { State::Data }
                }
                // IAC IAC = um byte 255 de dados.
                (State::Iac, IAC) => {
                    out.data.push(IAC);
                    State::Data
                }
                (State::Iac, WILL | WONT | DO | DONT) => State::Option(b),
                (State::Iac, SB) => {
                    self.sub.clear();
                    State::Sub
                }
                // NOP, GA, DM, AYT…: nada a fazer.
                (State::Iac, _) => State::Data,
                (State::Option(command), option) => {
                    self.negotiate(command, option, &mut out);
                    State::Data
                }
                (State::Sub, IAC) => State::SubIac,
                (State::Sub, b) => {
                    self.push_sub(b);
                    State::Sub
                }
                (State::SubIac, SE) => {
                    self.subnegotiation(&mut out);
                    State::Data
                }
                (State::SubIac, IAC) => {
                    self.push_sub(IAC);
                    State::Sub
                }
                // Subnegociação malformada: descarta e volta ao texto.
                (State::SubIac, _) => State::Data,
            };
        }
        out
    }

    fn push_sub(&mut self, b: u8) {
        if self.sub.len() < MAX_SUBNEGOTIATION {
            self.sub.push(b);
        }
    }

    fn negotiate(&mut self, command: u8, option: u8, out: &mut Received) {
        let index = usize::from(option);
        match command {
            WILL | WONT => {
                let want = command == WILL;
                if want && !matches!(option, ECHO | SUPPRESS_GO_AHEAD) {
                    if !std::mem::replace(&mut self.refused_remote[index], true) {
                        out.reply.extend([IAC, DONT, option]);
                    }
                } else if self.remote[index] != want {
                    self.remote[index] = want;
                    out.reply
                        .extend([IAC, if want { DO } else { DONT }, option]);
                }
            }
            _ => {
                let want = command == DO;
                if want && !matches!(option, SUPPRESS_GO_AHEAD | TERMINAL_TYPE | NAWS) {
                    if !std::mem::replace(&mut self.refused_local[index], true) {
                        out.reply.extend([IAC, WONT, option]);
                    }
                } else if self.local[index] != want {
                    self.local[index] = want;
                    out.reply
                        .extend([IAC, if want { WILL } else { WONT }, option]);
                    if option == NAWS {
                        out.naws = Some(want);
                    }
                }
            }
        }
    }

    fn subnegotiation(&mut self, out: &mut Received) {
        if self.sub == [TERMINAL_TYPE, TTYPE_SEND] && self.local[usize::from(TERMINAL_TYPE)] {
            out.reply.extend([IAC, SB, TERMINAL_TYPE, TTYPE_IS]);
            out.reply.extend(TERM);
            out.reply.extend([IAC, SE]);
        }
        self.sub.clear();
    }
}

/// O que o usuário digitou, no formato da rede: Enter (CR) vira CR LF e o byte 255 é dobrado.
pub(super) fn encode_input(data: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len() + 8);
    let mut previous = 0;
    for &b in data {
        match b {
            b'\r' => out.extend(b"\r\n"),
            // O LF de um CR LF já saiu junto com o CR.
            b'\n' if previous == b'\r' => {}
            IAC => out.extend([IAC, IAC]),
            b => out.push(b),
        }
        previous = b;
    }
    out
}

/// Mensagem com o tamanho da janela (NAWS).
pub(super) fn window_size(cols: u16, rows: u16) -> Vec<u8> {
    let mut out = vec![IAC, SB, NAWS];
    for b in cols.to_be_bytes().into_iter().chain(rows.to_be_bytes()) {
        out.push(b);
        if b == IAC {
            out.push(IAC);
        }
    }
    out.extend([IAC, SE]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn abertura_tipica_de_switch() {
        let mut n = Negotiator::new();
        let r = n.receive(&[
            IAC,
            WILL,
            ECHO,
            IAC,
            WILL,
            SUPPRESS_GO_AHEAD,
            IAC,
            DO,
            TERMINAL_TYPE,
            IAC,
            DO,
            NAWS,
            b'l',
            b'o',
            b'g',
            b'i',
            b'n',
            b':',
        ]);
        assert_eq!(r.data, b"login:");
        assert_eq!(
            r.reply,
            [
                IAC,
                DO,
                ECHO,
                IAC,
                DO,
                SUPPRESS_GO_AHEAD,
                IAC,
                WILL,
                TERMINAL_TYPE,
                IAC,
                WILL,
                NAWS
            ]
        );
        assert_eq!(r.naws, Some(true));
    }

    #[test]
    fn opcao_repetida_nao_e_respondida_de_novo() {
        let mut n = Negotiator::new();
        assert!(!n.receive(&[IAC, WILL, ECHO]).reply.is_empty());
        assert!(n.receive(&[IAC, WILL, ECHO]).reply.is_empty());
        assert_eq!(n.receive(&[IAC, WONT, ECHO]).reply, [IAC, DONT, ECHO]);
        assert!(
            n.receive(&[IAC, WONT, ECHO, IAC, DONT, 99])
                .reply
                .is_empty()
        );
    }

    #[test]
    fn recusa_o_que_nao_usa_inclusive_variaveis_de_ambiente() {
        let mut n = Negotiator::new();
        // 39 = NEW-ENVIRON, 36 = ENVIRON, 34 = LINEMODE, 0 = BINARY.
        for option in [39, 36, 34, 0] {
            assert_eq!(n.receive(&[IAC, DO, option]).reply, [IAC, WONT, option]);
            assert_eq!(n.receive(&[IAC, WILL, option]).reply, [IAC, DONT, option]);
            // Insistir não gera laço.
            assert!(
                n.receive(&[IAC, DO, option, IAC, WILL, option])
                    .reply
                    .is_empty()
            );
        }
        // Pedido de variáveis sem ter sido aceito: silêncio.
        assert!(n.receive(&[IAC, SB, 39, 1, IAC, SE]).reply.is_empty());
        // Tipo de terminal também só depois de aceito.
        assert!(
            n.receive(&[IAC, SB, TERMINAL_TYPE, TTYPE_SEND, IAC, SE])
                .reply
                .is_empty()
        );
    }

    #[test]
    fn comandos_partidos_byte_a_byte_dao_o_mesmo_resultado() {
        let entrada = [
            b'a',
            IAC,
            DO,
            TERMINAL_TYPE,
            IAC,
            SB,
            TERMINAL_TYPE,
            TTYPE_SEND,
            IAC,
            SE,
            b'b',
            IAC,
            IAC,
            IAC,
            241,
            b'\r',
            0,
            b'\n',
            b'c',
        ];
        let inteiro = Negotiator::new().receive(&entrada);
        let mut n = Negotiator::new();
        let (mut data, mut reply) = (Vec::new(), Vec::new());
        for b in entrada {
            let r = n.receive(&[b]);
            data.extend(r.data);
            reply.extend(r.reply);
        }
        assert_eq!(data, inteiro.data);
        assert_eq!(reply, inteiro.reply);
        assert_eq!(data, [b'a', b'b', IAC, b'\r', b'\n', b'c']);
        assert_eq!(
            reply[..7],
            [IAC, WILL, TERMINAL_TYPE, IAC, SB, TERMINAL_TYPE, 0]
        );
        assert_eq!(&reply[7..12], TERM);
    }

    #[test]
    fn subnegociacao_gigante_nao_cresce_sem_limite() {
        let mut n = Negotiator::new();
        n.receive(&[IAC, SB]);
        let r = n.receive(&vec![7; 100_000]);
        assert!(r.data.is_empty());
        assert_eq!(n.sub.len(), MAX_SUBNEGOTIATION);
        assert_eq!(n.receive(&[IAC, SE, b'x']).data, b"x");
    }

    #[test]
    fn enter_vira_crlf_e_255_e_dobrado() {
        assert_eq!(encode_input(b"show ver\r"), b"show ver\r\n");
        assert_eq!(encode_input(b"a\r\nb\r"), b"a\r\nb\r\n");
        assert_eq!(encode_input(b"\r\r"), b"\r\n\r\n");
        assert_eq!(encode_input(&[IAC, 3]), [IAC, IAC, 3]);
    }

    #[test]
    fn tamanho_da_janela_dobra_o_255() {
        assert_eq!(window_size(80, 24), [IAC, SB, NAWS, 0, 80, 0, 24, IAC, SE]);
        assert_eq!(
            window_size(255, 24),
            [IAC, SB, NAWS, 0, 255, 255, 0, 24, IAC, SE]
        );
    }
}
