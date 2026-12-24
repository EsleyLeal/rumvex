# ADR-0001 — Stack tecnológica

- **Status:** aceita
- **Data:** 2026-12-15

## Contexto
O Rumvex precisa substituir o MobaXterm no uso diário (SSH, Telnet, Serial, SFTP, shell local, túneis), começando pelo Windows, com código portável para Linux/macOS. Requisitos: muitas sessões simultâneas, saída intensa sem travar, segredos protegidos, binário leve.

## Decisão
| Camada | Escolha |
|---|---|
| Casca desktop | Tauri 2 |
| Backend | Rust + tokio |
| SSH / SFTP | russh / russh-sftp |
| Telnet | implementação própria sobre tokio TCP |
| Serial | serialport |
| Shell local | portable-pty (ConPTY) |
| Banco | SQLite via rusqlite (`bundled`) |
| Segredos | keyring (Windows Credential Manager) |
| Frontend | React + TypeScript + Vite |
| Terminal | xterm.js com addon WebGL |

Versões verificadas em 2026-12-15: Tauri 2.13.1, russh 0.66.1, russh-sftp 4.0.0, portable-pty 0.9.0, rusqlite 0.44.0, keyring 4.2.0, serialport 4.10.1, @xterm/xterm 6.0.0, React 19.3.1.

## Alternativas consideradas
- **Electron + ssh2 (Node):** ecossistema maduro, mas binário e memória maiores e backend em JS. Descartada.
- **UI nativa em Rust (egui/wgpu):** desempenho máximo, porém custo alto para telas ricas (sessões, SFTP). Descartada.
- **ssh2 crate (libssh2):** dependência C e API síncrona. Preferido russh (Rust puro, async).
- **sqlx:** async e checagem em compile-time, mas complexidade desnecessária para um arquivo local. Preferido rusqlite.

## Consequências
- (+) Backend nativo e seguro em memória; core testável sem UI.
- (−) russh é 0.x: mudanças de API frequentes → isolado atrás da trait `Transport`, versão fixada no lockfile.
- (−) portable-pty sem release desde fev/2025 → validar na Fase 1; plano B: ConPTY direto via crate `windows`.
- Pendente: compatibilidade do TypeScript 7 com o tooling (decidir no scaffold; fallback 6.x).
