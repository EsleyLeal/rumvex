# ADR-0005 — Chat do claude.ai numa janela isolada, ao lado do terminal

- **Status:** aceita
- **Data:** 2026-12-19

## Contexto
Os analistas tiram dúvidas em chats de IA durante o atendimento. Usar o chat no navegador obriga
a alternar janelas (Alt+Tab) no meio do troubleshooting. A regra "IA fora do MVP" proíbe
dependência e código de IA no app, e o terminal não pode ficar exposto a conteúdo remoto: uma
página da internet nunca pode chamar comandos do Rumvex (sessões, cofre, hosts).

## Decisão
Um botão **claude.ai** abre o site do Claude numa **janela própria, isolada**, encaixada à direita
da janela principal (dona dela: não some atrás do terminal). Cada pessoa entra com a própria
conta. Não é código de IA: o app não usa API, não lê, não injeta e não automatiza nada na página.

Regras de isolamento:
- Rótulo da janela fora de `main`/`win-*`: **nenhuma capability**, todo IPC é recusado.
- Navegação só em `https` para `claude.ai`, `*.claude.ai` e o login do Google
  (`accounts.google.com`, `accounts.google.com.br`), sem porta.
- Perfil do WebView2 separado do resto do app; preenchimento automático desligado.
- Permissões do site negadas (câmera, microfone, localização…), exceto ler a área de transferência.
- Downloads só na pasta Downloads, com aviso e "Mostrar na pasta"; nome do arquivo limpo.
- Pop-ups (login) viram janelas com as mesmas regras e fecham sozinhos depois do login.
- Arrastar arquivo para dentro só nesta janela (no terminal continua bloqueado).

Marca: o botão diz "claude.ai" (endereço do site), sem logo, com aviso de que o Rumvex não é
afiliado à Anthropic.

## Alternativas consideradas
- Chat dentro da janela principal (coluna fixa): exige recurso instável do Tauri (várias webviews
  numa janela) e diálogos ficariam atrás do chat.
- Abrir no navegador padrão: seguro, mas é o Alt+Tab que se queria evitar.
- IA integrada via API (explicar saída, traduzir comando): fica para depois do MVP; exige chave de
  API da empresa, custo por uso e mascaramento de dados.
- Grok/ChatGPT na lista: contas pessoais, sem contrato da empresa; ficam de fora por enquanto.

## Consequências
- (+) Chat ao lado do terminal, com a conta de cada um, sem dar acesso nenhum ao app.
- (−) O analista ainda pode colar dado sensível no chat. Mitigação: orientação de uso; conta
  corporativa.
- (−) **Uso do nome em produto comercial:** os termos de consumo da Anthropic (seção 12) e o guia
  de marca pedem permissão por escrito para usar o nome em produto de terceiro. Antes de vender o
  Rumvex com este recurso: pedir autorização à Anthropic e validar com advogado (nome no botão,
  aviso de não afiliação, termos de acesso). Sem autorização, a alternativa é abrir no navegador.
