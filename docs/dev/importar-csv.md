# Importar e exportar sessões (Rumvex, CSV e MobaXterm)

## Exportar

Botão **Exportar** no topo da árvore: pede uma **senha do arquivo** (mínimo de 12 caracteres, digitada
duas vezes) e grava todas as sessões em `Downloads\rumvex-sessoes.npsess` (nunca sobrescreve: o
próximo vira `rumvex-sessoes (2).npsess`). Serve para levar a árvore a outro computador com
**Importar**, que pede a mesma senha. Passe a senha falando, nunca junto com o arquivo.

O arquivo é **criptografado** como o de credenciais (Argon2id + AES-256-GCM, ver
`crates/rumvex-store/src/transfer.rs`): sem a senha, não dá para ler nem alterar. Dentro dele vai o
CSV descrito abaixo. Um arquivo de sessões não abre como arquivo de credenciais, nem o contrário.
Não existe mais exportação em CSV aberto: o inventário da rede nunca sai em texto puro.

Vão pasta, nome, endereço, porta, protocolo e atalhos. **Não vão** usuário, senha, host keys, pastas vazias
nem a opção de algoritmos legados: quem importa faz o próprio login e confere a chave de cada
equipamento. `/` no nome de uma pasta vira `-`.

## Importar

Botão **Importar** no topo da árvore de sessões. Aceita o arquivo do Rumvex (`.npsess`, pede a
senha do arquivo), uma planilha CSV (formato abaixo) ou as sessões exportadas do MobaXterm
(`.mxtsessions`). O Rumvex mostra uma prévia (hosts novos, já cadastrados e linhas com erro) e só
grava depois da confirmação.

### Formato

Primeira linha = cabeçalho. Separador `;` ou `,`. UTF-8 ou o CSV padrão do Excel (Windows-1252).

| Coluna | Obrigatória | Valor |
|---|---|---|
| `endereco` (ou `ip`) | sim | IP ou nome do equipamento |
| `nome` | não | Nome mostrado na árvore. Conta como digitado: a detecção pelo prompt não troca |
| `pasta` | não | Caminho com `/`, até 10 níveis (`UF/CIDADE`). Vazio = fora de pasta |
| `protocolo` | não | `ssh` (padrão) ou `telnet`. Vazio com porta 23 = `telnet` |
| `porta` | não | Vazio = padrão do protocolo (22 ou 23) |
| `atalhos` | não | Outras pastas onde o host também aparece, separadas por `\|` (`TROUBLESHOOTING DESTINO \| AA/CIDADE DOIS`) |

Outras colunas são ignoradas.

```csv
pasta;nome;endereco;porta;protocolo
AA/CIDADE UM;RTR-LAB-11;192.0.2.1;22;ssh
AA/CIDADE UM;SW-LAB-11;192.0.2.2;23;telnet
```

### Regras

- Host já cadastrado (mesmo endereço, porta e protocolo) não muda: nome, pasta e login ficam como
  estão; só ganha os atalhos que faltam. Importar o mesmo arquivo de novo não duplica nada.
- Pasta com o mesmo nome no mesmo lugar é reaproveitada (maiúsculas não fazem diferença).
- Endereço repetido no arquivo: vale a primeira linha; as outras contam como erro.
- Linha com erro é pulada e aparece na prévia. Falha ao gravar = nada é gravado.
- Limites: 1 MB e 5000 linhas.
- **Sem senhas:** arquivo com coluna de senha é recusado (confere só os títulos das colunas). Cada pessoa faz o próprio login.
- Host Telnet conecta em texto puro; o login é digitado no terminal.

## Importar do MobaXterm

O mesmo botão **Importar** aceita o arquivo de sessões exportado pelo MobaXterm
(`.mxtsessions`). O Rumvex converte para o CSV acima e segue a mesma prévia e as mesmas regras.

- Entram só sessões **SSH** e **Telnet**: pasta (o `SubRep` do Moba), nome, endereço e porta.
- Serial, RDP, VNC, FTP, SFTP e outros tipos ficam de fora e aparecem contados na prévia.
- O mesmo equipamento em várias pastas vira **um host com atalhos**, sem duplicar. Se ele estava
  solto na raiz e também numa pasta, fica na pasta.
- **Usuário e senha não são lidos.** Do Moba só saem endereço e porta; cada pessoa faz o próprio login.
- Erros na prévia aparecem com o nome da sessão do Moba em vez do número da linha.
- O formato do `.mxtsessions` não é documentado pela Mobatek. O leitor foi conferido com um arquivo
  real exportado (versão recente do MobaXterm); se uma versão diferente gerar erro, a prévia mostra
  antes de gravar.

## Segurança

O arquivo é o inventário da rede (nomes, IPs e locais). Guarde em local restrito da empresa e
**nunca** no repositório: o `.gitignore` bloqueia `*.csv` e planilhas. Exemplos e testes usam só endereços de
documentação (`192.0.2.0/24`, RFC 5737).

## Atalhos e TROUBLESHOOTING DESTINO

- **Atalho** (ação na barra do host): o mesmo host aparece em outra pasta, sem duplicar. Remover o
  atalho ou apagar a pasta dele não apaga o host; mover o host para a pasta do atalho tira o atalho.
- **Roteadores públicos** (topo da árvore): cria a pasta `TROUBLESHOOTING DESTINO` com route
  servers públicos por Telnet (RouteViews, inclusive Rio e Fortaleza, e AT&T), conferidos em
  2026-12-17. Rodar de novo não duplica; host já salvo ganha atalho. Os logins `rviews` são os
  publicados pelos próprios servidores. Os roteadores da empresa entram na pasta por atalho.
- **Ordem:** clique, segure e arraste pastas, hosts e atalhos para mudar a ordem dentro da pasta
  (fica salva). Soltar um host no meio de outra pasta move o host para ela. F2 renomeia a pasta
  selecionada. A ordem fica só neste computador: não vai no CSV.
