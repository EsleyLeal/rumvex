<#
.SYNOPSIS
  Gera o instalador assinado do Windows e o .deb do Linux e publica a versão no GitHub.

.DESCRIPTION
  Rodar no PowerShell, na raiz do projeto, depois de subir a versão (tauri.conf.json,
  Cargo.toml e package.json) e escrever as novidades em docs/releases/<versão>.md.

  - A chave privada fica fora do projeto (padrão: %USERPROFILE%\.tauri\rumvex.key) e
    precisa ser a par da chave pública embutida no app (tauri.conf.json).
  - O build roda SEM a chave nem a senha no ambiente (nenhuma dependência as vê). A assinatura
    é um passo separado, depois do build.
  - A senha é pedida só na hora de assinar. A variável de ambiente e o buffer são apagados no
    fim; a cópia em string do .NET não dá para zerar (some quando o PowerShell fecha).
  - O .deb é gerado e testado no GitHub Actions (linux-deb.yml), a partir do mesmo commit.
    Se a build ou o teste de instalação falhar, nada é publicado.
  - Caminhos da sua máquina (usuário do Windows) são trocados no binário.
  - Nada é publicado sem você digitar "sim".

.EXAMPLE
  .\scripts\publicar-versao.ps1
#>
param(
  [string]$KeyPath = "$env:USERPROFILE\.tauri\rumvex.key",
  [string]$Repo = "EsleyLeal/rumvex"
)

$ErrorActionPreference = "Stop"

# Roda um programa só para ver se deu certo (código de saída), sem mostrar nada. No Windows
# PowerShell 5.1, a saída de erro redirecionada vira erro fatal com "Stop": aqui fica desligado.
function Test-Native([scriptblock]$Command) {
  $ErrorActionPreference = "Continue"
  & $Command *> $null
  return ($LASTEXITCODE -eq 0)
}
Set-Location (Split-Path $PSScriptRoot -Parent)

$conf = Get-Content src-tauri\tauri.conf.json -Raw | ConvertFrom-Json
$version = $conf.version
$tag = "v$version"
$notesFile = "docs\releases\$version.md"

if (-not (Test-Path $KeyPath)) { throw "Chave privada não encontrada em $KeyPath" }
if (-not (Test-Path "$KeyPath.pub")) { throw "Chave pública não encontrada em $KeyPath.pub" }
if ((Get-Content "$KeyPath.pub" -Raw).Trim() -ne $conf.plugins.updater.pubkey) {
  throw "A chave em $KeyPath não é a do app (tauri.conf.json): os PCs recusariam a versão"
}
if (-not (Test-Path $notesFile)) { throw "Escreva as novidades em $notesFile antes de publicar" }
$cargoVersion = (Select-String -Path Cargo.toml -Pattern '^version = "(.+)"').Matches[0].Groups[1].Value
$npmVersion = (Get-Content package.json -Raw | ConvertFrom-Json).version
if ($cargoVersion -ne $version -or $npmVersion -ne $version) {
  throw "Versões diferentes: tauri.conf.json $version, Cargo.toml $cargoVersion, package.json $npmVersion"
}
if ((git branch --show-current) -ne "main") { throw "Publique a partir do branch main" }
if (git status --porcelain) { throw "Há mudanças sem commit: faça o commit antes de publicar" }
if (-not (Test-Native { git fetch origin main --tags --quiet })) { throw "Não deu para falar com o GitHub (git fetch)" }
if ((git rev-parse HEAD) -ne (git rev-parse origin/main)) { throw "Envie (push) o commit antes de publicar" }
if (-not (Test-Native { gh auth status })) { throw "Entre no GitHub CLI antes (gh auth login)" }
if (Test-Native { gh release view $tag --repo $Repo --json tagName }) {
  Write-Host "A versão $version já está publicada: https://github.com/$Repo/releases/tag/$tag" -ForegroundColor Yellow
  $changed = @(git diff --name-only $tag HEAD -- src src-tauri crates public index.html Cargo.lock package-lock.json)
  if ($changed) {
    Write-Host "O app mudou desde então ($($changed.Count) arquivos). Para publicar, suba o número da versão e escreva as novidades em docs\releases."
  } else {
    Write-Host "O app não mudou desde então: não há nada para publicar."
  }
  exit 0
}

Write-Host "Versão: $version" -ForegroundColor Cyan

# 0) Linux: usa a execução que já passou neste commit ou dispara outra, que roda no GitHub
# enquanto o Windows compila aqui.
$head = git rev-parse HEAD
$runArgs = @("--repo", $Repo, "--workflow", "linux-deb.yml", "--commit", $head, "--limit", "1", "--json", "databaseId", "--jq", ".[].databaseId")
$debRun = gh run list @runArgs --status success
if ($LASTEXITCODE -ne 0) { throw "Não deu para consultar as builds do Linux" }
if (-not $debRun) {
  $before = gh run list @runArgs
  gh workflow run linux-deb.yml --repo $Repo --ref main
  if ($LASTEXITCODE -ne 0) { throw "Não deu para disparar a build do Linux" }
  for ($i = 0; $i -lt 20 -and (-not $debRun -or $debRun -eq $before); $i++) {
    Start-Sleep -Seconds 3
    $debRun = gh run list @runArgs
  }
  if (-not $debRun -or $debRun -eq $before) { throw "A build do Linux não apareceu no GitHub Actions" }
}
Write-Host "Linux: https://github.com/$Repo/actions/runs/$debRun"

# 1) Build, sem chave nem senha no ambiente. O usuário do Windows sai dos caminhos do binário.
Remove-Item Env:TAURI_SIGNING_PRIVATE_KEY, Env:TAURI_SIGNING_PRIVATE_KEY_PASSWORD -ErrorAction SilentlyContinue
npm ci
if ($LASTEXITCODE -ne 0) { throw "npm ci falhou" }
$env:RUSTFLAGS = "--remap-path-prefix=$env:USERPROFILE=~"
try {
  npm run tauri build
  if ($LASTEXITCODE -ne 0) { throw "O build falhou" }
} finally {
  Remove-Item Env:RUSTFLAGS -ErrorAction SilentlyContinue
}

$bundle = "target\release\bundle\nsis"
$setupName = "Rumvex_${version}_x64-setup.exe"
$setup = Join-Path $bundle $setupName
$sig = "$setup.sig"
if (-not (Test-Path $setup)) { throw "Instalador não encontrado em $bundle" }
foreach ($file in @("target\release\rumvex.exe", $setup)) {
  $text = [Text.Encoding]::ASCII.GetString([IO.File]::ReadAllBytes((Resolve-Path $file).Path))
  if ($text.Contains($env:USERNAME)) { throw "O nome do seu usuário do Windows aparece em $file" }
}
Remove-Item $sig -ErrorAction SilentlyContinue

# 2) Espera o Linux terminar e baixa o .deb.
Write-Host "Esperando a build do Linux..."
gh run watch $debRun --repo $Repo --interval 30 --exit-status | Out-Null
if ($LASTEXITCODE -ne 0) { throw "A build do Linux falhou: https://github.com/$Repo/actions/runs/$debRun" }
$debDir = "target\release\bundle\deb-actions"
Remove-Item $debDir -Recurse -Force -ErrorAction SilentlyContinue
Write-Host "Baixando o .deb (o servidor do GitHub às vezes é lento: pode levar alguns minutos)..."
gh run download $debRun --repo $Repo --name rumvex-deb --dir $debDir
if ($LASTEXITCODE -ne 0) { throw "Não deu para baixar o .deb" }
$debName = "Rumvex_${version}_amd64.deb"
$deb = Join-Path $debDir $debName
if (-not (Test-Path $deb)) { throw "O .deb da versão $version não veio na build do Linux" }
$debHash = (Get-FileHash $deb -Algorithm SHA256).Hash
if (-not (Select-String -Path "$debDir\SHA256SUMS.txt" -Pattern "$debHash  $debName" -SimpleMatch -Quiet)) {
  throw "O .deb baixado não bate com o SHA256SUMS.txt"
}

# 3) Assinatura, num passo separado (a versão vai dentro da assinatura).
$secure = Read-Host "Senha da chave de assinatura" -AsSecureString
$bstr = [Runtime.InteropServices.Marshal]::SecureStringToBSTR($secure)
try {
  $env:TAURI_SIGNING_PRIVATE_KEY_PASSWORD = [Runtime.InteropServices.Marshal]::PtrToStringBSTR($bstr)
  npx tauri signer sign -f $KeyPath --app-version $version $setup
  if ($LASTEXITCODE -ne 0) { throw "A assinatura falhou (senha errada?)" }
} finally {
  [Runtime.InteropServices.Marshal]::ZeroFreeBSTR($bstr)
  Remove-Item Env:TAURI_SIGNING_PRIVATE_KEY_PASSWORD -ErrorAction SilentlyContinue
}
if (-not (Test-Path $sig)) { throw "Assinatura não encontrada: $sig" }

# Arquivo que os apps instalados leem para saber da versão nova.
$latest = [ordered]@{
  version   = $version
  notes     = (Get-Content $notesFile -Raw -Encoding UTF8).Trim()
  pub_date  = (Get-Date).ToUniversalTime().ToString("yyyy-MM-ddTHH:mm:ssZ")
  platforms = [ordered]@{
    "windows-x86_64" = [ordered]@{
      signature = (Get-Content $sig -Raw).Trim()
      url       = "https://github.com/$Repo/releases/download/$tag/$setupName"
    }
  }
}
$latestPath = Join-Path $bundle "latest.json"
$json = $latest | ConvertTo-Json -Depth 5
[IO.File]::WriteAllText((Resolve-Path $bundle).Path + "\latest.json", $json, (New-Object Text.UTF8Encoding $false))

# O mesmo instalador com nome fixo, só para o botão do site: o GitHub conta os downloads de cada
# arquivo, então os do site ficam separados das atualizações automáticas.
$siteSetup = Join-Path $bundle "Rumvex-setup.exe"
Copy-Item $setup $siteSetup -Force

$hash = (Get-FileHash $setup -Algorithm SHA256).Hash
Write-Host ""
Write-Host "Pronto para publicar em $Repo :" -ForegroundColor Cyan
Write-Host "  $setupName ($([math]::Round((Get-Item $setup).Length / 1MB, 1)) MB)"
Write-Host "  SHA-256 $hash"
Write-Host "  Rumvex-setup.exe (igual, para o site)"
Write-Host "  $debName ($([math]::Round((Get-Item $deb).Length / 1MB, 1)) MB)"
Write-Host "  SHA-256 $debHash"
Write-Host "  latest.json"
$answer = Read-Host 'Publicar agora? Digite "sim"'
if ($answer -ne "sim") { Write-Host "Nada foi publicado."; exit 0 }

# Versão normal (não "pré-lançamento"): o link de "última versão" do GitHub ignora as
# pré-lançamento, e é por ele que os apps encontram a atualização.
gh release create $tag $setup $siteSetup $deb $latestPath --repo $Repo --title "Rumvex $version" --notes-file $notesFile
if ($LASTEXITCODE -ne 0) { throw "A publicação falhou" }
Write-Host "Publicado: https://github.com/$Repo/releases/tag/$tag" -ForegroundColor Green
