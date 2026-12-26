# Bangun APK Arunika Netra langsung dengan alat Android SDK, tanpa Gradle. Hasil: target\apk\PantauIT-<versi>.apk
# Dengan -Agent: agent pemantau dari folder android-agent\. Hasil: target\apk\PantauIT-Agent-<versi>.apk
# Alamat server tidak ada di dalam APK: diisi pengguna saat pertama dibuka. Jadi APK-nya aman dibagikan ke umum.
param([switch]$Agent)
$ErrorActionPreference = 'Stop'
Set-Location $PSScriptRoot
$env:JAVA_HOME = 'C:\Program Files\Android\Android Studio\jbr'
$env:PATH = "$env:JAVA_HOME\bin;$env:PATH"
$sdk = "$env:LOCALAPPDATA\Android\Sdk"
$alat = "$sdk\build-tools\36.0.0"
$jar = "$sdk\platforms\android-36\android.jar"
$sumber, $nama = if ($Agent) { '..\android-agent', 'PantauIT-Agent' } else { '.', 'PantauIT' }
$manifest = ([xml](Get-Content "$sumber\AndroidManifest.xml")).manifest
$versi = $manifest.versionName
$hasil = "..\target\apk"
$kerja = "$hasil\kerja-$nama"
if (Test-Path $kerja) { Remove-Item $kerja -Recurse -Force }
New-Item -ItemType Directory "$kerja\kelas" | Out-Null
function Assert-Ok($langkah) { if ($LASTEXITCODE) { throw "$langkah gagal" } }

& "$alat\aapt2.exe" compile --dir res -o "$kerja\res.zip"; Assert-Ok 'aapt2 compile'
& "$alat\aapt2.exe" link -I $jar --manifest "$sumber\AndroidManifest.xml" -o "$kerja\mentah.apk" "$kerja\res.zip"; Assert-Ok 'aapt2 link'
javac --release 17 -encoding UTF-8 -Xlint:-options -nowarn -classpath $jar -d "$kerja\kelas" (Get-ChildItem "$sumber\*.java" -Exclude Tes*).FullName; Assert-Ok 'javac'
java "-Dfile.encoding=UTF-8" -cp "$kerja\kelas;$jar" (Get-Item "$sumber\Tes*.java").FullName; Assert-Ok 'tes'
& "$alat\d8.bat" --release --lib $jar --min-api $manifest.'uses-sdk'.minSdkVersion --output $kerja (Get-ChildItem "$kerja\kelas" -Recurse -Filter *.class).FullName; Assert-Ok 'd8'
jar uf "$kerja\mentah.apk" -C $kerja classes.dex; Assert-Ok 'jar'
& "$alat\zipalign.exe" -f 4 "$kerja\mentah.apk" "$kerja\rata.apk"; Assert-Ok 'zipalign'
# ponytail: ditandatangani dengan debug.keystore milik PC ini. Kalau file itu hilang, APK baru tidak bisa
# menimpa yang lama (hapus dulu, pasang lagi, login lagi). Buat keystore sendiri jika aplikasinya didaftarkan ke Google.
& "$alat\apksigner.bat" sign --ks "$env:USERPROFILE\.android\debug.keystore" --ks-pass pass:android --out "$hasil\$nama-$versi.apk" "$kerja\rata.apk"; Assert-Ok 'apksigner'
Get-Item "$hasil\$nama-$versi.apk" | Select-Object FullName, @{ n = 'KB'; e = { [math]::Round($_.Length / 1KB) } }
