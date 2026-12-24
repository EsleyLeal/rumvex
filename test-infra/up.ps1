# Sobe os servidores de teste do Rumvex (PowerShell, rodar de qualquer pasta).
# Gera a chave de teste na primeira vez (fica em test-infra/ssh/keys/, fora do git).
# Sem "Stop": no PowerShell 5.1 o progresso do docker (stderr) viraria erro. Checa $LASTEXITCODE.
$infra = $PSScriptRoot
$keys = Join-Path $infra "ssh\keys"
$key = Join-Path $keys "id_ed25519"

if (-not (Test-Path $key)) {
    New-Item -ItemType Directory -Force $keys | Out-Null
    # Chave só de teste, sem passphrase. Nunca usar em equipamento real.
    ssh-keygen -q -t ed25519 -N '""' -C "rumvex-teste" -f $key
    if ($LASTEXITCODE -ne 0) { throw "ssh-keygen falhou" }
}

docker compose -f (Join-Path $infra "compose.yaml") up -d --build
if ($LASTEXITCODE -ne 0) { throw "docker compose falhou" }

# Espera os servidores aceitarem conexão (até 30 s).
$fim = (Get-Date).AddSeconds(30)
foreach ($porta in 2222, 2223, 2323) {
    while (-not (Test-NetConnection 127.0.0.1 -Port $porta -InformationLevel Quiet -WarningAction SilentlyContinue)) {
        if ((Get-Date) -ge $fim) { throw "Servidor de teste não respondeu na porta $porta" }
        Start-Sleep 1
    }
}
Write-Output "SSH de teste pronto: 127.0.0.1:2222 (moderno) e 127.0.0.1:2223 (legado)"
Write-Output "Telnet de teste pronto: 127.0.0.1:2323"
