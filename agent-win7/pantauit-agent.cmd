@if (@X)==(@Y) @end /* Baris ini dan baris cmd di bawahnya dilewati JScript.
@"%SystemRoot%\System32\cscript.exe" //Nologo //E:JScript "%~f0" %* & exit /b
*/

// Agent Arunika Netra untuk Windows 7, 8, dan Windows 32-bit (FR-17), yang tidak bisa menjalankan pantauit-agent.exe.
// Hanya memakai bawaan Windows: cmd, JScript, WMI, WinHTTP, dan Task Scheduler. Isi laporannya sama dengan
// agent/src/kondisi.rs; yang tidak terbaca dikirim kosong. JScript ini ES3: tanpa JSON, trim, dan indexOf di array.
// File ini harus ASCII dengan akhiran baris CRLF.

var VERSI = '1.1.0';
var TUGAS = 'PantauIT Agent';
var CARA_PAKAI = 'Pakai (di Command Prompt sebagai Administrator):\r\n' +
    '  pantauit-agent.cmd install --server https://it.domainmu.com --kode KODECABANG\r\n' +
    '  pantauit-agent.cmd uninstall\r\n' +
    'Untuk memeriksa masalah:\r\n' +
    '  pantauit-agent.cmd cek     tampilkan data PC ini tanpa mengirimnya\r\n' +
    '  pantauit-agent.cmd lapor   kirim satu laporan sekarang';

var sh = new ActiveXObject('WScript.Shell');
var fso = new ActiveXObject('Scripting.FileSystemObject');
function env(n) { return sh.ExpandEnvironmentStrings('%' + n + '%'); }

// Tugasnya berjalan sebagai SYSTEM, jadi filenya di folder yang tidak bisa ditimpa pengguna biasa.
var FOLDER = env('ProgramFiles') + '\\PantauIT';
var PROGRAM = FOLDER + '\\pantauit-agent.cmd';
var DATA = FOLDER + '\\data'; // hanya bisa dibuka Administrators dan SYSTEM, karena berisi token
var CONFIG = DATA + '\\agent.txt';
var LOG = DATA + '\\agent.log';
var INGATAN = DATA + '\\ingatan.txt';
var SYSTEM32 = env('SystemRoot') + '\\System32\\';

function gagal(pesan) {
    WScript.StdErr.WriteLine(pesan);
    WScript.Quit(1);
}

// ---------- File ----------

function baca(f) {
    try {
        var t = fso.OpenTextFile(f, 1), s = t.AtEndOfStream ? '' : t.ReadAll();
        t.Close();
        return s;
    } catch (e) {
        return '';
    }
}

function tulis(f, s) {
    var t = fso.CreateTextFile(f, true);
    t.Write(s);
    t.Close();
}

function hapus(f) { if (fso.FileExists(f)) fso.DeleteFile(f, true); }

// ---------- JSON ----------

// Teks dirapikan, maksimal `maks` karakter. Kosong = null.
function rapi(s, maks) {
    if (s === null || s === undefined) return null;
    s = String(s).replace(/[\s\u0000]+/g, ' ').replace(/^ | $/g, '').substr(0, maks || 100).replace(/ $|[\ud800-\udbff]$/, '');
    return s || null;
}

// Isian bawaan PC rakitan dianggap kosong, sama dengan `teks` di agent/src/kondisi.rs.
function teks(s) {
    s = rapi(s);
    return s && !/^(TO BE FILLED BY O\.E\.M\.|DEFAULT STRING|SYSTEM MANUFACTURER|SYSTEM PRODUCT NAME|SYSTEM VERSION|NOT APPLICABLE|NOT SPECIFIED|NONE|O\.E\.M\.)$/i.test(s) ? s : null;
}

// Di luar ASCII jadi \uXXXX, supaya tidak bergantung codepage Windows.
function js(s) {
    if (s === null) return 'null';
    return '"' + s.replace(/[^ !#-\[\]-~]/g, function (c) { return '\\u' + ('000' + c.charCodeAt(0).toString(16)).slice(-4); }) + '"';
}

function angka(n, min, maks) {
    n = n === null || n === undefined || n === '' ? NaN : Math.floor(Number(n));
    return n >= min && n <= maks ? String(n) : 'null';
}

function gabung(isi, pemisah) { // yang kosong dilewati
    var h = [];
    for (var i = 0; i < isi.length; i++) if (isi[i]) h.push(isi[i]);
    return h.join(pemisah);
}

// ---------- WMI ----------

// Kelas yang tidak ada atau gagal dibaca = kosong; sisa laporannya tetap terkirim.
function wmi(ruang, kueri) {
    var h = [];
    try {
        var e = new Enumerator(GetObject('winmgmts:{impersonationLevel=impersonate}!\\\\.\\root\\' + ruang).ExecQuery(kueri));
        for (; !e.atEnd(); e.moveNext()) h.push(e.item());
    } catch (x) {}
    return h;
}

function isi(o, nama) { // properti yang belum ada di Windows lama = null
    try {
        var v = o[nama];
        return v === undefined ? null : v;
    } catch (e) {
        return null;
    }
}

function larik(v) { return typeof v == 'unknown' ? new VBArray(v).toArray() : v || []; }

function waktu_wmi(s) { // "20261224083000.123456+420"
    return new Date(+s.substr(0, 4), s.substr(4, 2) - 1, +s.substr(6, 2), +s.substr(8, 2), +s.substr(10, 2), +s.substr(12, 2)).getTime();
}

// ---------- Isi laporan ----------

function registri(nama) {
    try {
        return sh.RegRead('HKLM\\SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion\\' + nama);
    } catch (e) {
        return null;
    }
}

function identitas(os) {
    var pc = wmi('cimv2', 'SELECT * FROM Win32_ComputerSystem')[0], bios = wmi('cimv2', 'SELECT * FROM Win32_BIOS')[0];
    var nama = String(isi(os, 'Caption') || 'Windows').replace(/[\u00ae\u2122]/g, '').replace(/^Microsoft /, '');
    var paket = String(isi(os, 'CSDVersion') || '').replace('Service Pack ', 'SP');
    return '"hostname":' + js(rapi(isi(pc, 'DNSHostName') || isi(pc, 'Name') || env('COMPUTERNAME'), 63)) +
        ',"nomor_seri":' + js(rapi(isi(bios, 'SerialNumber'))) +
        ',"os":' + js(rapi(gabung([nama, paket, registri('DisplayVersion')], ' '))) +
        ',"versi_agent":"' + VERSI + '"';
}

function ip_lokal() {
    var h = [], ada = {}, kartu = wmi('cimv2', 'SELECT * FROM Win32_NetworkAdapterConfiguration WHERE IPEnabled = TRUE');
    for (var i = 0; i < kartu.length; i++) {
        var ip = larik(isi(kartu[i], 'IPAddress'));
        for (var j = 0; j < ip.length; j++) {
            if (/^\d+\.\d+\.\d+\.\d+$/.test(ip[j]) && !/^(127\.|169\.254\.|0\.)/.test(ip[j]) && !ada[ip[j]] && h.length < 16) h.push('"' + ip[j] + '"');
            ada[ip[j]] = 1;
        }
    }
    return '[' + h.join(',') + ']';
}

// [jam, waktu menganggur], keduanya dalam 100 nanodetik
function cpu_mentah() {
    var p = wmi('cimv2', "SELECT * FROM Win32_PerfRawData_PerfOS_Processor WHERE Name = '_Total'")[0];
    return [Number(isi(p, 'Timestamp_Sys100NS')), Number(isi(p, 'PercentProcessorTime'))];
}

// Rata-rata sejak laporan sebelumnya. null = bacaan lamanya tidak bisa dipakai (PC baru menyala atau terlalu lama).
function cpu_persen(lama, baru) {
    var t = baru[0] - lama[0], d = baru[1] - lama[1];
    if (!(t > 0 && t < 36e9 && d >= 0)) return null;
    return Math.max(0, Math.min(100, Math.round(100 * (1 - d / t))));
}

// Huruf drive di hardisk USB atau FireWire; Windows menyebutnya drive tetap juga (EC-25).
function eksternal() {
    var h = {}, d = wmi('cimv2', "SELECT * FROM Win32_DiskDrive WHERE InterfaceType = 'USB' OR InterfaceType = '1394'");
    for (var i = 0; i < d.length; i++) {
        var p = wmi('cimv2', "ASSOCIATORS OF {Win32_DiskDrive.DeviceID='" + isi(d[i], 'DeviceID').replace(/\\/g, '\\\\') + "'} WHERE AssocClass = Win32_DiskDriveToDiskPartition");
        for (var j = 0; j < p.length; j++) {
            var l = wmi('cimv2', "ASSOCIATORS OF {Win32_DiskPartition.DeviceID='" + isi(p[j], 'DeviceID') + "'} WHERE AssocClass = Win32_LogicalDiskToPartition");
            for (var k = 0; k < l.length; k++) h[isi(l[k], 'DeviceID')] = 1;
        }
    }
    return h;
}

function drive() {
    var h = [], luar = eksternal(), d = wmi('cimv2', 'SELECT * FROM Win32_LogicalDisk WHERE DriveType = 3');
    for (var i = 0; i < d.length && h.length < 26; i++) {
        var id = isi(d[i], 'DeviceID'), total = Number(isi(d[i], 'Size'));
        if (!(total > 0) || luar[id]) continue;
        h.push('{"huruf":"' + id.charAt(0) + '","total_gb":' + Math.floor(total / 1073741824) + ',"sisa_persen":' + angka(isi(d[i], 'FreeSpace') * 100 / total, 0, 100) + '}');
    }
    return '[' + h.join(',') + ']';
}

// Suhu dari data SMART mentah: 2 byte versi, lalu 30 isian @ 12 byte (nomor, 2 flag, nilai, terburuk, 6 data, 1 cadangan).
function suhu(b) {
    var h = null;
    for (var i = 2; i + 12 <= b.length && i < 362; i += 12) {
        if (b[i] == 194) return b[i + 5];
        if (b[i] == 190) h = b[i + 5];
    }
    return h;
}

// Hanya disk di dalam PC (FR-21). Windows 7 kadang memberi hurufnya sebagai kode hex dengan tiap pasangan huruf tertukar:
// "2020...57202d44..." = "WD-...".
function seri_disk(d, f, pnp) {
    if (/^(USBSTOR|SBP2|SD)\\/.test(pnp) || /^(4|7|12)$/.test(isi(f, 'BusType'))) return null;
    var s = teks(isi(d, 'SerialNumber'));
    if (/^([2-7][0-9A-F]){20}$/i.test(s))
        s = teks(s.replace(/(..)(..)/g, function (x, a, b) { return String.fromCharCode(parseInt(b, 16), parseInt(a, 16)); }));
    return teks(String(isi(f, 'AdapterSerialNumber') || '').replace(/_\d{4}$/, '')) || s; // NVMe: yang tercetak di labelnya
}

// Pabrikan yang tidak dikenal BIOS ("Unknown", atau kode seperti "04CD") tidak ditulis.
function nama_ram(r) {
    var p = teks(isi(r, 'Manufacturer')), b = teks(isi(r, 'PartNumber'));
    if (/^unknown$/i.test(p) || /\d/.test(p) && /^[\dA-Fx]+$/i.test(p)) p = null;
    return rapi(gabung([p, /^unknown$/i.test(b) ? null : b], ' '));
}

function disk() {
    var h = [], i, lulus = {}, data = {}, fisik = {};
    function kunci(o) { return String(isi(o, 'InstanceName')).toUpperCase().replace(/_\d+$/, ''); } // = PNPDeviceID
    var s = wmi('wmi', 'SELECT * FROM MSStorageDriver_FailurePredictStatus');
    for (i = 0; i < s.length; i++) lulus[kunci(s[i])] = isi(s[i], 'PredictFailure') ? 'peringatan' : 'sehat';
    s = wmi('wmi', 'SELECT * FROM MSStorageDriver_ATAPISmartData');
    for (i = 0; i < s.length; i++) data[kunci(s[i])] = larik(isi(s[i], 'VendorSpecific'));
    s = wmi('Microsoft\\Windows\\Storage', 'SELECT * FROM MSFT_PhysicalDisk'); // baru ada sejak Windows 8
    for (i = 0; i < s.length; i++) fisik[isi(s[i], 'DeviceId')] = s[i];
    var d = wmi('cimv2', 'SELECT * FROM Win32_DiskDrive');
    for (i = 0; i < d.length && h.length < 16; i++) {
        var byte_ = Number(isi(d[i], 'Size'));
        if (!(byte_ > 0)) continue; // pembaca kartu tanpa kartu
        var model = rapi(String(isi(d[i], 'Model') || '').replace(/ (ATA|SCSI Disk|SCSI|USB) Device\s*$/i, '')) || 'Tanpa nama';
        var pnp = String(isi(d[i], 'PNPDeviceID')).toUpperCase(), f = fisik[isi(d[i], 'Index')];
        // ponytail: Windows 7 tidak tahu SSD atau HDD, jadi ditebak dari nama modelnya
        var jenis = { 3: 'hdd', 4: 'ssd' }[isi(f, 'MediaType')] || (/SSD|NVME/i.test(model) ? 'ssd' : 'lain');
        var sehat = { 1: 'peringatan', 2: 'rusak' }[isi(f, 'HealthStatus')] || lulus[pnp] || 'tidak_diketahui';
        h.push('{"model":' + js(model) + ',"jenis":"' + jenis + '","kesehatan":"' + sehat + '","suhu_c":' + angka(suhu(data[pnp] || []), 1, 200) +
            ',"aus_persen":null,"total_gb":' + Math.floor(byte_ / 1e9) + ',"nomor_seri":' + js(seri_disk(d[i], f, pnp)) + '}');
    }
    return '[' + h.join(',') + ']';
}

// FR-18
function rustdesk() {
    var exe = env('ProgramFiles') + '\\RustDesk\\rustdesk.exe';
    if (!fso.FileExists(exe)) return null;
    try {
        var p = sh.Exec('"' + exe + '" --get-id');
        for (var i = 0; p.Status == 0 && i < 150; i++) WScript.Sleep(100);
        if (p.Status == 0) {
            p.Terminate();
            return null;
        }
        var id = /([A-Za-z0-9_-]{6,32})\s*$/.exec(p.StdOut.ReadAll());
        return id && id[1];
    } catch (e) {
        return null;
    }
}

function spek(os) {
    var i, v, produk = wmi('cimv2', 'SELECT * FROM Win32_ComputerSystemProduct')[0], papan = wmi('cimv2', 'SELECT * FROM Win32_BaseBoard')[0];
    var bios = wmi('cimv2', 'SELECT * FROM Win32_BIOS')[0], cpu = wmi('cimv2', 'SELECT * FROM Win32_Processor');
    var pabrikan = teks(isi(produk, 'Vendor')), versi = teks(isi(produk, 'Version'));
    // Lenovo menaruh nama jual di Version. PC rakitan: pabrikan kosong dan Name berisi nama motherboard.
    var model = !pabrikan ? null : /^LENOVO/i.test(pabrikan) && versi ? versi : teks(isi(produk, 'Name'));
    var tgl = /^(\d{4})(\d\d)(\d\d)/.exec(isi(bios, 'ReleaseDate') || '');
    var core = 0, thread = 0, ram = [], gpu = [], nic = [], ada = {};
    for (i = 0; i < cpu.length; i++) {
        core += isi(cpu[i], 'NumberOfCores') || 0;
        thread += isi(cpu[i], 'NumberOfLogicalProcessors') || 0;
    }
    v = wmi('cimv2', 'SELECT * FROM Win32_PhysicalMemory');
    for (i = 0; i < v.length && ram.length < 16; i++) {
        var mb = angka(isi(v[i], 'Capacity') / 1048576, 1, 4194304);
        if (mb != 'null') ram.push('{"kapasitas_mb":' + mb + ',"kecepatan_mhz":' + angka(isi(v[i], 'ConfiguredClockSpeed') || isi(v[i], 'Speed'), 1, 100000) +
            ',"nama":' + js(nama_ram(v[i])) + ',"nomor_seri":' + js(teks(isi(v[i], 'SerialNumber'))) + '}');
    }
    v = wmi('cimv2', 'SELECT * FROM Win32_VideoController');
    for (i = 0; i < v.length && gpu.length < 4; i++) {
        var g = teks(isi(v[i], 'Name'));
        if (g && !/Remote Display/.test(g) && !ada[g]) gpu.push(js(g));
        ada[g] = 1;
    }
    v = wmi('cimv2', 'SELECT * FROM Win32_NetworkAdapter WHERE MACAddress IS NOT NULL');
    for (i = 0; i < v.length && nic.length < 8; i++) {
        var n = teks(isi(v[i], 'Name'));
        if (n && /^(PCI|USB)\\/i.test(isi(v[i], 'PNPDeviceID'))) nic.push('{"nama":' + js(n) + ',"mac":"' + isi(v[i], 'MACAddress').replace(/:/g, '-') + '"}'); // hanya kartu fisik
    }
    var build = teks(isi(os, 'BuildNumber'));
    return '{"pabrikan":' + js(pabrikan) + ',"model":' + js(model) +
        ',"motherboard":' + js(rapi(gabung([teks(isi(papan, 'Manufacturer')), teks(isi(papan, 'Product'))], ' '))) +
        ',"bios":' + js(rapi(gabung([teks(isi(bios, 'SMBIOSBIOSVersion')), tgl && tgl[1] + '-' + tgl[2] + '-' + tgl[3]], ', '))) +
        ',"cpu":' + js(teks(isi(cpu[0], 'Name'))) + ',"cpu_core":' + angka(core, 1, 4096) + ',"cpu_thread":' + angka(thread, 1, 4096) +
        ',"ram":[' + ram.join(',') + '],"gpu":[' + gpu.join(',') + '],"os_build":' + js(rapi(gabung([teks(isi(os, 'OSArchitecture')), build && 'build ' + build], ', '))) +
        ',"nic":[' + nic.join(',') + '],"rustdesk":' + js(rustdesk()) + '}';
}

function baca_os() { return wmi('cimv2', 'SELECT * FROM Win32_OperatingSystem')[0]; }

function laporan(os, persen, json_disk, json_spek) {
    var total = Number(isi(os, 'TotalVisibleMemorySize')), nyala = isi(os, 'LastBootUpTime');
    return '{' + identitas(os) + ',"ip_lokal":' + ip_lokal() +
        ',"uptime_detik":' + (nyala ? angka((waktu_wmi(isi(os, 'LocalDateTime')) - waktu_wmi(nyala)) / 1000, 0, 1e10) : 'null') +
        ',"cpu_persen":' + angka(persen, 0, 100) +
        ',"ram_persen":' + angka((total - isi(os, 'FreePhysicalMemory')) * 100 / total, 0, 100) + ',"ram_total_mb":' + angka(total / 1024, 1, 1e9) +
        ',"drive":' + drive() + ',"disk":' + json_disk + ',"spek":' + json_spek + '}';
}

function cpu_sesaat() {
    var lama = cpu_mentah();
    WScript.Sleep(1000);
    return cpu_persen(lama, cpu_mentah());
}

// ---------- Bicara dengan server ----------

// Token tidak boleh lewat jaringan tanpa HTTPS.
function periksa_alamat(s) {
    if (!/^(https:\/\/[A-Za-z0-9]|http:\/\/(localhost|127\.0\.0\.1)([:\/]|$))[A-Za-z0-9.:\/_-]*$/.test(s)) gagal('Alamat server "' + s + '" tidak valid. Contoh: https://it.domainmu.com');
    return s.replace(/\/$/, '');
}

function post(url, token, badan) {
    var h = new ActiveXObject('WinHttp.WinHttpRequest.5.1');
    h.Open('POST', url, false);
    h.SetTimeouts(10000, 10000, 15000, 15000);
    h.Option(6) = false; // token tidak ikut dibawa ke alamat lain
    try {
        h.Option(9) = 0x800; // TLS 1.2; di Windows 7 bawaannya hanya TLS 1.0
    } catch (e) {} // Windows 7 tanpa KB3140245
    h.SetRequestHeader('Content-Type', 'application/json');
    h.SetRequestHeader('User-Agent', 'pantauit-agent/' + VERSI + ' (cmd)');
    if (token) h.SetRequestHeader('Authorization', 'Bearer ' + token);
    h.Send(badan);
    return h;
}

function sebab(e) {
    var s = rapi(e.message, 200) || 'kode ' + (e.number >>> 0).toString(16);
    // 12175 dan 12157: gagal menyepakati HTTPS
    return /^800[0-9a-f]+(2f8f|2f7d)$/.test((e.number >>> 0).toString(16)) ? s + ' (Windows 7 butuh SP1 dan update KB3140245 supaya bisa HTTPS TLS 1.2; periksa juga tanggal PC ini)' : s;
}

function config() {
    var m = /^server=(\S+)\r\ntoken=([A-Za-z0-9_-]{16,})\r\n$/.exec(baca(CONFIG));
    return m && { server: m[1], token: m[2] };
}

function daftar(server, kode) { // = token baru
    var lama = config(), h; // token lama hanya dikirim ke server yang sama
    try {
        h = post(server + '/api/agent/daftar', null, '{"kode":' + js(rapi(kode)) + ',' + identitas(baca_os()) + ',"token_lama":' + js(lama && lama.server == server ? lama.token : null) + '}');
    } catch (e) {
        gagal('Server ' + server + ' tidak bisa dihubungi: ' + sebab(e));
    }
    var token = /"token":"([A-Za-z0-9_-]{16,})"/.exec(h.ResponseText), pesan = /"error":"([^"]*)"/.exec(h.ResponseText);
    if (h.Status == 201 && token) return token[1];
    gagal('Pendaftaran ditolak (HTTP ' + h.Status + '): ' + (pesan ? pesan[1] : 'periksa alamat server dan pengaturan Cloudflare'));
}

// Dijalankan Task Scheduler tiap menit. Yang perlu diingat antar laporan ada di file INGATAN, satu isian per baris:
// tunda, bacaan CPU, jam baca disk dan spek, disk, spek, pesan log terakhir.
function lapor(langsung) {
    var c = config(), g = baca(INGATAN).split('\r\n'), kini = new Date().getTime(), pesan, tunda = 0;
    if (!c) gagal(CONFIG + ' tidak bisa dibaca. Jalankan sebagai Administrator, dan pasang agent dulu.');
    if (!langsung && kini < Number(g[0])) return;
    if (!langsung) WScript.Sleep(Math.random() * 20000); // supaya semua PC tidak melapor di detik yang sama
    var cpu = cpu_mentah(), lama = (g[1] || '').split(' ');
    try {
        var os = baca_os(), persen = lama.length == 2 ? cpu_persen([Number(lama[0]), Number(lama[1])], cpu) : null;
        if (persen === null) persen = cpu_sesaat();
        if (!(Math.abs(kini - g[2]) < 3600000)) { // AC-12.7
            g[3] = disk();
            g[4] = spek(os);
            g[2] = kini;
        }
        var h = post(c.server + '/api/agent/lapor', c.token, laporan(os, persen, g[3], g[4]));
        if (h.Status == 401) {
            pesan = 'Token tidak berlaku. Daftarkan ulang agent.';
            tunda = kini + 900000; // AC-12.4
        } else {
            pesan = h.Status >= 200 && h.Status < 300 ? 'Laporan diterima server' : 'Laporan gagal: server membalas HTTP ' + h.Status;
        }
    } catch (e) {
        pesan = 'Laporan gagal: ' + sebab(e);
    }
    if (g[5] != pesan) catat(pesan); // pesan yang sama berturut-turut ditulis sekali
    tulis(INGATAN, [tunda, cpu.join(' '), g[2], g[3], g[4], pesan.replace(/[^ -~]/g, '?')].join('\r\n'));
    if (langsung) WScript.Echo(pesan);
}

function catat(pesan) {
    function dua(n) { return ('0' + n).slice(-2); }
    var d = new Date(), besar = fso.FileExists(LOG) && fso.GetFile(LOG).Size > 1000000;
    var t = fso.OpenTextFile(LOG, besar ? 2 : 8, true);
    t.WriteLine(d.getFullYear() + '-' + dua(d.getMonth() + 1) + '-' + dua(d.getDate()) + ' ' + dua(d.getHours()) + ':' + dua(d.getMinutes()) + ':' + dua(d.getSeconds()) + ' ' + pesan.replace(/[^ -~]/g, '?'));
    t.Close();
}

// ---------- Pasang dan hapus ----------

function jalankan(perintah) { return sh.Run('"' + SYSTEM32 + perintah, 0, true); } // = exit code

function wajib_admin() {
    if (jalankan('reg.exe" query HKU\\S-1-5-19') != 0) gagal('Butuh hak Administrator. Klik kanan Command Prompt, pilih Run as administrator, lalu ulangi.');
}

function xml_tugas() {
    function x(s) { return s.replace(/&/g, '&amp;').replace(/</g, '&lt;'); }
    return '<Task version="1.2" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">' +
        '<RegistrationInfo><Description>Melaporkan status dan kondisi PC ini ke Arunika Netra.</Description></RegistrationInfo>' +
        '<Triggers><TimeTrigger><Repetition><Interval>PT1M</Interval></Repetition><StartBoundary>2020-01-01T00:00:00</StartBoundary></TimeTrigger></Triggers>' +
        '<Principals><Principal id="a"><UserId>S-1-5-18</UserId><RunLevel>HighestAvailable</RunLevel></Principal></Principals>' +
        '<Settings><MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy><DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries>' +
        '<StopIfGoingOnBatteries>false</StopIfGoingOnBatteries><StartWhenAvailable>true</StartWhenAvailable><ExecutionTimeLimit>PT5M</ExecutionTimeLimit></Settings>' +
        '<Actions Context="a"><Exec><Command>' + x(SYSTEM32) + 'cscript.exe</Command><Arguments>//B //Nologo //E:JScript "' + x(PROGRAM) + '" lapor</Arguments></Exec></Actions></Task>';
}

function penjadwal() {
    var s = new ActiveXObject('Schedule.Service');
    s.Connect();
    return s.GetFolder('\\');
}

function pasang(server, kode) {
    server = periksa_alamat(server);
    wajib_admin();
    if (jalankan('sc.exe" query PantauITAgent') == 0) gagal('PC ini sudah memakai pantauit-agent.exe. Hapus dulu dengan pantauit-agent.exe uninstall.');
    WScript.Echo('Mendaftarkan PC ini ke ' + server + ' ...');
    var token = daftar(server, kode); // agent lama, jika ada, tetap berjalan seperti semula
    if (!fso.FolderExists(FOLDER)) fso.CreateFolder(FOLDER);
    if (WScript.ScriptFullName.toLowerCase() != PROGRAM.toLowerCase()) fso.CopyFile(WScript.ScriptFullName, PROGRAM, true);
    if (!fso.FolderExists(DATA)) fso.CreateFolder(DATA);
    if (jalankan('icacls.exe" "' + DATA + '" /inheritance:r /grant:r *S-1-5-18:(OI)(CI)F *S-1-5-32-544:(OI)(CI)F') != 0) gagal('Izin folder ' + DATA + ' tidak bisa diatur.');
    hapus(INGATAN);
    tulis(CONFIG, 'server=' + server + '\r\ntoken=' + token + '\r\n');
    penjadwal().RegisterTask(TUGAS, xml_tugas(), 6, 'SYSTEM', null, 5).Run(null); // 6 = buat atau ganti, 5 = akun service
    WScript.Echo('Agent terpasang dan berjalan. Dalam 2 menit PC ini tampil Online di Arunika Netra.');
}

function copot() {
    wajib_admin();
    try {
        penjadwal().DeleteTask(TUGAS, 0);
    } catch (e) {} // memang belum terpasang
    if (fso.FolderExists(DATA)) fso.DeleteFolder(DATA, true);
    // dihapus dua detik lagi: cmd masih membaca file ini. rd tanpa /s hanya menghapus folder yang sudah kosong.
    sh.Run('"' + SYSTEM32 + 'cmd.exe" /c ""' + SYSTEM32 + 'ping.exe" -n 3 127.0.0.1 >nul & del "' + PROGRAM + '" & rd "' + FOLDER + '""', 0, false);
    WScript.Echo('Agent dihapus dari PC ini. Cabut juga tokennya di halaman aset Arunika Netra.');
}

function utama(a) {
    var pilihan = {}, os;
    for (var i = 1; i + 1 < a.length; i += 2) pilihan[a(i)] = a(i + 1);
    switch (a.length ? a(0) : '') {
        case 'install':
            if (!pilihan['--server'] || !pilihan['--kode']) gagal(CARA_PAKAI);
            return pasang(pilihan['--server'], pilihan['--kode']);
        case 'uninstall': return copot();
        case 'lapor': return lapor(WScript.Interactive); // Task Scheduler memakai //B
        case 'cek':
            os = baca_os();
            return WScript.Echo(laporan(os, cpu_sesaat(), disk(), spek(os)));
        default: gagal(CARA_PAKAI);
    }
}

if (typeof TES == 'undefined') {
    try {
        utama(WScript.Arguments);
    } catch (e) {
        gagal('Gagal: ' + sebab(e));
    }
}
