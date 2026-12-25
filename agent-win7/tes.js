// Menjalankan `cek` dengan data WMI tiruan dari sebuah PC Windows 7, lalu membandingkannya dengan contoh.json.
// contoh.json juga dibaca tes server (server/src/agent.rs), jadi isinya pasti diterima server.
//   cscript //Nologo //E:JScript agent-win7\tes.js            tambahkan --tulis untuk memperbarui contoh.json
var TES = true;
var berkas = new ActiveXObject('Scripting.FileSystemObject');
var sini = berkas.GetParentFolderName(WScript.ScriptFullName) + '\\';
eval(berkas.OpenTextFile(sini + 'pantauit-agent.cmd', 1).ReadAll());

function sama(a, b, apa) {
    if (a === b) return;
    WScript.StdErr.WriteLine('GAGAL ' + apa + '\r\n  dapat    : ' + a + '\r\n  seharusnya: ' + b);
    WScript.Quit(1);
}

var smart = [16, 0], kosong = [];
for (var i = 0; i < 360; i++) smart.push(0);
smart[2] = 9; smart[7] = 99; // jam menyala
smart[14] = 194; smart[19] = 38; // suhu
var usb = { DeviceID: '\\\\.\\PHYSICALDRIVE1', Index: 1, Model: 'WD Elements USB Device', PNPDeviceID: 'USBSTOR\\DISK&VEN_WD\\1', Size: '1000202273280', SerialNumber: 'WXA1' };
var DATA_WMI = {
    Win32_OperatingSystem: [{ Caption: 'Microsoft Windows 7 Professional ', CSDVersion: 'Service Pack 1', BuildNumber: '7601', OSArchitecture: '32-bit',
        TotalVisibleMemorySize: '3000000', FreePhysicalMemory: '750000', LastBootUpTime: '20261223083000.123456+420', LocalDateTime: '20261224093005.654321+420' }],
    Win32_ComputerSystem: [{ DNSHostName: 'KASIR-01' }],
    Win32_BIOS: [{ SerialNumber: 'To be filled by O.E.M.', SMBIOSBIOSVersion: 'P1.20', ReleaseDate: '20120515000000.000000+000' }],
    Win32_ComputerSystemProduct: [{ Vendor: 'To Be Filled By O.E.M.', Name: 'H61M-VS', Version: null }],
    Win32_BaseBoard: [{ Manufacturer: 'ASRock', Product: 'H61M-VS' }],
    Win32_Processor: [{ Name: 'Intel(R) Core(TM) i3-2120 CPU @ 3.30GHz', NumberOfCores: 2, NumberOfLogicalProcessors: 4 }],
    Win32_PhysicalMemory: [{ Capacity: '4294967296', Speed: 1333, Manufacturer: 'Kingston', PartNumber: '99U5471-020.A00LF ', SerialNumber: '7E2D1A05' },
        { Capacity: '2147483648', Speed: 1333, Manufacturer: '0198', PartNumber: 'Unknown', SerialNumber: ' ' }, { Capacity: null }],
    Win32_VideoController: [{ Name: 'Intel(R) HD Graphics' }, { Name: 'Intel(R) HD Graphics' }],
    Win32_NetworkAdapter: [{ Name: 'Realtek "GbE"  Controller\u2122', PNPDeviceID: 'PCI\\VEN_10EC', MACAddress: 'AA:BB:CC:DD:EE:FF' }, { Name: 'VPN', PNPDeviceID: 'ROOT\\NET', MACAddress: '00:FF:00:00:00:01' }],
    Win32_NetworkAdapterConfiguration: [{ IPAddress: ['192.168.1.30', 'fe80::1'] }, { IPAddress: ['169.254.3.4', '192.168.1.30'] }, { IPAddress: null }],
    Win32_LogicalDisk: [{ DeviceID: 'C:', Size: '107374182400', FreeSpace: '9663676416' }, { DeviceID: 'D:', Size: '392000000000', FreeSpace: '196000000000' },
        { DeviceID: 'E:', Size: '1000202273280', FreeSpace: '1' }, { DeviceID: 'F:', Size: null, FreeSpace: null }],
    Win32_DiskDrive: [{ DeviceID: '\\\\.\\PHYSICALDRIVE0', Index: 0, Model: 'ST500DM002-1BD142 ATA Device', PNPDeviceID: 'IDE\\DiskST500DM002\\5&1&0&0.0.0', Size: '500105249280', SerialNumber: '2020202020202020202020203357354232434e44' },
        { DeviceID: '\\\\.\\PHYSICALDRIVE2', Index: 2, Model: 'KINGSTON SSD A400 ATA Device', PNPDeviceID: 'IDE\\DiskKINGSTON\\5&2&0&1.0.0', Size: '120031511040', SerialNumber: '    50026B7784A1B2C3' },
        { DeviceID: '\\\\.\\PHYSICALDRIVE3', Index: 3, Model: 'Generic Card Reader USB Device', PNPDeviceID: 'USBSTOR\\X', Size: null }, usb],
    MSStorageDriver_FailurePredictStatus: [{ InstanceName: 'IDE\\DiskST500DM002\\5&1&0&0.0.0_0', PredictFailure: true }, { InstanceName: 'IDE\\DiskKINGSTON\\5&2&0&1.0.0_0', PredictFailure: false }],
    MSStorageDriver_ATAPISmartData: [{ InstanceName: 'IDE\\DiskST500DM002\\5&1&0&0.0.0_0', VendorSpecific: smart }],
    Win32_PerfRawData_PerfOS_Processor: [{ Timestamp_Sys100NS: '132000000000000000', PercentProcessorTime: '1000000000' }]
};
wmi = function (ruang, kueri) {
    if (/InterfaceType = 'USB'/.test(kueri)) return [usb];
    if (/^ASSOCIATORS OF \{Win32_DiskDrive.DeviceID='\\\\\\\\\.\\\\PHYSICALDRIVE1'\}/.test(kueri)) return [{ DeviceID: 'Disk #1, Partition #0' }];
    if (/^ASSOCIATORS OF \{Win32_DiskPartition.DeviceID='Disk #1, Partition #0'\}/.test(kueri)) return [{ DeviceID: 'E:' }];
    return DATA_WMI[/FROM (\w+)/.exec(kueri)[1]] || kosong; // MSFT_PhysicalDisk tidak ada di Windows 7
};
registri = function () { return null; };
rustdesk = function () { return null; };

sama(cpu_persen([1000, 500], [2000, 1250]), 25, 'CPU dari dua bacaan');
sama(cpu_persen([1000, 500], [2000, 100]), null, 'CPU setelah PC dinyalakan ulang');
sama(cpu_persen([1000, 500], [1000 + 37e9, 600]), null, 'CPU dari bacaan yang terlalu lama');
sama(js(rapi('  a\t"b" \\ \u00e9 ')), '"a \\u0022b\\u0022 \\u005c \\u00e9"', 'teks JSON');
sama(periksa_alamat('https://it.domainmu.com/'), 'https://it.domainmu.com', 'alamat server');

var os = baca_os(), hasil = laporan(os, 25, disk(), spek(os)) + '\n';
if (WScript.Arguments.length && WScript.Arguments(0) == '--tulis') {
    var t = berkas.CreateTextFile(sini + 'contoh.json', true);
    t.Write(hasil);
    t.Close();
}
sama(hasil, berkas.OpenTextFile(sini + 'contoh.json', 1).ReadAll(), 'isi laporan');
WScript.Echo('Lulus');
