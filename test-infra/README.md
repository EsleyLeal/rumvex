# test-infra

Servidores locais para os testes de integração do Rumvex. **Só para testes**: usuário e senha
são públicos e as portas só escutam em `127.0.0.1`.

## Uso (PowerShell, qualquer pasta)

```powershell
C:\www\rumvex\test-infra\up.ps1     # sobe (gera a chave de teste na primeira vez)
C:\www\rumvex\test-infra\down.ps1   # para e remove o container
```

Requer Docker Desktop rodando.

## SSH (`rumvex-test-ssh`)

| Item | Valor |
|---|---|
| Endereço | `127.0.0.1:2222` |
| Hostname | `LAB-SSH-01` (formato de nome de equipamento, para o detector de prompt) |
| Usuário / senha | `rumvex` / `rumvex-teste` |
| Só keyboard-interactive | `rumvex-kbd` / `rumvex-teste` (simula TACACS/RADIUS) |
| Chave | `test-infra/ssh/keys/id_ed25519` (gerada pelo `up.ps1`, fora do git) |
| Métodos aceitos | `publickey`, `password`, `keyboard-interactive` (via PAM) |
| Imagem | Alpine 3.25.1 + `openssh-server-pam` (OpenSSH 10.6p2) |

## SSH legado (`rumvex-test-ssh-legacy`)

Mesma imagem, config `ssh/sshd_config_legacy`: simula equipamento antigo.

| Item | Valor |
|---|---|
| Endereço | `127.0.0.1:2223` |
| Hostname | `LAB-SSH-02` |
| Usuário / senha | `rumvex` / `rumvex-teste` |
| Algoritmos | só `diffie-hellman-group14-sha1`, `aes128-cbc`, `hmac-sha1`, host key `ssh-rsa` |

O Rumvex só entra aqui com a opção "algoritmos legados" ligada.

## Telnet (`rumvex-test-telnet`)

| Item | Valor |
|---|---|
| Endereço | `127.0.0.1:2323` |
| Hostname | `SW-TESTE-LAB-001` |
| Usuário / senha | `rumvex` / `rumvex-teste` |
| Imagem | Alpine 3.25.1 + `busybox-extras` (telnetd) |

## Validação

Validado em 2026-12-16: os três métodos entram e senha errada é recusada
(`docker logs rumvex-test-ssh` mostra o método usado em cada login).

Os testes Rust que usam este servidor ficam desligados por padrão (`#[ignore]`), para
`cargo test --workspace` funcionar sem Docker.
