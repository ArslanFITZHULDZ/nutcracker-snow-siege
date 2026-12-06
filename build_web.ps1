# Build the web version into dist\web and print its exact size (Windows PowerShell 5+ / pwsh).
#   powershell -ExecutionPolicy Bypass -File build_web.ps1          build
#   powershell -ExecutionPolicy Bypass -File build_web.ps1 -Serve   build, then open http://localhost:8080
param([switch]$Serve, [int]$Port = 8080)
$ErrorActionPreference = "Stop"
Set-Location $PSScriptRoot

if (-not (Get-Command cargo -ErrorAction SilentlyContinue)) {
  Write-Host "Rust (cargo) not found. Install it from https://rustup.rs and reopen the terminal." -ForegroundColor Red
  exit 1
}
rustup target add wasm32-unknown-unknown | Out-Null
cargo build --release --target wasm32-unknown-unknown --bin game
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

$out = Join-Path $PSScriptRoot "dist\web"
if (Test-Path $out) { Remove-Item $out -Recurse -Force }
New-Item -ItemType Directory -Force -Path $out | Out-Null
Copy-Item "target\wasm32-unknown-unknown\release\game.wasm" (Join-Path $out "game.wasm")
if (Get-Command wasm-opt -ErrorAction SilentlyContinue) {
  wasm-opt -Os --enable-bulk-memory --enable-nontrapping-float-to-int --enable-sign-ext `
    (Join-Path $out "game.wasm") -o (Join-Path $out "game.opt.wasm")
  if ($LASTEXITCODE -eq 0) { Move-Item -Force (Join-Path $out "game.opt.wasm") (Join-Path $out "game.wasm") }
}
foreach ($f in "index.html", "snow_siege.js", "mq_js_bundle.js", "favicon.png", "icon-192.png") {
  Copy-Item (Join-Path "web" $f) $out
}
# runtime assets only (no editor metadata, source frames or previews)
$src = Join-Path $PSScriptRoot "assets"
Get-ChildItem $src -Recurse -File |
  Where-Object { $_.Name -ne "registry.json" -and $_.Name -ne "layers.json" -and $_.Name -notlike "*preview*" } |
  ForEach-Object {
    $rel = $_.FullName.Substring($src.Length + 1)
    $dst = Join-Path $out (Join-Path "assets" $rel)
    New-Item -ItemType Directory -Force -Path (Split-Path $dst) | Out-Null
    Copy-Item $_.FullName $dst
  }

$files = Get-ChildItem $out -Recurse -File
$bytes = ($files | Measure-Object -Property Length -Sum).Sum
Write-Host ("Web build: {0}" -f $out)
Write-Host ("Files: {0}" -f $files.Count)
Write-Host ("Size: {0} bytes ({1:N2} MiB / {2:N2} MB)" -f $bytes, ($bytes / 1MB), ($bytes / 1e6))
if ($bytes -gt 100000000) { Write-Host "ERROR: build exceeds 100 MB" -ForegroundColor Red; exit 1 }

if ($Serve) { & (Join-Path $PSScriptRoot "serve_web.ps1") -Port $Port }
