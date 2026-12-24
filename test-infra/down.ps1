# Para e remove os servidores de teste do Rumvex (a chave de teste é mantida).
# Sem "Stop": no PowerShell 5.1 o progresso do docker (stderr) viraria erro. Checa $LASTEXITCODE.
docker compose -f (Join-Path $PSScriptRoot "compose.yaml") down
if ($LASTEXITCODE -ne 0) { throw "docker compose falhou" }
