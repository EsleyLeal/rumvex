# ADR-0003 — Sessões salvas, credenciais compartilhadas e host keys

- **Status:** aceita
- **Data:** 2026-12-16

## Contexto
Na Fase 2 o Rumvex passa a conectar por SSH sozinho (sem `ssh.exe`). O uso real é NOC de
provedor: muitos equipamentos, quase sempre com o mesmo usuário e senha (TACACS/RADIUS), e a
necessidade de saber em qual equipamento se está (ex.: `192.0.2.33 · RTR-LAB-01`).
Restrições: senha só no keyring do SO; host key SSH obrigatória; `rumvex-store` sem Tauri;
nada de senha em log ou de volta para a UI.

## Decisão
1. **Modelo de dados (SQLite, `rumvex-store`):**
   - `folders` (id, nome, pai) — árvore de pastas;
   - `hosts` (id, endereço, porta, protocolo, credencial, pasta, `description`,
     origem da description `manual`|`prompt`, último acesso) — um por equipamento;
     protocolo já aceita `telnet` (Fase 3);
   - `credentials` (id, nome, usuário, `secret_ref`) — **compartilhada** por vários hosts;
   - `known_hosts` (endereço, porta, tipo da chave, fingerprint SHA-256, primeira vez vista).
2. **Senha no keyring por credencial** (Windows Credential Manager, serviço `rumvex`,
   usuário `credential:<secret_ref>`; aparece como `credential:<secret_ref>.rumvex`).
   `secret_ref` é aleatório (128 bits) por credencial — nunca o id, que pode se repetir, e o
   cofre sobrevive ao banco (revisão de segurança da etapa 2). Nunca no SQLite, em log ou
   de volta para a UI; em memória como `SecretString` (zerado, `Debug` mostra `***`). Trocar a senha de uma credencial vale para todos os hosts que a usam.
3. **Fluxo de acesso:** primeiro acesso a um endereço → diálogo de login, pré-preenchido com a
   última credencial usada, com "salvar" → o host é criado e ligado à credencial. Do segundo
   acesso em diante, conecta direto. Falha de autenticação com senha salva → pede de novo.
4. **Description detectada pelo prompt** depois do login (`NOME#`, `<NOME>`, `usuario@NOME>`…):
   salva direto com origem `prompt`, editável depois. **Nunca sobrescreve** uma description
   `manual`. A aba mostra `endereço · description` (só o endereço enquanto não houver nome).
5. **Host key:** TOFU — na primeira vez, mostra o fingerprint e pede confirmação; chave
   diferente da salva **bloqueia** a conexão com aviso. Nunca existe "aceitar qualquer chave".
6. **Telnet:** salvar senha é permitido quando o usuário escolhe, sempre no keyring; a aba
   mantém o aviso de texto puro. Revoga a regra anterior (R4 do plano inicial) — Telnet só é
   usado via VPN corporativa, com time de segurança dedicado.

## Alternativas consideradas
- Usuário e senha por host: centenas de cópias da mesma senha; troca periódica vira trabalho manual.
- Senha cifrada no SQLite com senha-mestra: mais código de criptografia próprio; fica como
  pendência pós-MVP (portabilidade/backup).
- Perguntar antes de salvar o nome detectado: mais um clique em cada equipamento novo; o usuário
  prioriza velocidade e pode editar depois.
- Arquivo `known_hosts` do OpenSSH: formato de texto sem metadados; fica no SQLite (pode ser
  importado depois).

## Consequências
- (+) Segundo acesso a qualquer equipamento é imediato; troca de senha num lugar só.
- (+) Abas identificam o equipamento sem esforço; inventário se forma com o uso.
- (−) Detector de prompt é heurística: prompt fora do padrão fica sem nome (exige padrão
  completo e limita tamanho/caracteres para não salvar lixo).
- (−) Uma credencial comprometida dá acesso a todos os hosts ligados a ela — mitigado por ficar
  só no keyring do usuário do Windows e nunca sair do backend.
- (−) Senha de Telnet salva trafega em texto puro a cada login — aceito pelo uso só via VPN.
