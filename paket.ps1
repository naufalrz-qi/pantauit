# Build rilis dan kumpulkan semua yang dibutuhkan server production jadi satu zip di target\paket\.
$ErrorActionPreference = 'Stop'
Set-Location $PSScriptRoot
cargo build --release --locked
if ($LASTEXITCODE) { throw 'Build gagal' }
$versi = ((Get-Content server\Cargo.toml) -match '^version')[0].Split('"')[1]
$paket = "target\paket\PantauIT-$versi"
if (Test-Path $paket) { Remove-Item $paket -Recurse -Force }
New-Item -ItemType Directory $paket | Out-Null
Copy-Item target\release\pantauit-server.exe, server\pasang.ps1, server\.env.example $paket
Copy-Item server\static $paket -Recurse
# agent ikut di static supaya bisa diunduh dari halaman cabang (pasang.ps1 menyalin static apa adanya)
Copy-Item target\release\pantauit-agent.exe "$paket\static"
Compress-Archive "$paket\*" "$paket.zip" -Force
Get-Item "$paket.zip" | Select-Object FullName, @{ n = 'MB'; e = { [math]::Round($_.Length / 1MB, 1) } }
(Get-FileHash "$paket.zip").Hash
