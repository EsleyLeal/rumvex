# Arquitetura — visão geral

> Mantenha este documento atualizado quando a estrutura mudar. Decisões ficam em `docs/adr/`.

```
┌──────────── UI (React + TS, WebView2) ───────────────────────┐
│ Abas/splits · xterm.js · Sessões · SFTP · Túneis · Config    │
└───────────────▲──────────────────────────┬───────────────────┘
   Channel (stream de saída)           invoke (comandos/entrada)
┌───────────────┴──────────────────────────▼───────────────────┐
│ src-tauri: casca fina (commands, channels, capabilities)     │
├──────────────────────────────────────────────────────────────┤
│ rumvex-core (Rust puro, sem Tauri)                         │
│  SessionManager → trait Transport                            │
│   ├─ SshTransport (russh) ─ SFTP (russh-sftp) ─ túneis/jump  │
│   ├─ TelnetTransport (tokio TCP + negociação IAC própria)    │
│   ├─ SerialTransport (serialport, thread dedicada)           │
│   └─ LocalPtyTransport (portable-pty → ConPTY)               │
├──────────────────────────────────────────────────────────────┤
│ rumvex-store: SQLite (rusqlite) + keyring (Credential Mgr) │
└──────────────────────────────────────────────────────────────┘
```

## Camadas
| Camada | Responsabilidade | Não pode |
|---|---|---|
| UI (`src/`) | Renderizar, capturar teclado, gerenciar abas | Guardar segredos, falar protocolo |
| Casca (`src-tauri/`) | Traduzir IPC ⇄ core, aplicar capabilities | Conter regra de negócio |
| Core (`crates/rumvex-core`) | Sessões, protocolos, SFTP, túneis | Depender de Tauri/UI |
| Store (`crates/rumvex-store`) | Persistir sessões e preferências; segredos no keyring | Gravar segredos no SQLite |

## Fluxo de dados de uma sessão
1. UI chama `invoke("session_open", { profileId })` passando um `Channel` para a saída.
2. Casca pede ao core; o core busca o perfil no store e o segredo no keyring.
3. O `Transport` conecta; a saída é agrupada (~8–16 ms) e enviada pelo `Channel`.
4. Teclas digitadas → `invoke("session_write")`; redimensionamento → `invoke("session_resize")`.

## Extensões futuras
- `intelligence` (IA, pós-MVP): módulo separado que consome a saída das sessões. Desligado por padrão.
- Diagnósticos (ping, traceroute, teste de porta).
