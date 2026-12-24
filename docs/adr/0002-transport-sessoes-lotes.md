# ADR-0002 — Trait `Transport`, sessões e lotes de saída

- **Status:** aceita
- **Data:** 2026-12-15

## Contexto
A Fase 1 (shell local) cria o caminho PTY → IPC → tela que SSH, Telnet e Serial vão reutilizar.
Restrições: `rumvex-core` não importa `tauri`; a UI não conhece protocolo; saída intensa
(ex.: `type` de 50 MB) não pode travar a interface (risco R1); conteúdo digitado nunca vai para log.

## Decisão
1. **Trait `Transport` como "handle" síncrono e não bloqueante** (`Send + Sync`, guardado como
   `Box<dyn Transport>`):
   - `write(&self, data: &[u8])`, `resize(&self, cols: u16, rows: u16)`, `close(&self)` → `Result<(), TransportError>`.
   - Os métodos só enfileiram um comando; o I/O real roda em task/thread interna do transport.
   - `close` é idempotente (chamar duas vezes não é erro).
2. **`connect` fica fora da trait**: cada protocolo tem um construtor próprio com sua config
   (ex.: `LocalPtyTransport::spawn(LocalShell::PowerShell, cols, rows)`), que devolve o handle
   e um `mpsc::Receiver<TransportEvent>` (tokio) com `Output(Vec<u8>)` e `Exited(Option<u32>)` (código nativo do Windows/portable-pty; ex.: `0xC000013A` não cabe em `i32`).
3. **`SessionManager` no core**: mapa `SessionId → Box<dyn Transport>`, encaminha write/resize/close
   e agrupa a saída em **lotes**: envia quando passarem ~12 ms desde o primeiro byte pendente
   **ou** quando juntar 64 KB, o que vier antes. O destino é um callback/trait genérico do core,
   sem tipo do Tauri.
4. **IPC**: a casca Tauri adapta esse destino para `tauri::ipc::Channel<InvokeResponseBody>` com
   `InvokeResponseBody::Raw(bytes)`, que chega no JS como `ArrayBuffer` (conferido na fonte do Tauri 2.13.1).
   A entrada vai por `invoke`. O fim do processo vai em mensagem separada (evento ou JSON pequeno).
5. **Shell local**: o front envia só um valor de lista fechada (`powershell` | `cmd`). O executável é
   resolvido no Rust. Padrão: **PowerShell 5.1** (`pwsh` 7 fica para depois).

## Alternativas consideradas
- `async fn` na trait + crate `async-trait`: funciona com `dyn`, mas aloca a cada chamada e acrescenta
  uma dependência. O handle síncrono resolve o mesmo problema sem isso.
- `connect` dentro da trait: forçaria uma config genérica (enum gigante ou `Any`) e misturaria protocolos.
- Enviar cada bloco de saída assim que chega: saída grande gera milhares de mensagens IPC por segundo e trava a UI (R1).
- `Vec<u8>` serializado em JSON: vira array de números, fica ~3–4× maior e mais lento.
- Eventos globais do Tauri (`emit`) para a saída: não têm ordem garantida por sessão e são mais lentos que `Channel`.

## Consequências
- (+) Core testável sem Tauri. Lotes testáveis com o tempo simulado do tokio.
- (+) SSH, Telnet e Serial só implementam a trait e o construtor. A UI e o `SessionManager` não mudam.
- (−) Erro de I/O em `write` aparece de forma assíncrona (via `Exited`/evento), não no retorno da chamada.
  Mitigação: o retorno indica só se a fila aceitou, e falha real encerra a sessão com mensagem na tela.
- (−) Até 12 ms de latência na saída. Mitigação: valor ajustável, medido no benchmark da etapa 6.
- (−) Entrada limitada: no máximo 64 KB por `write` (`TooLarge`) e 64 comandos na fila (`Busy`).
  Colagens grandes são fatiadas por quem chama; o IPC valida o tamanho de novo (etapa 4).
- (+) `close` mata o processo fora da fila, então uma escrita travada não impede o encerramento
  (teste com fila cheia). Processos ligados ao mesmo console (ex.: `ping -t`) morrem junto (testado).
- (−) Limitação conhecida: processos abertos em **outra janela/console** (`start`) sobrevivem ao
  fechamento. Correção futura: Job Object com `KILL_ON_JOB_CLOSE` (exige `windows-sys` ou ConPTY direto).
- (−) Risco R3 (portable-pty sem release desde fev/2025): o handle isola a troca por ConPTY direto, se precisar.
