# ADR-0007 — Console serial: crate `serialport`, threads e sessão sem host

- **Status:** aceita
- **Data:** 2026-12-23

## Contexto
No local, o técnico acessa o equipamento pelo cabo console (porta serial / adaptador USB-serial),
como faz hoje no PuTTY. Era uma falta básica frente ao MobaXterm. Serial não tem rede: fala com uma
porta COM (`/dev/tty*` no Linux) da própria máquina. Como o Telnet, a linha é texto puro, sem
criptografia nem identidade do equipamento.

## Decisão
1. **Biblioteca `serialport` (crate oficial do projeto `serialport-rs`)**, fixada em `=4.10.1`.
   Escolhida por ser a padrão, madura, multiplataforma (Windows/Linux/Mac) e **sem alerta RUSTSEC**.
   Ponto de atenção registrado: o projeto procura mantenedores (especialmente para Windows), mas a
   API de serial é estável (padrão antigo), então o risco de manutenção é baixo. Atualizar só após
   revisão (como as outras libs fixadas). A biblioteca **não aparece na API pública** do módulo.
2. **Transport próprio** `transport::serial`, atrás da trait `Transport` (ADR-0002). A `serialport`
   é bloqueante, então cada sessão usa **duas threads** (leitora e escritora), no mesmo molde do PTY
   local — não do Telnet (async). A leitora lê num laço com tempo de espera curto e consulta a flag
   de `close` a cada volta.
3. **Ajustes nos padrões da biblioteca:** 8 bits de dados, sem paridade, 1 stop, sem controle de
   fluxo. Serve para a quase totalidade dos equipamentos de rede. A UI escolhe **porta** e
   **velocidade** (padrão 9600; presets 9600/19200/38400/57600/115200). Paridade/fluxo e salvar
   perfil de porta ficam para depois, se houver pedido.
4. **`resize` é no-op:** serial não tem tamanho de janela. Documentado.
5. **Lista de portas:** comando `serial_list_ports` usa `serialport::available_ports()`. A UI mostra
   um menu com as portas (nome + descrição do USB, quando houver), sem precisar do Gerenciador de
   Dispositivos. Também dá para digitar o caminho à mão. Erro ao listar vira lista vazia.
6. **Sessão sem host:** não há login no app, detecção de nome, histórico ligado a host nem entrada
   na árvore de sessões (`session_sink` recebe `None`). O equipamento pede usuário/senha na própria
   linha. A aba mostra o aviso **texto puro**, como o Telnet. Nada do que passa pela sessão vai para
   log.
7. **Erros tipados** (`SerialConnectError`: não existe / em uso / ajustes inválidos / falha ao
   abrir), mapeados para as categorias da UI sem vazar texto interno.

## Consequências
- No **Linux**, a enumeração de portas usa `libudev`: a imagem de build do `.deb` ganha
  `libudev-dev`; em runtime o `.deb` passa a depender de `libudev1` (resolvido pelo `dpkg-shlibdeps`
  do Tauri). Em desktop Linux o `libudev` já existe.
- Serial não abre porta de rede nem expõe nada: é o transport de menor superfície de ataque.
- A sessão serial não participa de Recentes, histórico nem login salvo — por design, por não ter um
  host identificável.
