# Pasang atau update server PantauIT sebagai Windows service.
# PowerShell sebagai Administrator, di folder hasil ekstrak paket:
#   powershell -ExecutionPolicy Bypass -File .\pasang.ps1 -Url https://it.domainmu.com
# Update: perintah yang sama dari paket baru, -Url boleh dikosongkan. Data dan .env tidak disentuh.
param([string]$Url)
$ErrorActionPreference = 'Stop'
$nama = 'PantauIT'
$akun = "NT SERVICE\$nama"   # akun khusus service ini, tanpa hak Administrator
# Program Files: pengguna biasa tidak bisa mengganti exe atau menaruh DLL di sini
$folder = "$env:ProgramFiles\PantauIT Server"
$exe = "$folder\pantauit-server.exe"
$utf8 = New-Object Text.UTF8Encoding $false

function Jalan($program) {
    $hasil = & $program @args
    if ($LASTEXITCODE) { throw "$program $args gagal ($LASTEXITCODE): $hasil" }
}
function Setelan($kunci) { if ([IO.File]::ReadAllText("$folder\.env") -match "(?m)^$kunci=(.*?)\s*$") { $Matches[1] } }

if (-not ([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)) {
    throw 'Buka PowerShell sebagai Administrator, lalu jalankan lagi perintah ini.'
}
$Url = $Url.TrimEnd('/')
if ($Url -and $Url -notmatch '^https://[A-Za-z0-9.-]+$') { throw "Alamat `"$Url`" tidak valid. Contoh: https://it.domainmu.com" }
if (-not $Url -and -not (Test-Path "$folder\.env")) { throw 'Pemasangan pertama butuh alamat publik server. Contoh: -Url https://it.domainmu.com' }

$service = Get-Service $nama -ErrorAction SilentlyContinue
if ($service) {
    Stop-Service $nama
    Get-Process pantauit-server -ErrorAction SilentlyContinue | Where-Object Path -eq $exe | Wait-Process -Timeout 20
}

New-Item -ItemType Directory -Force $folder | Out-Null
Copy-Item "$PSScriptRoot\pantauit-server.exe" $exe -Force
if (Test-Path "$folder\static") { Remove-Item "$folder\static" -Recurse -Force }
Copy-Item "$PSScriptRoot\static" $folder -Recurse
if (-not (Test-Path "$folder\.env")) { Copy-Item "$PSScriptRoot\.env.example" "$folder\.env" }
if ($Url) {
    [IO.File]::WriteAllText("$folder\.env", ([IO.File]::ReadAllText("$folder\.env") -replace '(?m)^URL_PUBLIK=.*?(\r?)$', "URL_PUBLIK=$Url`$1"), $utf8)
}

if (-not $service) { New-Service $nama -BinaryPathName "`"$exe`" service" -DisplayName 'PantauIT Server' -StartupType Automatic | Out-Null }
Jalan sc.exe config $nama obj= $akun
Jalan sc.exe description $nama 'Server pemantauan aset dan PC PantauIT'
Jalan sc.exe failure $nama reset= 86400 actions= restart/5000/restart/5000/restart/60000
Jalan sc.exe failureflag $nama 1   # gagal start (bukan hanya crash) juga dicoba lagi

# Folder baru hanya untuk SYSTEM, Administrators, dan service. Folder yang sudah ada tidak diubah izin lamanya.
$backup = Setelan 'BACKUP_DIR'
if (-not $backup) { $backup = 'backup' }
if (-not [IO.Path]::IsPathRooted($backup)) { $backup = "$folder\$backup" }
foreach ($d in "$folder\data", $backup) {
    if (-not (Test-Path $d)) {
        New-Item -ItemType Directory $d | Out-Null
        Jalan icacls.exe $d /inheritance:r /grant '*S-1-5-18:(OI)(CI)F' '*S-1-5-32-544:(OI)(CI)F'
    }
    Jalan icacls.exe $d /grant "${akun}:(OI)(CI)M"
}

Start-Service $nama
$alamat = "http://$(Setelan 'BIND_ADDR')/login"
foreach ($i in 1..30) {
    # port yang sama bisa dijawab program lain, jadi pastikan yang mendengarkan memang service ini
    $id = (Get-CimInstance Win32_Service -Filter "Name='$nama'").ProcessId
    $ok = $id -and (Get-NetTCPConnection -State Listen -OwningProcess $id -ErrorAction SilentlyContinue)
    if ($ok) { try { $ok = (Invoke-WebRequest $alamat -UseBasicParsing -TimeoutSec 5).StatusCode -eq 200 } catch { $ok = $false } }
    if ($ok) { break }
    Start-Sleep 1
}
if (-not $ok) {
    Get-ChildItem "$folder\data\logs\*.log" -ErrorAction SilentlyContinue | Sort-Object LastWriteTime | Select-Object -Last 1 | Get-Content -Tail 5
    throw "Service terpasang, tapi $alamat belum menjawab. Lihat log di $folder\data\logs."
}
"PantauIT berjalan di $alamat, alamat publik $(Setelan 'URL_PUBLIK')."
if (-not $service) { "Buat Superadmin pertama:`n  cd `"$folder`"; .\pantauit-server.exe buat-superadmin --username admin" }
