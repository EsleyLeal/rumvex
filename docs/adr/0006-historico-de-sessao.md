# ADR-0006 — Histórico de sessão em texto, local e criptografado

- **Status:** aceita
- **Data:** 2026-12-22

## Contexto
Ao fechar a aba, a saída do terminal se perde, e retomar um chamado exige refazer o diagnóstico. A
saída pode conter configuração e senhas. O histórico não pode atrasar o terminal, abrir porta nem
sair do computador.

## Decisão
- **Só texto**, com o horário de cada linha: sem cores, sem `--More--`, sem o que foi apagado com
  backspace. Sem exportação.
- **Desligado por padrão**, ligado por equipamento. Um ponto na aba mostra que está guardando.
  Nenhum botão novo: item "Histórico…" no botão direito da aba e do equipamento.
- **Só a saída** é guardada, nunca o teclado. No Telnet, só depois do primeiro prompt reconhecido:
  uma senha digitada no campo de usuário aparece na tela durante o login.
- **Arquivos** em `%LOCALAPPDATA%\dev.rumvex.app\historico`; o SQLite tem só o índice.
- **Compactado (`flate2`) e depois criptografado**: AES-256-GCM em modo STREAM (`aead-stream`), em
  blocos de até 64 KB ou 5 s. Chave mestra no cofre do Windows; cada parte do arquivo tem uma chave
  aleatória, amarrada ao nome e ao número da parte. Sem cofre, não guarda.
- **Limites:** 30 dias, 500 MB no total, cerca de 5 MB por sessão (fica o começo e o mais recente).
- **O terminal vem primeiro:** o lote vai para a tela e só depois para uma fila de até 8 MB, lida
  por outra thread. Fila cheia descarta e deixa uma marca no texto.
- Versão de teste (outro identificador) usa outro serviço no cofre.

## Alternativas consideradas
- Saída bruta ou asciicast: reproduz cores, mas atrapalha ler, buscar e copiar.
- Texto aberto ou Markdown: quem copiasse o arquivo leria as senhas da saída.
- Texto dentro do SQLite: o banco cresceria e o conteúdo ficaria sem criptografia.
- Ordem e fim dos blocos escritos à mão, sem `aead-stream`: fácil de errar e difícil de notar.

## Consequências
- (+) Retomar chamado lendo o que foi feito. Medido com saída fictícia e repetitiva: 30 mil linhas
  (1,45 MB) ocuparam 189 KB. Saída real deve compactar menos.
- (+) Queda do app perde no máximo os últimos segundos.
- (−) Não protege contra quem usa o mesmo usuário do Windows. Se a chave do cofre se perder, o
  histórico não abre mais: uma nova é criada, e o antigo aparece como "cortado ou alterado".
- (−) O que é digitado num pedido de usuário (`Username:`, `login:`…) é escondido, mas só nos
  formatos conhecidos. Um comando que contenha senha aparece, porque o equipamento o repete.
- (−) No SSH a gravação começa logo. Um equipamento que aceite entrar sem autenticação e peça o login
  na tela conta só com o esconder acima.
- (−) No Telnet, equipamento cujo prompt seja sempre `User>` não é guardado: não dá para diferenciar
  do pedido de usuário.
- (−) A sessão é aberta inteira na memória: uma muito grande pode deixar a janela lenta.
- (−) Um segundo Rumvex aberto não mexe no que o primeiro está guardando (trava na pasta), mas os
  dois dividem o mesmo histórico. Com três ou mais, uma sessão viva pode ser marcada como interrompida.
- (−) Trocar o banco por uma cópia antiga apaga os históricos que ela não conhece.
- (−) O índice não é autenticado: quem já controla o usuário do Windows pode apagar partes sem aviso.
- (−) Comando mais longo que a largura da tela pode sair cortado no bash.
- (−) `aead-stream` está na primeira versão estável; não confirmamos auditoria independente.
  Mitigação: versão fixa, testes de corte, troca e alteração, `cargo audit`.
