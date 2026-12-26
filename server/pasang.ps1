# Pasang atau update server Arunika Netra sebagai Windows service.
# PowerShell sebagai Administrator, di folder hasil ekstrak paket:
#   powershell -ExecutionPolicy Bypass -File .\pasang.ps1 -Url https://it.domainmu.com
# Update: perintah yang sama dari paket baru, -Url boleh dikosongkan. Data dan .env tidak disentuh.
# Folder lain: tambahkan -Folder D:\App\PantauIT. Jika sudah terpasang di tempat lain, server dan datanya dipindahkan ke situ.
param([string]$Url, [string]$Folder)
$ErrorActionPreference = 'Stop'
$nama = 'PantauIT'   # nama lama tetap dipakai untuk service dan folder, supaya server yang sudah terpasang bisa di-update
$akun = "NT SERVICE\$nama"   # akun khusus service ini, tanpa hak Administrator
$utf8 = New-Object Text.UTF8Encoding $false

function Jalan($program) {
    $hasil = & $program @args
    if ($LASTEXITCODE) { throw "$program $args gagal ($LASTEXITCODE): $hasil" }
}
function Setelan($kunci) { if ([IO.File]::ReadAllText("$Folder\.env") -match "(?m)^$kunci=(.*?)\s*$") { $Matches[1] } }

if (-not ([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)) {
    throw 'Buka PowerShell sebagai Administrator, lalu jalankan lagi perintah ini.'
}
$Url = $Url.TrimEnd('/')
if ($Url -and $Url -notmatch '^https://[A-Za-z0-9.-]+$') { throw "Alamat `"$Url`" tidak valid. Contoh: https://it.domainmu.com" }

$service = Get-CimInstance Win32_Service -Filter "Name='$nama'"
$lama = if ($service) { Split-Path ($service.PathName -replace '^"([^"]+)".*', '$1') }
if (-not $Url -and -not $lama) { throw 'Pemasangan pertama butuh alamat publik server. Contoh: -Url https://it.domainmu.com' }
if (-not $Folder) { $Folder = if ($lama) { $lama } else { "$env:ProgramFiles\PantauIT Server" } }
$Folder = [IO.Path]::GetFullPath($Folder).TrimEnd('\')
$pindah = $lama -and $lama -ne $Folder
# folder yang sudah ada tidak dipercaya: isinya bisa ditaruh orang lain, dan menguncinya bisa mengganggu program lain
if ($Folder -ne $lama -and (Test-Path $Folder)) { throw "Folder $Folder sudah ada. Pilih nama folder baru." }
$exe = "$Folder\pantauit-server.exe"

if ($service) {
    Stop-Service $nama
    Get-Process pantauit-server -ErrorAction SilentlyContinue | Where-Object Path -eq "$lama\pantauit-server.exe" | Wait-Process -Timeout 20
}

if ($Folder -ne $lama) {
    # pengguna biasa hanya boleh membaca, supaya tidak bisa mengganti exe atau menaruh DLL
    New-Item -ItemType Directory $Folder | Out-Null
    Jalan icacls.exe $Folder /inheritance:r /grant '*S-1-5-18:(OI)(CI)F' '*S-1-5-32-544:(OI)(CI)F' '*S-1-5-32-545:(OI)(CI)RX'
}
Copy-Item "$PSScriptRoot\pantauit-server.exe" $exe -Force
if (Test-Path "$Folder\static") { Remove-Item "$Folder\static" -Recurse -Force }
Copy-Item "$PSScriptRoot\static" $Folder -Recurse
if ($pindah) { Copy-Item "$lama\.env" $Folder }
if (-not (Test-Path "$Folder\.env")) { Copy-Item "$PSScriptRoot\.env.example" "$Folder\.env" }
if ($Url) {
    [IO.File]::WriteAllText("$Folder\.env", ([IO.File]::ReadAllText("$Folder\.env") -replace '(?m)^URL_PUBLIK=.*?(\r?)$', "URL_PUBLIK=$Url`$1"), $utf8)
}

if (-not $service) { New-Service $nama -BinaryPathName "`"$exe`" service" -StartupType Automatic | Out-Null }
if ($pindah) {
    $r = Invoke-CimMethod -InputObject $service -MethodName Change -Arguments @{ PathName = "`"$exe`" service" }
    if ($r.ReturnValue) { throw "Lokasi service tidak bisa diubah ($($r.ReturnValue)). Server lama masih utuh di $lama." }
}
Jalan sc.exe config $nama obj= $akun DisplayName= 'Arunika Netra Server'
Jalan sc.exe description $nama 'Server pemantauan aset dan PC Arunika Netra'
Jalan sc.exe failure $nama reset= 86400 actions= restart/5000/restart/5000/restart/60000
Jalan sc.exe failureflag $nama 1   # gagal start (bukan hanya crash) juga dicoba lagi

# Folder baru hanya untuk SYSTEM, Administrators, dan service. Folder yang sudah ada tidak diubah izin lamanya.
$backup = Setelan 'BACKUP_DIR'
if (-not $backup) { $backup = 'backup' }
if (-not [IO.Path]::IsPathRooted($backup)) { $backup = "$Folder\$backup" }
foreach ($d in "$Folder\data", $backup) {
    if (-not (Test-Path $d)) {
        New-Item -ItemType Directory $d | Out-Null
        Jalan icacls.exe $d /inheritance:r /grant '*S-1-5-18:(OI)(CI)F' '*S-1-5-32-544:(OI)(CI)F'
    }
    Jalan icacls.exe $d /grant "${akun}:(OI)(CI)M"
}
# isinya bisa berupa token Telegram, jadi pengguna biasa tidak boleh membacanya
Jalan icacls.exe "$Folder\.env" /inheritance:r /grant:r '*S-1-5-18:F' '*S-1-5-32-544:F' "${akun}:R"

if ($pindah) { Copy-Item "$lama\data\*" "$Folder\data" -Recurse -Force }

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
    Get-ChildItem "$Folder\data\logs\*.log" -ErrorAction SilentlyContinue | Sort-Object LastWriteTime | Select-Object -Last 1 | Get-Content -Tail 5
    throw "Service terpasang, tapi $alamat belum menjawab. Lihat log di $Folder\data\logs."
}
"Arunika Netra berjalan di $alamat, alamat publik $(Setelan 'URL_PUBLIK')."
if ($pindah) { "Data sudah disalin ke $Folder. Folder lama boleh dihapus setelah kamu cek: $lama" }
if (-not $service) { "Buat Superadmin pertama:`n  cd `"$Folder`"; .\pantauit-server.exe buat-superadmin --username admin" }
