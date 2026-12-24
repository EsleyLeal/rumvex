# ADR-0004 — Telnet: cliente próprio, negociação mínima e login no terminal

- **Status:** aceita
- **Data:** 2026-12-17

## Contexto
Switches e equipamentos de cliente são acessados por Telnet, dentro da VPN da empresa. O protocolo
não tem criptografia nem identidade do servidor: não existe host key para avisar que o IP passou
para outro equipamento.

## Decisão
1. **Implementação própria** sobre o TCP do tokio, atrás da trait `Transport` (ADR-0002). Nenhuma
   dependência nova.
2. **Negociação passiva e mínima:** só responde ao que o servidor pede. Aceita ECHO e
   SUPPRESS-GO-AHEAD do servidor; oferece SUPPRESS-GO-AHEAD, TERMINAL-TYPE (`xterm`) e NAWS. Recusa o
   resto, inclusive ENVIRON (que entregaria variáveis deste computador).
3. **Enter envia CR LF**, o padrão do Telnet (RFC 1123) e dos clientes mais usados.
4. **Login no terminal:** quem pede usuário e senha é o equipamento. O Rumvex não salva o
   que foi digitado; as últimas linhas ficam só em memória, até achar o nome do equipamento, para
   o eco delas nunca virar nome. Para não digitar sempre, há **logins com nome** (ex.: "Cliente
   Cisco", com senha do `enable` e comando de depois, como `show run`, opcionais). Igual ao SSH:
   na primeira vez que o equipamento pede login, abre uma janela para escolher ou cadastrar um; ele
   fica lembrado no host e, nas próximas conexões, o Rumvex **entra sozinho** (decisão do usuário
   em 2026-12-17: cada fabricante tem a sua senha, e clicar em todo acesso atrasava o NOC). Uma
   tentativa por conexão: usuário, senha só quando pedida (do cofre direto para a sessão), `enable`
   se o login tiver a senha dele, e o comando no prompt final. Recusado, para e abre a janela.
   Só entram logins liberados para o Telnet: os criados pela tela, ou um do SSH liberado com
   confirmação.
5. **Nunca escolhido sozinho no lugar do SSH:** falha no SSH não tenta Telnet. Endereço com
   SSH salvo só abre por Telnet com clique. IP novo usa o último protocolo que o usuário escolheu, e
   o botão dele fica destacado.
6. **Aviso permanente:** a aba mostra "texto puro" e a linha de conexão repete.

## Alternativas consideradas
- Crates de Telnet existentes: pouco mantidas, e o protocolo usado aqui é pequeno.
- Iniciar a negociação: alguns equipamentos antigos mostram lixo na tela, e quebraria porta de
  texto simples.
- Eco local quando o servidor não ecoa: poderia mostrar a senha na tela. Fica de fora até aparecer um
  equipamento que precise.

## Consequências
- (+) Nome automático, Recentes e faixa "Nome do cliente" funcionam igual ao SSH.
- (−) Sem keepalive: se a rede cair com a sessão parada, a queda só aparece na próxima tecla.
- (−) O host é salvo ao abrir o TCP: não dá para saber se o login deu certo.
- (−) Senha e saída legíveis para quem estiver no caminho. Aceito pelo uso só via VPN (ADR-0003).
- (−) O pedido de senha é reconhecido pelo texto da tela; um equipamento pode imitá-lo.
- (−) Login automático sem identidade do servidor: se o IP passar para outro cliente, a primeira
  conexão manda o login antigo para ele (texto puro). Aceito pela agilidade; mitigado por login
  lembrado só no host onde foi escolhido e uma tentativa por conexão.
