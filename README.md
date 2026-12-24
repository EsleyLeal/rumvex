# Rumvex

**Terminal de rede open source para NOC, provedores e infraestrutura.**

Rumvex é um terminal desktop para quem opera redes: conecta em equipamentos por **SSH, Telnet, Serial** e em **shells locais**, com um gerenciador de sessões que guarda as credenciais no **cofre do sistema operacional** — nunca em texto puro. O princípio é simples: **o terminal é o núcleo**; os recursos de apoio nunca podem atrapalhar conectar, digitar e ler a saída.

> Status: **beta pública (0.1.x)**, em desenvolvimento ativo. Plataformas: **Windows** e **Linux** (`.deb`, beta, para Ubuntu 22.04+ e Debian 12+), em [Releases](https://github.com/EsleyLeal/rumvex/releases). macOS planejado.

## O que já faz

- **SSH** com senha, chave ou agente; verificação de host key (TOFU, bloqueia se a chave mudar); suporte a algoritmos legados por host, com aviso na aba.
- **Telnet** e **Serial/console** (porta COM), tratados como texto puro, com aviso visível.
- **Shell local**: PowerShell, cmd e WSL em abas.
- **Sessões salvas** em árvore (pastas, arrastar-e-soltar, busca, recentes), credenciais em grupos, **import/export** de credenciais cifrado (`.npcred`), senhas sempre no cofre do SO.
- **Login automático por host** (1 tentativa) e **backup de configuração** por fabricante, para arquivo.
- **Apoio ao analista** (só exibição, nunca altera a saída do equipamento): realce de cores por fabricante, fabricante do MAC pelo OUI do IEEE, informação de faixas especiais de IP/AS, biblioteca de comandos por fabricante/intenção.
- **Conforto**: busca na saída, zoom por aba, múltiplas janelas, atualização automática assinada.

## Planejado (roadmap 0.x)

- **SFTP / SCP** (navegador de arquivos) e **túneis SSH / jump host** — completam o MVP.
- Linux com interface gráfica como alvo de primeira classe; macOS.
- Realce e regras configuráveis pelo próprio usuário.

## Stack

Tauri 2 · Rust · React · TypeScript · xterm.js · SQLite (sessões) · cofre do SO (segredos).

## Documentação

- [Arquitetura](docs/architecture/overview.md)
- [Decisões (ADRs)](docs/adr/)
- [Modelo de ameaças](docs/security/threat-model.md)

## Segurança

Segredos ficam **só no cofre do sistema operacional**, nunca no banco, em config ou em log. Para reportar uma vulnerabilidade, veja [SECURITY.md](SECURITY.md) (use o GitHub Security Advisories — **não** abra issue pública).

## Contribuindo

Veja [CONTRIBUTING.md](CONTRIBUTING.md) e o [Código de Conduta](CODE_OF_CONDUCT.md). Contribuições são bem-vindas; o direcionamento do projeto é do mantenedor.

## Autor

Criado e mantido por **Esley Leal** · [GitHub](https://github.com/EsleyLeal) · [LinkedIn](https://www.linkedin.com/in/esleyleal).

## Licença

[Apache-2.0](LICENSE) · Copyright 2026 Esley Leal. Veja também [NOTICE](NOTICE) para os componentes de terceiros.
