# Contribuindo com o Rumvex

Obrigado pelo interesse! Contribuições são bem-vindas — do relato de um bug a um PR. O direcionamento do projeto é do mantenedor (Esley Leal).

## Antes de começar

- Para **mudanças grandes**, abra uma **issue** primeiro para combinar a abordagem. Isso evita trabalho perdido.
- Para **vulnerabilidades de segurança**, **não** abra issue pública: siga o [SECURITY.md](SECURITY.md) (GitHub Security Advisories).
- Ao participar, você concorda com o [Código de Conduta](CODE_OF_CONDUCT.md).

## Princípios do projeto

- **O terminal é o núcleo.** Recursos de apoio nunca podem comprometer conectar, digitar e ler a saída.
- **Segurança inegociável:** segredos só no cofre do SO; nunca no banco, em config, em log ou de volta para a interface. SSH exige verificação de host key.
- **Nada interno em exemplos:** use apenas IPs de documentação (RFC 5737 — `192.0.2.x`, `198.51.100.x`, `203.0.113.x`) e nomes fictícios. Nunca envie dado real de equipamento, cliente ou rede.

## Ambiente

Pré-requisitos: Rust (edition 2024), Node.js, e as dependências do Tauri 2.

```bash
npm install
npm run tauri dev     # sobe o app em modo desenvolvimento
```

## Antes de abrir o PR

- Rust: `cargo fmt --all -- --check` · `cargo clippy --workspace --all-targets -- -D warnings` · `cargo test --workspace`
- Front: `npm run typecheck` · `npm run lint` · `npm test`
- Commits no padrão [Conventional Commits](https://www.conventionalcommits.org/) (`feat:`, `fix:`, `docs:`…).
- Descreva no PR **o que** muda e **o que foi testado**.

Mudanças que tocam credenciais, host keys, IPC ou dependências passam por revisão de segurança.
