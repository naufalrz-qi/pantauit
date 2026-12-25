#!/bin/sh
# Menjalankan `cek` di Linux dan FreeBSD tiruan, lalu membandingkannya dengan contoh.json dan contoh-bsd.json.
# contoh.json dan contoh-penjaga.json juga dibaca tes server (server/src/agent.rs), jadi isinya pasti diterima server.
#   sh agent-unix/tes.sh        (di Windows lewat Git Bash)
set -eu
export MSYS=winsymlinks:lnk # Git Bash: ln -s jangan menyalin
sini=$(cd "$(dirname "$0")" && pwd)
t=$(mktemp -d)
trap 'rm -rf "$t"' EXIT
isi() { mkdir -p "$(dirname "$t/$1")"; cat >"$t/$1"; }
tiru() { { echo '#!/bin/sh'; cat; } | isi "bin/$1"; chmod +x "$t/bin/$1"; }

# `balasan` berisi satu baris per laporan: "kode isi". Agent berhenti setelah baris terakhir.
# "resolve" di isinya = internet mati, jadi ping keluar juga tidak dijawab. "refused" = hanya server yang mati.
penjaga_tiruan() {
    echo 'url = "http://localhost/api/agent/lapor"' | isi etc/pantauit/agent.conf
    mkdir -p "$t/var/run"
    echo 1000000 >"$t/jam"
    tiru date <<'X'
if [ "$1" = +%s ]; then cat "$PANTAUIT_AKAR/jam"; else echo waktu; fi
X
    tiru sleep <<'X'
cd "$PANTAUIT_AKAR"
echo $(($(cat jam) + $1)) >jam.baru && mv jam.baru jam
[ "$(grep -c . laporan 2>/dev/null)" != "$(grep -c . balasan)" ] || kill $PPID
X
    tiru curl <<'X'
cd "$PANTAUIT_AKAR"
for u; do :; done
case $u in
    telnet://192.168.1.1:80 | telnet://192.168.1.1:8291 | telnet://192.168.1.50:80 | telnet://192.168.1.50:9100) printf %s "$u" ;;
    telnet://*) exit 28 ;;
    http://192.168.1.1/) printf '<html><TITLE id=a>\n RouterOS "v7"\t</title><title>bukan</title>' ;;
    http://192.168.1.50/) printf '<html>tanpa judul' ;;
    *)
        cat >>laporan
        echo >>laporan
        sed -n "$(grep -c . laporan)p" balasan | { read -r kode isi; printf '%s\n%s' "$isi" "$kode"; }
        ;;
esac
X
    tiru ping <<'X'
cd "$PANTAUIT_AKAR"
for ip; do :; done
echo "$ip" >>ping
case $ip in
    127.0.0.1 | 192.168.1.50) ;;
    192.168.1.1) printf '5 packets transmitted, 5 packets received, 0.0%% packet loss\nround-trip min/avg/max/stddev = 0.301/0.402/0.541/0.087 ms\n' ;;
    8.8.8.8 | 1.0.0.1)
        if sed -n "$(($(grep -c . laporan 2>/dev/null) + 1))p" balasan | grep -q resolve; then echo 'ping: connect: Network is unreachable' && exit 2; fi
        [ "$ip" != 8.8.8.8 ] || printf '5 packets transmitted, 5 received, 0%% packet loss, time 4005ms\nrtt min/avg/max/mdev = 18.1/18.6/19.2/0.4 ms\n'
        [ "$ip" != 1.0.0.1 ] || printf '6 packets transmitted, 5 received, 16.6667%% packet loss, time 5011ms\nrtt min/avg/max/mdev = 20.9/21.4/22.0/0.4 ms\n'
        ;;
    *) exit 1 ;;
esac
X
}
jaga() { # baris-baris balasan
    rm -f "$t/laporan" "$t/ping" "$t/log"
    printf '%s\n' "$@" >"$t/balasan"
    PATH=$t/bin:$PATH PANTAUIT_AKAR=$t ${TES_SH:-sh} "$sini/pantauit-agent.sh" jalankan >"$t/log" 2>&1 || :
} 2>/dev/null # "Terminated"
laporan_ke() { sed -n "$1p" "$t/laporan" | sed 's/.*,"cek":/"cek":/'; } # mulai dari isian cek
sama() { [ "$1" = "$2" ] || { printf 'seharusnya: %s\nhasilnya:   %s\n' "$2" "$1" >&2; exit 1; }; }
LANCAR='"internet":{"router":{"kirim":5,"terima":5,"ms":0},"luar":{"kirim":11,"terima":10,"ms":19},"putus":['

# ---------- FreeBSD (TrueNAS): ZFS, smartmontools, tanpa /proc ----------
(
t=$t/bsd
tiru uname <<'X'
case $1 in -s) echo FreeBSD ;; -n) echo nas ;; -m) echo amd64 ;; -r) echo 13.3-RELEASE ;; -sr) echo FreeBSD 13.3-RELEASE ;; esac
X
tiru sleep <<'X'
touch "$PANTAUIT_AKAR/tidur"
X
tiru sysctl <<'X'
case $2 in
    security.jail.jailed) echo "${JAIL:-0}" ;;
    kern.cp_time) if [ -e "$PANTAUIT_AKAR/tidur" ]; then echo 130 0 20 0 1050; else echo 100 0 0 0 900; fi ;;
    hw.physmem) echo 17179869184 ;;
    kstat.zfs.misc.arcstats.size) echo 8589934592 ;;
    hw.model) echo 'Intel(R) Xeon(R) CPU E3-1220 v6 @ 3.00GHz' ;;
    hw.ncpu | kern.smp.cores) echo 4 ;;
    *) exit 1 ;;
esac
X
tiru vmstat <<'X'
printf '     4096 bytes per page\n   500000 pages active\n   524288 pages inactive\n   262144 pages in the laundry queue\n  2621440 pages wired down\n   262144 pages free\n'
X
tiru ps <<'X'
[ "$*" = "-o etime= -p 1" ] && echo ' 12-03:04:05'
X
tiru ifconfig <<'X'
cat <<'Y'
igb0: flags=8863<UP,BROADCAST,RUNNING> metric 0 mtu 1500
	ether 0c:c4:7a:11:22:33
	inet 192.168.1.20 netmask 0xffffff00 broadcast 192.168.1.255
lo0: flags=8049<UP,LOOPBACK,RUNNING> metric 0 mtu 16384
	inet 127.0.0.1 netmask 0xff000000
bridge0: flags=8843<UP> metric 0 mtu 1500
	ether 58:9c:fc:10:ff:aa
Y
X
tiru kenv <<'X'
case $2 in
    smbios.system.maker) echo Supermicro ;; smbios.system.product) echo 'X11SSM-F' ;; smbios.system.serial) echo S1234567 ;;
    smbios.planar.maker) echo Supermicro ;; smbios.planar.product) echo 'X11SSM-F' ;;
    smbios.bios.version) echo 2.4 ;; smbios.bios.reldate) echo 11/08/2019 ;; *) exit 1 ;;
esac
X
tiru dmidecode <<'X'
printf 'Memory Device\n\tSize: 16 GB\n\tSpeed: 2400 MT/s\n'
X
tiru mount <<'X'
echo 'boot-pool/ROOT/default on / (zfs, local, noatime, nfsv4acls)'
echo 'devfs on /dev (devfs, local, multilabel)'
echo 'tank on /mnt/tank (zfs, local, nfsv4acls)'
echo 'tank/data on /mnt/tank/data (zfs, local, nfsv4acls)'
echo 'nas2:/vol on /mnt/jauh (nfs)'
echo '/dev/da0s1 on /media/usb (ufs, local)'
X
tiru df <<'X'
[ "$*" = "-kP / /mnt/tank /mnt/tank/data" ] || { echo "df dipanggil dengan: $*" >&2; exit 1; }
echo 'Filesystem 1024-blocks Used Available Capacity Mounted on'
echo 'boot-pool/ROOT/default 104857600 1 94371840 10% /'
echo 'tank 52428896 96 52428800 0% /mnt/tank'
echo 'tank/data 1000000000 1 52428800 95% /mnt/tank/data'
X
tiru zfs <<'X'
case $5 in
    boot-pool) printf '53687091200\t53687091200\n' ;;
    tank) printf '1020054732800\t53687091200\n' ;; # penuh 95%, walau df di /mnt/tank bilang lega
esac
X
tiru smartctl <<'X'
case $* in
    --scan) printf '/dev/ada0 -d atacam # /dev/ada0, ATA device\n/dev/da0 -d scsi # /dev/da0, SCSI device\n/dev/nvme0 -d nvme # /dev/nvme0, NVMe device\n' ;;
    *-i*ada0) printf 'Device Model:     WDC WD40EFRX\nSerial Number:    WD-WCC7K1234567\nUser Capacity:    4,000,787,030,016 bytes [4.00 TB]\nRotation Rate:    5400 rpm\n' ;;
    *-i*da0) printf 'Vendor:               SanDisk\nProduct:              Cruzer\nUser Capacity:        8,004,304,896 bytes [8.00 GB]\n' ;;
    *-i*nvme0) printf 'Model Number:                       Samsung SSD 970\nSerial Number:                      S466NX0K765432\nTotal NVM Capacity:                 500,107,862,016 [500 GB]\n' ;;
    *ada0) printf 'SMART overall-health self-assessment test result: PASSED\n194 Temperature_Celsius 0x0022 120 107 000 Old_age Always - 30\n' ;;
    *nvme0) printf 'SMART overall-health self-assessment test result: PASSED\nTemperature:                        41 Celsius\nPercentage Used:                    7%%\n' ;;
esac
X
tiru rustdesk <<'X'
exit 1
X
PATH=$t/bin:$PATH PANTAUIT_AKAR=$t ${TES_SH:-sh} "$sini/pantauit-agent.sh" cek >"$t/hasil.json"
if [ "${1:-}" = --tulis ]; then cp "$t/hasil.json" "$sini/contoh-bsd.json"; fi
diff "$sini/contoh-bsd.json" "$t/hasil.json"
JAIL=1 PATH=$t/bin:$PATH PANTAUIT_AKAR=$t ${TES_SH:-sh} "$sini/pantauit-agent.sh" cek | grep -q '"nomor_seri":null'

# mencari perangkat: route dan arp dalam susunan macOS, FreeBSD, dan OpenBSD
penjaga_tiruan
tiru route <<'X'
printf '   route to: 8.8.8.8\ndestination: default\n       mask: default\n    gateway: 192.168.1.1\n  interface: igb0\n'
X
tiru arp <<'X'
echo '? (192.168.1.1) at a:bb:c:0:0:1 on en0 ifscope [ethernet]'
echo '? (192.168.1.20) at 0c:c4:7a:11:22:33 on igb0 permanent [ethernet]'
echo '192.168.1.50                         aa:bb:cc:00:00:50    em0 19m59s'
echo '? (192.168.1.60) at (incomplete) on en0 ifscope [ethernet]'
echo '? (192.168.1.255) at ff:ff:ff:ff:ff:ff on en0 ifscope [ethernet]'
X
jaga '200 {"cek":[],"pindai":true}' '204 '
sama "$(laporan_ke 2)" '"cek":{"hidup":[],"mati":[]},'"$LANCAR"']},"pindai":{"jaringan":"192.168.1.0","router":"192.168.1.1","alat":[{"ip":"192.168.1.1","mac":"0A-BB-0C-00-00-01","port":[80,8291],"nama":"RouterOS \"v7\""},{"ip":"192.168.1.50","mac":"AA-BB-CC-00-00-50","port":[80,9100],"nama":null}]}}'
) &
bsd=$!

# ---------- Linux ----------
echo 'PRETTY_NAME="Ubuntu 24.04.1 LTS"' | isi etc/os-release
echo '273600.42 1000000.00' | isi proc/uptime
echo 'cpu  100 0 100 700 100 0 0 0 0 0' | isi proc/stat
printf 'MemTotal: 16384000 kB\nMemFree: 1000 kB\nMemAvailable: 4096000 kB\n' | isi proc/meminfo
isi proc/mounts <<'X'
/dev/nvme0n1p2 / ext4 rw 0 0
tmpfs /run tmpfs rw 0 0
/dev/sda1 /home ext4 rw 0 0
/dev/sda1 /srv/bind ext4 rw 0 0
nas:/data /mnt/nas nfs4 rw 0 0
/dev/loop0 /snap/core/1 squashfs ro 0 0
/dev/sdb1 /media/budi/USB ext4 rw 0 0
X
for i in 0 1; do printf 'processor\t: %s\nmodel name\t: Intel(R) Core(TM) i5-10500 CPU\nphysical id\t: 0\ncore id\t\t: 0\n\n' $i; done | isi proc/cpuinfo
for x in 'sys_vendor=Dell Inc.' 'product_name=OptiPlex  7090 ' 'product_serial=5CG"12\34' 'board_vendor=Dell Inc.' 'board_name=0K2N1V' 'bios_version=1.2.3' 'bios_date=05/15/2023'; do
    printf '%s\n' "${x#*=}" | isi "sys/class/dmi/id/${x%%=*}" # echo di dash menelan \34
done
echo aa:bb:cc:dd:ee:ff | isi sys/class/net/eth0/address
mkdir -p "$t/drv/e1000e" "$t/sys/class/net/eth0/device" "$t/sys/class/net/docker0" "$t/sys/block/loop0"
ln -s "$t/drv/e1000e" "$t/sys/class/net/eth0/device/driver"
blok() { # nama model rotational removable
    echo "$2" | isi "sys/block/$1/device/model"
    echo "$3" | isi "sys/block/$1/queue/rotational"
    echo "$4" | isi "sys/block/$1/removable"
    echo 1000215216 | isi "sys/block/$1/size"
}
blok nvme0n1 'Samsung SSD 980' 0 0
echo 41850 | isi sys/block/nvme0n1/device/hwmon1/temp1_input
echo 'S649NF0R123456  ' | isi sys/block/nvme0n1/device/serial
blok sda 'WDC WD5000AAKX' 1 0
printf '\0\200\0\024     WD-WCAYUJ123456' | isi sys/block/sda/device/vpd_pg80
blok sdb 'Flash Disk' 1 1
blok vda '' 1 0

tiru uname <<'X'
case $1 in -s) echo Linux ;; -n) echo srv-web ;; -m) echo x86_64 ;; -r) echo 6.8.0-45-generic ;; esac
X
tiru sleep <<'X'
echo 'cpu  150 0 125 725 100 0 0 0 0 0' >"$PANTAUIT_AKAR/proc/stat"
X
tiru ip <<'X'
case $* in
    *' route get '*) printf '8.8.8.8 via 192.168.1.1 dev eth0 src 192.168.1.10 uid 0 \n    cache \n' && exit ;;
    *' br-lan') echo 'Device "br-lan" does not exist.' >&2 && exit 1 ;;
esac
echo '1: lo    inet 127.0.0.1/8 scope host lo'
echo '2: eth0    inet 192.168.1.10/24 brd 192.168.1.255 scope global eth0'
echo '3: docker0    inet 172.17.0.1/16 scope global docker0'
X
tiru df <<'X'
[ "$*" = "-kP / /home /srv/bind" ] || { echo "df dipanggil dengan: $*" >&2; exit 1; }
echo 'Filesystem 1024-blocks Used Available Capacity Mounted on'
echo '/dev/nvme0n1p2 104857600 1 44040192 58% /'
echo '/dev/sda1 4294967296 1 214748365 95% /home'
echo '/dev/sda1 4294967296 1 214748365 95% /srv/bind'
X
tiru smartctl <<'X'
case $* in
    *nvme0n1) printf 'SMART overall-health self-assessment test result: PASSED\nTemperature:                        35 Celsius\nPercentage Used:                    3%%\n' ;;
    *sda) printf 'SMART overall-health self-assessment test result: FAILED!\n194 Temperature_Celsius 0x0022 064 050 000 Old_age Always - 36 (Min/Max 20/50)\n' ;;
esac
X
tiru dmidecode <<'X'
printf 'Memory Device\n\tSize: 8 GB\n\tSpeed: 3200 MT/s\n\tManufacturer: Kingston\n\tSerial Number: BB86"B7A5\n\tPart Number: KF3200C16D4/8GX   \n\tConfigured Memory Speed: 2666 MT/s\n\n'
printf 'Memory Device\n\tSize: No Module Installed\n\tManufacturer: NO DIMM\n\tSerial Number: 99\n\nMemory Device\n\tSize: 8192 MB\n\tSpeed: Unknown\n\tManufacturer: 04CD\n\tSerial Number: Not Specified\n\tPart Number: Unknown\n'
X
tiru lspci <<'X'
echo '00:02.0 VGA compatible controller: Intel Corporation UHD Graphics 630 (rev 02)'
echo '00:1f.6 Ethernet controller: Intel Corporation Ethernet Connection'
X
tiru rustdesk <<'X'
echo 'log yang bukan ID'; echo 123456789
X

PATH=$t/bin:$PATH PANTAUIT_AKAR=$t ${TES_SH:-sh} "$sini/pantauit-agent.sh" cek >"$t/hasil.json"
if [ "${1:-}" = --tulis ]; then cp "$t/hasil.json" "$sini/contoh.json"; fi
diff "$sini/contoh.json" "$t/hasil.json"

# container: nomor seri mesin induk dan disk-nya tidak ikut
printf 'PATH=/bin\0container=lxc\0' | isi proc/1/environ
PATH=$t/bin:$PATH PANTAUIT_AKAR=$t ${TES_SH:-sh} "$sini/pantauit-agent.sh" cek >"$t/hasil.json"
grep -q '"hostname":"srv-web","nomor_seri":null' "$t/hasil.json"
! grep -q 'S649NF0R123456\|WCAYUJ123456' "$t/hasil.json"

# ---------- Penjaga cabang ----------

# alamat dari balasan pertama di-ping, hasilnya ikut laporan kedua. Internet yang dikirim server tidak pernah di-ping.
penjaga_tiruan
jaga '200 {"cek":["192.168.1.51","9.9.9.9","010.0.0.1","192.168.1.50","172.32.0.1"]}' '204 '
sama "$(laporan_ke 1)" '"cek":{"hidup":[],"mati":[]}}'
sama "$(laporan_ke 2)" '"cek":{"hidup":["192.168.1.50"],"mati":["192.168.1.51"]},'"$LANCAR]}}"
sama "$(sort -u "$t/ping" | tr '\n' ' ')" '1.0.0.1 127.0.0.1 192.168.1.1 192.168.1.50 192.168.1.51 8.8.8.8 '

# AC-26.1 dan AC-26.2: server mati bukan putus; putus diingat walau agent dimatikan, dan dikirim sampai diterima server
jaga '200 {"cek":[]}' '000 connection refused' '000 could not resolve host' '000 could not resolve host'
sama "$(cat "$t/etc/pantauit/putus")" "$(($(cat "$t/jam") - 40)) true"
jaga '500 ' '200 {"cek":[]}' '200 {"cek":[]}' '204 ' '204 '
sama "$(laporan_ke 1)" '"cek":{"hidup":[],"mati":[]},'"$LANCAR"'{"mulai":41,"selesai":0,"router":true}]}}'
laporan_ke 2 | grep -qE '"putus":\[\{"mulai":[0-9]+,"selesai":[0-9]+,"router":true\}\]\}\}$'
sama "$(laporan_ke 4)" '"cek":{"hidup":[],"mati":[]},'"$LANCAR]}}"
sama "$(laporan_ke 5)" '"cek":{"hidup":[],"mati":[]}}' # bukan penjaga lagi
[ ! -e "$t/etc/pantauit/putus" ]

# FR-27: laporan berikutnya langsung dikirim bersama hasil pencarian; permintaan kedua dalam dua menit diabaikan
isi proc/net/arp <<'X'
IP address       HW type     Flags       HW address            Mask     Device
192.168.1.50     0x1         0x2         aa:bb:cc:00:00:50     *        eth0
192.168.1.77     0x1         0x0         aa:bb:cc:00:00:77     *        eth0
192.168.1.78     0x1         0x2         00:00:00:00:00:00     *        eth0
192.168.1.1      0x1         0x2         aa:bb:cc:00:00:01     *        eth0
172.17.0.2       0x1         0x2         02:42:ac:11:00:02     *        docker0
X
jaga '200 {"cek":[],"pindai":true}' '200 {"cek":[],"pindai":true}' '200 {"cek":[]}'
sama "$(grep -c '"pindai"' "$t/laporan")" 1
sed -n 2p "$t/laporan" >"$t/hasil.json"
if [ "${1:-}" = --tulis ]; then cp "$t/hasil.json" "$sini/contoh-penjaga.json"; fi
diff "$sini/contoh-penjaga.json" "$t/hasil.json"
sama "$(grep -c '^192\.168\.1\.' "$t/ping")" 256 # 254 alamat, dan router-nya dua kali diukur

# ping tidak bisa dipakai: tidak tahu, bukan mati
echo 'exit 2' | tiru ping
jaga '200 {"cek":["192.168.1.50"]}' '204 '
sama "$(laporan_ke 2)" '"cek":{"hidup":[],"mati":[]},"internet":{"router":null,"luar":null}}'

# bukan root: perintah yang sama diulang lewat sudo
tiru id <<'X'
echo 1000
X
tiru sudo <<'X'
echo "sudo $*"
X
[ "$(PATH=$t/bin:$PATH PANTAUIT_AKAR=$t ${TES_SH:-sh} "$sini/pantauit-agent.sh" install --server https://a.b --kode K)" = \
    "sudo sh $sini/pantauit-agent.sh install --server https://a.b --kode K" ]

wait "$bsd"
echo "Lulus"
