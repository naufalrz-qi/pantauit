#!/bin/sh
# Agent Arunika Netra untuk Linux, macOS, dan BSD (FR-17). Butuh sh, awk, sed, dan curl; tidak ada yang di-compile.
# Isi laporannya sama dengan agent Windows (shared/src/lib.rs). Yang tidak terbaca dikirim kosong.
set -u
umask 077
export LC_ALL=C

VERSI=1.3.0
AKAR=${PANTAUIT_AKAR:-} # hanya untuk tes.sh: folder berisi /proc, /sys, dan /etc tiruan
[ -n "$AKAR" ] || PATH=/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin:/usr/pkg/sbin:/usr/pkg/bin
OS=$(uname -s)
DMI=$AKAR/sys/class/dmi/id
PROGRAM=/usr/local/bin/pantauit-agent
CONF=$AKAR/etc/pantauit/agent.conf # dibaca curl (-K): alamat lapor dan header token, supaya token tidak tampak di `ps`
PUTUS=${CONF%/*}/putus # internet yang sedang putus (FR-26), supaya tidak hilang jika perangkat ini direstart
LOG=/var/log/pantauit-agent.log # hanya macOS dan cron; di systemd: journalctl -u pantauit-agent
PIDFILE=$AKAR/var/run/pantauit-agent.pid
UNIT=/etc/systemd/system/pantauit-agent.service
PLIST=/Library/LaunchDaemons/id.pantauit.agent.plist
CARA_PAKAI="Pakai (sebagai root):
  sh pantauit-agent.sh install --server https://it.domainmu.com --kode KODECABANG
  pantauit-agent uninstall
Untuk memeriksa masalah:
  pantauit-agent cek        tampilkan data perangkat ini tanpa mengirimnya
  pantauit-agent jalankan   melapor di terminal ini, berhenti dengan Ctrl+C"

gagal() {
    printf '%s\n' "$1" >&2
    exit 1
}

ada() { command -v "$1" >/dev/null 2>&1; }

# Program yang macet tidak boleh menahan laporan. macOS tidak punya `timeout`.
batas() { if ada timeout; then timeout 20 "$@"; else "$@"; fi; }

# Pesan yang sama berturut-turut ditulis sekali, jadi log tidak membengkak saat server lama tidak terjangkau.
pesan_lalu=
catat() {
    [ "$1" != "$pesan_lalu" ] || return 0
    pesan_lalu=$1
    printf '%s %s\n' "$(date '+%Y-%m-%d %H:%M:%S')" "$1"
}

# ---------- JSON ----------

# Teks → "teks": ASCII saja, spasi dirapikan, maksimal 100 karakter. Kosong → null.
js() {
    t=$(printf '%s' "$1" | tr '\t\r\n' '   ' | tr -cd ' -~' | sed 's/  */ /g; s/^ //; s/ $//' | cut -c1-100 | sed 's/[\\"]/\\&/g')
    if [ -n "$t" ]; then printf '"%s"' "$t"; else printf null; fi
}

# Angka bulat → angka, selain itu null.
angka() { case $1 in '' | *[!0-9]*) printf null ;; *) printf '%s' "$1" ;; esac; }

# Baris-baris berisi JSON → [a,b,c], paling banyak $1.
larik() { awk -v maks="$1" 'NF && n < maks { s = s (n++ ? "," : "") $0 } END { printf "[%s]", s }'; }

# ---------- Identitas ----------

# Isian pabrik di BIOS. Namanya mengikuti /sys/class/dmi/id di Linux.
dmi_mentah() {
    case $OS:$1 in
        Linux:*) cat "$DMI/$1" ;;
        FreeBSD:* | DragonFly:*)
            kenv -q "smbios.$(echo "$1" | sed 's/^sys_vendor/system.maker/; s/^product_name/system.product/; s/^product_/system./; s/^board_vendor/planar.maker/; s/^board_name/planar.product/; s/^bios_date/bios.reldate/; s/_/./')"
            ;;
        OpenBSD:sys_vendor) sysctl -n hw.vendor ;;
        OpenBSD:product_name) sysctl -n hw.product ;;
        OpenBSD:product_version) sysctl -n hw.version ;;
        OpenBSD:product_serial) sysctl -n hw.serialno ;;
        NetBSD:*) sysctl -n "machdep.dmi.$(echo "$1" | sed 's/^sys_/system-/; s/^product_name/system-product/; s/^product_/system-/; s/^board_name/board-product/; s/_/-/')" ;;
    esac 2>/dev/null
}

# Isian bawaan PC rakitan dianggap kosong, sama dengan `teks` di agent Windows.
dmi() {
    v=$(dmi_mentah "$1" | tr -s ' ' | sed 's/^ //; s/ $//')
    case $(printf '%s' "$v" | tr '[:lower:]' '[:upper:]') in
        'TO BE FILLED BY O.E.M.' | 'DEFAULT STRING' | 'SYSTEM MANUFACTURER' | 'SYSTEM PRODUCT NAME' | 'SYSTEM VERSION' | \
            'SYSTEM SERIAL NUMBER' | 'NOT APPLICABLE' | 'NOT SPECIFIED' | NONE | O.E.M.) ;;
        *) printf '%s' "$v" ;;
    esac
}

pohon() { tr -d '\0' 2>/dev/null <"$AKAR/proc/device-tree/$1"; } # papan ARM seperti Raspberry Pi

# Container dan jail melihat nomor seri mesin induknya. Kalau dikirim, keduanya jadi satu aset dan disk-nya tercatat dua kali.
wadah() {
    tr '\0' '\n' 2>/dev/null <"$AKAR/proc/1/environ" | grep -q '^container=' || [ "$(sysctl -n security.jail.jailed 2>/dev/null)" = 1 ]
}

seri() {
    case $OS in
        Darwin) ioreg -rd1 -c IOPlatformExpertDevice | awk -F'"' '/IOPlatformSerialNumber/ { print $4 }' ;;
        *)
            if wadah; then return; fi
            s=$(dmi product_serial)
            [ -n "$s" ] || s=$(pohon serial-number)
            printf '%s' "$s"
            ;;
    esac
}

nama_os() {
    case $OS in
        Linux)
            n=$(sed -n 's/^PRETTY_NAME=//p' "$AKAR/etc/os-release" 2>/dev/null | tr -d "\"'")
            printf '%s' "${n:-Linux $(uname -r)}"
            ;;
        Darwin) printf 'macOS %s' "$(sw_vers -productVersion)" ;;
        *) uname -sr ;;
    esac
}

HOST=$(uname -n | cut -c1-63)
identitas() { printf '"hostname":%s,"nomor_seri":%s,"os":%s,"versi_agent":"%s"' "$(js "$HOST")" "$(js "$(seri)")" "$(js "$(nama_os)")" "$VERSI"; }

# ---------- Kondisi, dibaca tiap laporan ----------

ip_lokal() {
    if [ "$OS" = Linux ] && ada ip; then
        ip -4 -o addr show 2>/dev/null | awk '$2 !~ /^(lo$|docker|br-|veth|virbr|cni|flannel)/ { sub(/\/.*/, "", $4); print $4 }'
    else
        ifconfig 2>/dev/null | awk '$1 == "inet" { sub(/^addr:/, "", $2); print $2 }'
    fi | awk '/^[0-9]+\.[0-9]+\.[0-9]+\.[0-9]+$/ && !/^(127\.|169\.254\.|0\.0\.0\.0)/ && !ada[$0]++ { print "\"" $0 "\"" }' | larik 16
}

uptime_detik() {
    if [ -r "$AKAR/proc/uptime" ]; then
        cut -d. -f1 "$AKAR/proc/uptime"
    else # umur proses pertama: [[hari-]jam:]menit:detik
        ps -o etime= -p 1 2>/dev/null | awk -F'[-:]' '{ for (i = 1; i <= NF; i++) d = d * (i < NF - 1 ? 24 : 60) + $i; print d }'
    fi
}

# BSD: hitungan per keadaan CPU, idle selalu yang terakhir. Disusun seperti baris "cpu" di /proc/stat.
cpu_mentah() {
    grep '^cpu ' "$AKAR/proc/stat" 2>/dev/null ||
        sysctl -n kern.cp_time 2>/dev/null | tr -cs '0-9' ' ' | awk 'NF > 3 { for (i = 1; i < NF; i++) t += $i; printf "cpu %.0f 0 0 %.0f\n", t, $NF }'
}

# Rata-rata di antara dua bacaan cpu_mentah. macOS: bacaan sesaat.
cpu_persen() {
    if [ "$OS" = Darwin ]; then
        top -l 2 -n 0 -s 1 | awk '/^CPU usage/ { for (i = 2; i <= NF; i++) if ($i ~ /^idle/) d = $(i - 1) + 0 } END { printf "%d", 100 - d + 0.5 }'
    else
        printf '%s\n%s\n' "$1" "$2" | awk '
            { t = 0; for (i = 2; i <= 9; i++) t += $i; d = $5 + $6 }
            NR == 2 && t > t0 { p = 100 * (1 - (d - d0) / (t - t0)) + 0.5; if (p < 0) p = 0; if (p > 100) p = 100; printf "%d", p }
            { t0 = t; d0 = d }'
    fi
}

# → "persen total_mb"
ram() {
    case $OS in
        Linux)
            awk '/^MemTotal:/ { t = $2 } /^MemAvailable:/ { a = $2; ada = 1 } /^(MemFree|Buffers|Cached):/ { f += $2 }
                END { if (!ada) a = f; if (t > 0) printf "%d %d", (t - a) * 100 / t, t / 1024 }' "$AKAR/proc/meminfo"
            ;;
        Darwin)
            { sysctl -n hw.memsize; vm_stat; } | awk '
                NR == 1 { t = $1 }
                /page size of/ { for (i = 1; i < NF; i++) if ($i == "of") h = $(i + 1) }
                /^Pages (active|wired down|occupied by compressor):/ { p += $NF }
                END { if (t > 0) printf "%d %d", p * h * 100 / t, t / 1048576 }'
            ;;
        *BSD | DragonFly) # cache ZFS dihitung sebagai ruang kosong karena bisa dilepas kapan saja
            { sysctl -n hw.physmem; sysctl -n kstat.zfs.misc.arcstats.size 2>/dev/null || echo 0; vmstat -s; } | awk '
                NR == 1 { t = $1 }
                NR == 2 { a = $1 }
                /bytes per page/ { h = $1 }
                /pages (free|inactive|in the laundry queue)$/ { f += $1 }
                END { a += f * h; if (a > t) a = t; if (t > 0 && h > 0) printf "%d %d", (t - a) * 100 / t, t / 1048576 }'
            ;;
    esac
}

# Tempat penyimpanan lokal. Yang ditanya ke df hanya yang terpilih, supaya NFS yang mati tidak membuat agent macet.
# ponytail: macOS hanya "/", karena volume bawaannya berbagi ruang yang sama; tambahkan /Volumes jika ada disk internal kedua.
drive() {
    tempat=/
    if [ -r "$AKAR/proc/mounts" ]; then
        tempat=$(awk '$2 !~ /^[A-Za-z0-9\/._@:+-]+$/ || length($2) > 100 || $2 ~ /^\/(media|run\/media)\// { next }
            $2 == "/" || $3 ~ /^(ext[234]|xfs|btrfs|zfs|f2fs|jfs|bcachefs|ntfs3?|fuseblk)$/ { print $2 }' "$AKAR/proc/mounts")
    elif [ "$OS" != Darwin ]; then
        # FreeBSD: "tank on /mnt/tank (zfs, local)". OpenBSD dan NetBSD: "/dev/sd0a on / type ffs (local)"
        tempat=$(mount | awk '$3 ~ /^[A-Za-z0-9\/._@:+-]+$/ && length($3) <= 100 && $3 !~ /^\/media\// && /[(, ]local[,)]/ && /[( ](ufs|zfs|ffs|hammer2?)[, ]/ { print $3 }')
    fi
    # shellcheck disable=SC2086  # memang dipecah per tempat; karakternya sudah disaring di atas
    df -kP ${tempat:-/} 2>/dev/null | awk 'NR > 1 && NF == 6 && $2 > 0 {
        asal = $1
        if (asal !~ /^\/dev\//) sub(/\/.*/, "", asal) # ZFS: semua dataset memakai ruang pool yang sama
        if (ada[asal]++) next                         # bind mount dan subvolume btrfs
        # df hanya melihat satu dataset, jadi pool yang penuh tampak lega
        if (asal ~ /^[A-Za-z0-9_.:-]+$/ && ("zfs list -Hp -o used,avail " asal " 2>/dev/null" | getline z) > 0) {
            split(z, u, "\t"); $2 = (u[1] + u[2]) / 1024; $4 = u[2] / 1024
        }
        s = int($4 * 100 / $2); if (s < 0) s = 0; if (s > 100) s = 100
        printf "{\"huruf\":\"%s\",\"total_gb\":%d,\"sisa_persen\":%d}\n", $6, $2 / 1048576, s
    }' | larik 26
}

# ---------- Disk dan spesifikasi, dibaca sekali per jam ----------

# Isi `smartctl -H -A` → "kesehatan suhu aus", "-" = tidak diketahui
smart() {
    awk 'BEGIN { k = "tidak_diketahui"; t = a = "-" }
        /self-assessment test result:|^SMART Health Status:/ { k = /PASSED|OK/ ? "sehat" : "peringatan" }
        ($1 == 194 || $1 == 190) && $10 ~ /^[0-9]+$/ { t = $10 }
        /^Temperature:/ { t = $2 }
        /^Current Drive Temperature:/ { t = $4 }
        /^Percentage Used:/ { a = $3 + 0 }
        END { print k, t, a }'
}

baris_disk() { # model jenis kesehatan suhu aus gb [nomor seri]
    if wadah; then no=; else no=${7:-}; fi
    printf '{"model":%s,"jenis":"%s","kesehatan":"%s","suhu_c":%s,"aus_persen":%s,"total_gb":%s,"nomor_seri":%s}\n' \
        "$(js "${1:-Tanpa nama}")" "$2" "$3" "$(angka "$4")" "$(angka "$5")" "$(angka "$6")" "$(js "$no")"
}

seri_disk_linux() { # /sys/block/sda. SATA dan SAS: halaman SCSI 0x80, isinya mulai byte kelima.
    case ${1##*/} in mmcblk*) return ;; esac # eMMC dan kartu SD bukan komponen yang dicatat
    cat "$1/device/serial" 2>/dev/null || tail -c +5 "$1/device/vpd_pg80" 2>/dev/null
}

disk_linux() {
    for d in "$AKAR"/sys/block/*; do
        [ -e "$d/device" ] || continue # loop, dm, md, zram
        b=${d##*/}
        case $b in sr* | fd* | nbd* | mmcblk*boot* | mmcblk*rpmb) continue ;; esac
        case $(readlink -f "$d") in */usb*) continue ;; esac # EC-25
        [ "$(cat "$d/removable" 2>/dev/null)" != 1 ] || continue
        sektor=$(cat "$d/size" 2>/dev/null)
        [ "${sektor:-0}" -gt 0 ] || continue
        model=$(cat "$d/device/model" 2>/dev/null || cat "$d/device/name" 2>/dev/null)
        case $b:$model:$(cat "$d/queue/rotational" 2>/dev/null) in
            vd* | xvd* | mmcblk* | *QEMU* | *VBOX* | *Virtual*) jenis=lain ;;
            nvme* | *:0) jenis=ssd ;;
            *:1) jenis=hdd ;;
            *) jenis=lain ;;
        esac
        # -n standby: hardisk yang sedang tidur tidak dibangunkan
        # shellcheck disable=SC2046
        set -- $(if ada smartctl; then batas smartctl -n standby -H -A "/dev/$b" 2>/dev/null; fi | smart)
        suhu=$2
        for h in "$d"/device/hwmon*/temp1_input "$d"/device/hwmon/hwmon*/temp1_input; do
            [ "$suhu" != - ] || [ ! -r "$h" ] || suhu=$(($(cat "$h") / 1000))
        done
        baris_disk "${model:-$b}" "$jenis" "$1" "$suhu" "$3" $((sektor / 1953125)) "$(seri_disk_linux "$d" | tr -d '\0')" # sektor 512 byte → GB desimal
    done
}

nilai() { printf '%s\n' "$info" | sed -n "s/^ *$1: *//p" | head -n 1; } # dari baris "nama: nilai"

disk_macos() {
    diskutil list internal physical | awk '/^\/dev\// { print $1 }' | while read -r d; do
        info=$(diskutil info "$d")
        case $(nilai 'Solid State') in Yes) jenis=ssd ;; No) jenis=hdd ;; *) jenis=lain ;; esac
        case $(nilai 'SMART Status') in Verified) sehat=sehat ;; Failing) sehat=peringatan ;; *) sehat=tidak_diketahui ;; esac
        byte=$(nilai 'Disk Size' | sed -n 's/.*(\([0-9]*\) Bytes).*/\1/p')
        baris_disk "$(nilai 'Device \/ Media Name')" "$jenis" "$sehat" - - $((${byte:-0} / 1000000000))
    done
}

# BSD: daftar disk dari smartmontools (bawaan TrueNAS, pfSense, dan OPNsense). Tanpa itu kosong.
disk_bsd() {
    ada smartctl || return
    batas smartctl --scan 2>/dev/null | while read -r d _ t _; do # "/dev/ada0 -d atacam # ..."
        case $t in *usb*) continue ;; esac # EC-25
        info=$(batas smartctl -i -d "$t" "$d" 2>/dev/null </dev/null)
        case $t:$(nilai 'Rotation Rate') in
            nvme:* | *:Solid*) jenis=ssd ;;
            *:[0-9]*) jenis=hdd ;;
            scsi:) continue ;; # flashdisk
            *) jenis=lain ;;
        esac
        model=$(nilai 'Device Model')$(nilai 'Model Number')$(nilai Product) # ATA, NVMe, atau SCSI; hanya satu yang ada
        gb=$(printf '%s\n' "$info" | awk -F': *' '/^(User Capacity|Total NVM Capacity|Namespace 1 Size\/Capacity):/ { gsub(/,/, "", $2); printf "%d", $2 / 1e9; exit }')
        # shellcheck disable=SC2046
        set -- $(batas smartctl -n standby -H -A -d "$t" "$d" 2>/dev/null </dev/null | smart)
        baris_disk "$model" "$jenis" "$1" "$2" "$3" "$gb" "$(nilai 'Serial [Nn]umber')"
    done
}

disk() {
    case $OS in
        Linux) disk_linux ;;
        Darwin) disk_macos ;;
        *BSD | DragonFly) disk_bsd ;;
    esac | larik 16
}

# Isi `dmidecode -t 17` → satu JSON per keping. Namanya sama dengan `nama_ram` di agent Windows: pabrikan yang tidak
# dikenal BIOS ("Unknown", atau kode seperti "04CD") tidak ditulis.
keping_ram() {
    awk 'function isi(s) {
            sub(/^[^:]*: */, "", s); gsub(/["\\]|[^ -~]/, "", s); gsub(/  +/, " ", s); sub(/ $/, "", s)
            return toupper(s) ~ /^(UNKNOWN|NOT SPECIFIED|NONE|DEFAULT STRING|TO BE FILLED BY O\.E\.M\.)$/ ? "" : s
        }
        function teks(s) { return s == "" ? "null" : "\"" substr(s, 1, 100) "\"" }
        function cetak() {
            if (p ~ /[0-9]/ && p ~ /^[0-9A-Fa-fx]+$/) p = ""
            if (mb > 0) printf "{\"kapasitas_mb\":%d,\"kecepatan_mhz\":%s,\"nama\":%s,\"nomor_seri\":%s}\n", mb, (k ? k : (v ? v : "null")), teks(p (p != "" && b != "" ? " " : "") b), teks(s)
            mb = k = v = 0; p = b = s = ""
        }
        /^Memory Device/ { cetak() }
        /^[ \t]+Manufacturer:/ { p = isi($0) }
        /^[ \t]+Part Number:/ { b = isi($0) }
        /^[ \t]+Serial Number:/ { s = isi($0) }
        /^[ \t]+Size: [0-9]/ { mb = $2 * ($3 == "TB" ? 1048576 : ($3 == "GB" ? 1024 : 1)) }
        /^[ \t]+Speed: [0-9]/ { v = $2 }
        /^[ \t]+Configured (Memory|Clock) Speed: [0-9]/ { k = $4 }
        END { cetak() }'
}

# FR-18. Dijalankan sebagai root, jadi hanya dari folder yang tidak bisa ditimpa pengguna biasa.
rustdesk() {
    for r in rustdesk /Applications/RustDesk.app/Contents/MacOS/RustDesk; do
        ada "$r" || continue
        batas "$r" --get-id 2>/dev/null | tail -n 1 | tr -d ' \r' | grep -E '^[A-Za-z0-9_-]{6,32}$'
        return
    done
}

spek_dmi() {
    pabrikan=$(dmi sys_vendor)
    model=$(dmi product_name)
    case $pabrikan in
        # Lenovo menaruh nama jual di product_version
        LENOVO* | Lenovo*) v=$(dmi product_version) && [ -n "$v" ] && model=$v ;;
        # PC rakitan: isinya nama motherboard. Papan ARM: model ada di device tree.
        '') model=$(pohon model) ;;
    esac
    bios=$(dmi bios_version)
    tgl=$(dmi bios_date | sed -n 's#^\(..\)/\(..\)/\(....\)$#\3-\1-\2#p')
    ram=$(if ada dmidecode; then batas dmidecode -t 17 2>/dev/null; fi | keping_ram | larik 16)
}

spek_linux() {
    spek_dmi
    cpu=$(awk -F': *' '/^model name/ { print $2; exit }' "$AKAR/proc/cpuinfo")
    [ -n "$cpu" ] || ! ada lscpu || cpu=$(lscpu | sed -n 's/^Model name: *//p' | head -n 1)
    core=$(awk '/^physical id/ { p = $NF } /^core id/ { c[p "," $NF] } END { n = 0; for (i in c) n++; if (n) print n }' "$AKAR/proc/cpuinfo")
    thread=$(grep -c '^processor' "$AKAR/proc/cpuinfo")
    gpu=$(if ada lspci; then batas lspci 2>/dev/null; fi | sed -n 's/^[^ ]* \(VGA compatible\|3D\|Display\) controller: //p' | sed 's/ (rev .*)$//' |
        while IFS= read -r g; do js "$g"; echo; done | larik 4)
    nic=$(for n in "$AKAR"/sys/class/net/*; do
        [ -e "$n/device" ] || continue # hanya kartu fisik
        mac=$(tr 'a-f:' 'A-F-' 2>/dev/null <"$n/address")
        case $mac in ??-??-??-??-??-??) ;; *) continue ;; esac
        driver=$(readlink "$n/device/driver")
        printf '{"nama":%s,"mac":"%s"}\n' "$(js "${n##*/}${driver:+ (${driver##*/})}")" "$mac"
    done | larik 8)
}

spek_macos() {
    pabrikan=Apple
    model=$(sysctl -n hw.model)
    bios= tgl=
    cpu=$(sysctl -n machdep.cpu.brand_string)
    core=$(sysctl -n hw.physicalcpu)
    thread=$(sysctl -n hw.logicalcpu)
    ram="[{\"kapasitas_mb\":$(($(sysctl -n hw.memsize) / 1048576)),\"kecepatan_mhz\":null}]"
    gpu=$(system_profiler SPDisplaysDataType | sed -n 's/^ *Chipset Model: //p' | while IFS= read -r g; do js "$g"; echo; done | larik 4)
    nic=$(networksetup -listallhardwareports | awk '
        /^Hardware Port: / { sub(/^Hardware Port: /, ""); n = $0 }
        /^Ethernet Address: ..:..:..:..:..:..$/ { m = toupper($3); gsub(/:/, "-", m); gsub(/["\\]/, "", n); if (!/Thunderbolt/ && n !~ /Thunderbolt/) printf "{\"nama\":\"%s\",\"mac\":\"%s\"}\n", n, m }' | larik 8)
}

spek_bsd() {
    spek_dmi
    cpu=$(sysctl -n hw.model)
    core=$(sysctl -n kern.smp.cores 2>/dev/null)
    thread=$(sysctl -n hw.ncpu)
    nic=$(ifconfig -a 2>/dev/null | awk '
        /^[a-z]/ { n = $1; sub(/:$/, "", n) }
        $1 ~ /^(ether|lladdr|address:)$/ && $2 ~ /^..:..:..:..:..:..$/ && n ~ /^[a-z0-9]+$/ && !ada[$2]++ {
            if (n ~ /^(bridge|tap|tun|epair|vnet|vether|vlan|lagg|trunk|veb|vport|wg|ue)[0-9]/) next
            m = toupper($2); gsub(/:/, "-", m); printf "{\"nama\":\"%s\",\"mac\":\"%s\"}\n", n, m }' | larik 8)
}

spek() {
    pabrikan= model= bios= tgl= cpu= core= thread= ram='[]' gpu='[]' nic='[]'
    case $OS in
        Linux) spek_linux ;;
        Darwin) spek_macos ;;
        *BSD | DragonFly) spek_bsd ;;
    esac
    printf '{"pabrikan":%s,"model":%s,"motherboard":%s,"bios":%s,"cpu":%s,"cpu_core":%s,"cpu_thread":%s,"ram":%s,"gpu":%s,"os_build":%s,"nic":%s,"rustdesk":%s}' \
        "$(js "$pabrikan")" "$(js "$model")" "$(js "$(dmi board_vendor) $(dmi board_name)")" "$(js "$bios${tgl:+, $tgl}")" \
        "$(js "$cpu")" "$(angka "$core")" "$(angka "$thread")" "$ram" "$gpu" "$(js "$(uname -m), kernel $(uname -r)")" "$nic" "$(js "$(rustdesk)")"
}

# ---------- Penjaga cabang (FR-19) ----------

# Teks → alamat jaringan lokal, satu per baris, paling banyak 100. Yang lain dibuang, apa pun yang dikirim server (BR-23).
# Angka berawalan nol ditolak: 010.0.0.1 dibaca ping sebagai oktal, jadi alamat internet.
ip_lokal_saja() {
    tr -c '0-9.' '\n' | awk -F. 'NF == 4 && n < 100 {
        for (i = 1; i <= 4; i++) if ($i !~ /^(0|[1-9][0-9]?[0-9]?)$/ || $i + 0 > 255) next
        if ($1 == 10 || ($1 == 172 && $2 >= 16 && $2 <= 31) || ($1 == 192 && $2 == 168)) { n++; print }
    }'
}

# Selesai paling lama 3 detik, atau $2. Di Linux ping diulang tiap detik sampai ada satu balasan.
menjawab() {
    case $OS in
        Darwin | FreeBSD | DragonFly) ping -q -o -c "${2:-3}" -t "${2:-3}" "$1" ;;
        *) ping -q -c 1 -w "${2:-3}" "$1" ;; # Linux, busybox, OpenBSD, NetBSD
    esac >/dev/null 2>&1
}

# Alamat → {"hidup":[...],"mati":[...]}. Semuanya di-ping bersamaan.
# Komputer sendiri di-ping dulu: ping yang tidak ada atau tidak diizinkan berarti tidak tahu, bukan semuanya mati.
cek_jaringan() {
    if [ -n "$1" ] && menjawab 127.0.0.1; then
        for ip in $1; do
            { if menjawab "$ip"; then echo "hidup $ip"; else echo "mati $ip"; fi; } &
        done
    fi | sort | awk '{ s[$1] = s[$1] (s[$1] == "" ? "" : ",") "\"" $2 "\"" }
        END { printf "{\"hidup\":[%s],\"mati\":[%s]}", s["hidup"], s["mati"] }'
}

# ---------- Penjaga cabang: router dan internet (FR-26) ----------

# Server DNS umum milik dua perusahaan. 1.0.0.1, bukan 1.1.1.1, karena alamat itu sering dipakai sendiri oleh router lama.
LUAR='8.8.8.8 1.0.0.1'
router=        # yang terakhir diketahui: rutenya bisa hilang begitu kabelnya lepas
router_pernah= # yang belum pernah menjawab ping sejak agent menyala dianggap memblokir ping, bukan mati
luar_pernah=
diam=    # ukuran barusan tidak dijawab internet: "waktu router_menjawab"
putus=   # putus yang masih berlangsung, isinya sama
selesai= # baris "mulai selesai router_menjawab" yang belum diterima server

# Mengisi $sendiri dan $gerbang: alamat di jaringan yang menuju internet, dan router-nya. Kosong = tidak ada, atau bukan alamat lokal.
jalur() {
    if [ "$OS" = Linux ]; then
        rute=$(ip -4 route get 8.8.8.8 2>/dev/null)
    else
        rute=$(route -n get 8.8.8.8 2>/dev/null | awk '$1 == "gateway:" { v = $2 } $1 == "interface:" { i = $2 } END { print "- via", v, "dev", i }')
        rute="$rute src $(ifconfig "${rute##* }" 2>/dev/null | awk '$1 == "inet" { print $2; exit }')"
    fi
    sendiri=$(printf '%s\n' "$rute" | sed -n 's/.* src \([0-9.]*\).*/\1/p' | ip_lokal_saja)
    gerbang=$(printf '%s\n' "$rute" | sed -n 's/.* via \([0-9.]*\).*/\1/p' | ip_lokal_saja)
}

# Alamat → "alamat kirim terima ms" dari 5 ping. Tanpa ringkasan (misalnya "Network is unreachable") = tidak ada yang sampai.
ukur() {
    case $OS in
        Darwin | FreeBSD | DragonFly) ping -q -c 5 -t 8 "$1" ;;
        *) ping -q -c 5 -w 8 "$1" ;;
    esac 2>/dev/null | awk -v ip="$1" '
        /packets transmitted/ { k = $1; t = $4 }
        /min\/avg\/max/ { sub(/.*= */, ""); split($0, m, "/") }
        END { if (!k) k = 5; if (t > k) t = k; print ip, k, t + 0, (t > 0 ? int(m[2] + 0.5) : "null") }'
}

# Mengisi $internet (JSON) dan $diam. Aturannya sama dengan `Koneksi` di agent Windows (agent/src/jaringan.rs).
ukur_internet() {
    internet='{"router":null,"luar":null}' diam=
    menjawab 127.0.0.1 || return 0 # ping tidak bisa dipakai di perangkat ini
    jalur
    [ -z "$gerbang" ] || [ "$gerbang" = "$router" ] || { router=$gerbang && router_pernah=; }
    # Tujuan yang diam sama sekali tidak dihitung sebagai paket hilang: bisa jadi hanya server itu yang bermasalah.
    # shellcheck disable=SC2046
    set -- $(for ip in $router $LUAR; do ukur "$ip" & done | awk -v router="$router" '
        function ping(k, t, ms) { return sprintf("{\"kirim\":%d,\"terima\":%d,\"ms\":%s}", k, t, ms) }
        $1 == router { r = ping($2, $3, $4); rt = $3; next }
        $3 > 0 { k += $2; t += $3; if (ms == "" || $4 < ms) ms = $4; next }
        { kosong = ping($2, 0, "null") }
        END { print (r ? r : "null"), (t ? ping(k, t, ms) : kosong), rt + 0, t + 0 }')
    kini=$(date +%s)
    [ "$3" = 0 ] || router_pernah=1
    if [ -z "$router_pernah" ]; then hidup=null; elif [ "$3" = 0 ]; then hidup=false; else hidup=true; fi
    [ -n "$router_pernah" ] || set -- null "$2" 0 "$4"
    if [ "$4" != 0 ]; then
        luar_pernah=1
        tutup "$kini"
    elif [ -n "$luar_pernah" ]; then
        diam="$kini $hidup"
    else
        set -- "$1" null
    fi
    # waktunya "sekian detik yang lalu", karena jam perangkat ini boleh salah (EC-06)
    internet="{\"router\":$1,\"luar\":$2,\"putus\":$(printf '%s\n' "$selesai" | awk -v kini="$kini" '
        function lalu(w, maks) { w = kini - w; return w < 0 ? 0 : (w > maks ? maks : w) }
        NF == 3 { m = lalu($1, 31622400); printf "{\"mulai\":%d,\"selesai\":%d,\"router\":%s}\n", m, lalu($2, m), $3 }' | larik 100)}"
}

tutup() { # waktu tersambung lagi
    [ -n "$putus" ] || return 0
    catat "Internet tersambung lagi"
    selesai=$(printf '%s\n%s\n' "$selesai" "${putus% *} $1 ${putus#* }" | tail -n 100)
    putus=
    rm -f "$PUTUS"
}

# Setelah laporan dikirim. $1 = kode HTTP balasannya, 000 = server tidak bisa dihubungi.
terkirim() {
    case $1 in 2??) selesai= ;; esac
    if [ "$1" != 000 ]; then
        tutup "$(date +%s)"
    elif [ -z "$putus" ] && [ -n "$diam" ]; then
        # laporan gagal padahal ping dijawab = server-nya yang bermasalah, bukan internet cabang ini
        catat "Internet putus"
        putus=$diam
        echo "$putus" >"$PUTUS"
    fi
}

# ---------- Penjaga cabang: mencari perangkat (FR-27) ----------

# Untuk menebak jenisnya: halaman web (80), printer (515, 631, 9100), CCTV (554, 34567, 37777), dan MikroTik (8291).
# Tidak ada yang dikirim ke port itu, karena printer mencetak apa pun yang masuk ke 9100.
PORT='80 515 554 631 8291 9100 34567 37777'

# → baris "alamat MAC" di jaringan $1. macOS menulis MAC tanpa nol di depan, dan BSD menaruh alamatnya di dalam kurung.
tabel_arp() {
    if [ -r "$AKAR/proc/net/arp" ]; then awk '$3 != "0x0"' "$AKAR/proc/net/arp"; else arp -an 2>/dev/null; fi | awk -v awal="$1." '{
        ip = mac = ""
        for (i = 1; i <= NF; i++) {
            gsub(/[()]/, "", $i)
            if (index($i, awal) == 1 && $i !~ /[^0-9.]/) ip = $i
            if ($i !~ /[^0-9a-fA-F:]/ && split($i, b, ":") == 6)
                for (n = 1; n <= 6; n++) mac = mac (n > 1 ? "-" : "") (length(b[n]) < 2 ? "0" : "") toupper(b[n])
        }
        if (ip != "" && length(mac) == 17 && mac !~ /^(00-00-00-00-00-00|FF-FF-FF-FF-FF-FF)$/ && !ada[ip]++) print ip, mac }'
}

# Judul halaman web perangkat, yang sering berisi merek dan tipenya.
judul() {
    curl -q -s -f -m 3 --noproxy '*' "http://$1/" 2>/dev/null </dev/null | tr -d '\0' | awk '
        { s = s " " $0; if (length(s) > 16384) exit }
        END {
            k = tolower(s); a = index(k, "<title"); if (!a) exit
            s = substr(s, a); k = substr(k, a); a = index(k, ">"); z = index(k, "</title")
            if (a && z > a) print substr(s, a + 1, z - a - 1)
        }'
}

alat() { # alamat, MAC → JSON
    port=$(for p in $PORT; do
        [ -z "$(curl -q -s -m 1 --noproxy '*' -o /dev/null -w '%{remote_ip}' "telnet://$1:$p" 2>/dev/null </dev/null)" ] || echo "$p"
    done | larik 8)
    case $port in '[80]' | '[80,'*) nama=$(judul "$1") ;; *) nama= ;; esac
    printf '{"ip":"%s","mac":"%s","port":%s,"nama":%s}\n' "$1" "$2" "$port" "$(js "$nama")"
}

# → JSON, atau kosong jika tidak tersambung ke jaringan lokal. Alamat dan port-nya ditentukan di sini, bukan oleh server (BR-23).
# ponytail: hanya x.y.z.1 sampai .254 di sekitar perangkat ini; jaringan yang lebih besar atau VLAN lain tidak ikut.
pindai() {
    jalur
    lan=$(ip -4 -o addr show dev br-lan 2>/dev/null | awk '{ sub(/\/.*/, "", $4); print $4; exit }' | ip_lokal_saja)
    [ -z "$lan" ] || { sendiri=$lan && gerbang=; } # OpenWrt: router-nya perangkat ini sendiri
    [ -n "$sendiri" ] || return 0
    # ping hanya memancing ARP, yang dijawab semua perangkat, juga yang mengabaikan ping
    n=0
    while [ "$n" -lt 254 ]; do
        n=$((n + 1))
        menjawab "${sendiri%.*}.$n" 1 &
        [ $((n % 64)) != 0 ] || wait
    done
    wait
    sleep 8 # Linux baru menghapus perangkat yang sudah pergi setelah 8 detik tidak dijawab
    temuan=$(tabel_arp "${sendiri%.*}" | while read -r ip mac; do
        [ "$ip" != "$sendiri" ] || continue
        alat "$ip" "$mac" &
        n=$((n + 1))
        [ $((n % 32)) != 0 ] || wait
    done | sort | larik 254)
    printf '{"jaringan":"%s.0","router":%s,"alat":%s}' "${sendiri%.*}" "$(js "$gerbang")" "$temuan"
}

# ---------- Bicara dengan server ----------

laporan() { # cpu_mentah lama, cpu_mentah baru, JSON disk, JSON spek, alamat yang dijaga, isian tambahan dari penjaga cabang
    persen=$(cpu_persen "$1" "$2")
    r=$(ram)
    printf '{%s,"ip_lokal":%s,"uptime_detik":%s,"cpu_persen":%s,"ram_persen":%s,"ram_total_mb":%s,"drive":%s,"disk":%s,"spek":%s,"cek":%s%s}' \
        "$(identitas)" "$(ip_lokal)" "$(angka "$(uptime_detik)")" "$(angka "$persen")" "$(angka "${r% *}")" "$(angka "${r#* }")" "$(drive)" "$3" "$4" "$(cek_jaringan "$5")" "$6"
}

# Isi dari stdin. Baris terakhir hasilnya kode HTTP. -q: ~/.curlrc milik root tidak ikut dipakai.
post() { curl -q -sS -m 30 -A "pantauit-agent/$VERSI" -H 'Content-Type: application/json' --data-binary @- -w '\n%{http_code}' "$@" 2>&1; }

# AC-12.2 dan AC-12.4: melapor tiap 50-70 detik, atau 15 menit jika token mati. Laporan yang gagal dibuang.
# Penjaga yang internetnya putus mencoba tiap 20 detik, supaya selesainya tercatat lebih tepat.
jalankan() {
    [ -r "$CONF" ] || gagal "$CONF tidak bisa dibaca. Jalankan sebagai root, dan pasang agent dulu."
    # cron memanggil ini tiap menit, supaya agent yang mati menyala lagi
    lain=$(cat "$PIDFILE" 2>/dev/null)
    if [ -n "$lain" ] && [ "$lain" != $$ ] && { cat "/proc/$lain/cmdline" 2>/dev/null || ps -p "$lain" -o command= 2>/dev/null; } | grep -q pantauit-agent; then
        [ ! -t 1 ] || echo "Agent sudah berjalan (proses $lain)."
        return
    fi
    echo $$ >"$PIDFILE"
    catat "Agent $VERSI mulai"
    lama=$(cpu_mentah)
    sleep 1
    ke=0
    penjaga= dijaga= cari= dipindai=0 # diisi dari balasan server
    putus=$(grep -E '^[0-9]+ (true|false|null)$' "$PUTUS" 2>/dev/null)
    if [ -n "$putus" ]; then # agent berhenti di tengah putus
        penjaga=1 luar_pernah=1
        case $putus in *null) ;; *) router_pernah=1 ;; esac
    fi
    while :; do
        if [ $((ke % 60)) = 0 ]; then
            d=$(disk)
            s=$(spek)
        fi
        ke=$((ke + 1))
        baru=$(cpu_mentah)
        tambahan=
        if [ -n "$penjaga" ]; then
            ukur_internet
            tambahan=",\"internet\":$internet"
        fi
        if [ -n "$cari" ]; then
            cari= dipindai=$(date +%s)
            catat "Mencari perangkat di jaringan ini"
            temuan=$(pindai)
            [ -z "$temuan" ] || tambahan="$tambahan,\"pindai\":$temuan"
        fi
        balasan=$(laporan "$lama" "$baru" "$d" "$s" "$dijaga" "$tambahan" | post -K "$CONF")
        kode=$(printf '%s\n' "$balasan" | tail -n 1)
        lama=$baru
        [ -z "$penjaga" ] || terkirim "$kode"
        jeda=$((50 + ($$ + ke * 7) % 21))
        [ -z "$putus" ] || jeda=20
        case $kode in
            2??)
                catat "Laporan diterima server"
                case $balasan in '{"cek":['*) penjaga=1 ;; *) penjaga= ;; esac
                dijaga=$(printf '%s\n' "$balasan" | sed -n 's/^{"cek":\[\([0-9.,"]*\)\].*$/\1/p' | ip_lokal_saja)
                case $balasan in *'"pindai":true'*)
                    # BR-23: paling sering dua menit sekali, sesering apa pun server memintanya
                    kini=$(date +%s)
                    if [ "$kini" -lt "$dipindai" ] || [ $((kini - dipindai)) -ge 120 ]; then cari=1; fi
                    ;;
                esac
                ;;
            401) catat "Token tidak berlaku. Daftarkan ulang agent." && jeda=900 penjaga= dijaga= ;;
            000) catat "Laporan gagal: $(printf '%s\n' "$balasan" | head -n 1)" ;;
            *) catat "Laporan gagal: server membalas HTTP $kode" ;;
        esac
        [ -n "$cari" ] || sleep "$jeda" # ada orang yang menunggu hasil pencariannya
    done
}

# Token tidak boleh lewat jaringan tanpa HTTPS. Karakternya dibatasi karena alamat ini ditulis ke setelan curl.
periksa_alamat() {
    case $1 in
        *[!A-Za-z0-9.:/_-]*) ;;
        https://[A-Za-z0-9]* | http://localhost | http://localhost[:/]* | http://127.0.0.1 | http://127.0.0.1[:/]*)
            printf '%s' "${1%/}"
            return
            ;;
    esac
    gagal "Alamat server \"$1\" tidak valid. Contoh: https://it.domainmu.com"
}

# → token baru
daftar() { # server kode
    lama=null # token pemasangan sebelumnya, hanya ke server yang sama
    if grep -qF "url = \"$1/api/agent/lapor\"" "$CONF" 2>/dev/null; then
        lama=$(js "$(sed -n 's/^header = "Authorization: Bearer \([A-Za-z0-9_-]*\)"$/\1/p' "$CONF")")
    fi
    balasan=$(printf '{"kode":%s,%s,"token_lama":%s}' "$(js "$2")" "$(identitas)" "$lama" | post "$1/api/agent/daftar")
    status=$(printf '%s\n' "$balasan" | tail -n 1)
    token=$(printf '%s\n' "$balasan" | sed -n 's/.*"token":"\([A-Za-z0-9_-]\{16,\}\)".*/\1/p')
    if [ "$status" = 201 ] && [ -n "$token" ]; then
        printf '%s' "$token"
        return
    fi
    [ "$status" != 000 ] || gagal "Server $1 tidak bisa dihubungi: $(printf '%s\n' "$balasan" | head -n 1)"
    pesan=$(printf '%s\n' "$balasan" | sed -n 's/.*"error":"\([^"]*\)".*/\1/p')
    gagal "Pendaftaran ditolak (HTTP $status): ${pesan:-periksa alamat server dan pengaturan Cloudflare}"
}

# ---------- Pasang dan hapus ----------

# Menjalankan ulang perintah yang sama sebagai root. Banyak NAS, router, dan server tidak punya sudo tapi masuknya sudah root.
jadi_root() {
    [ "$(id -u)" != 0 ] || return 0
    for s in sudo doas; do ! ada "$s" || exec "$s" sh "$0" "$@"; done
    gagal "Jalankan sebagai root, misalnya lewat su."
}

tanpa_cron() { crontab -l 2>/dev/null | grep -vF "$PROGRAM jalankan"; }

hentikan() {
    if [ -f "$UNIT" ]; then systemctl disable --now pantauit-agent 2>/dev/null; fi
    if [ -f "$PLIST" ]; then launchctl bootout system/id.pantauit.agent 2>/dev/null; fi
    if ada crontab && crontab -l 2>/dev/null | grep -qF "$PROGRAM jalankan"; then tanpa_cron | crontab -; fi
    lain=$(cat "$PIDFILE" 2>/dev/null)
    if [ -n "$lain" ] && { cat "/proc/$lain/cmdline" 2>/dev/null || ps -p "$lain" -o command= 2>/dev/null; } | grep -q pantauit-agent; then kill "$lain"; fi
    rm -f "$PIDFILE"
}

nyalakan() {
    if [ -d /run/systemd/system ]; then
        cat >"$UNIT" <<UNIT
[Unit]
Description=Arunika Netra Agent
Wants=network-online.target
After=network-online.target

[Service]
ExecStart=/bin/sh $PROGRAM jalankan
Restart=always
RestartSec=60

[Install]
WantedBy=multi-user.target
UNIT
        chmod 644 "$UNIT"
        systemctl daemon-reload && systemctl enable --now pantauit-agent
    elif [ "$OS" = Darwin ]; then
        cat >"$PLIST" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
  <key>Label</key><string>id.pantauit.agent</string>
  <key>ProgramArguments</key><array><string>/bin/sh</string><string>$PROGRAM</string><string>jalankan</string></array>
  <key>RunAtLoad</key><true/>
  <key>KeepAlive</key><true/>
  <key>ThrottleInterval</key><integer>60</integer>
  <key>StandardOutPath</key><string>$LOG</string>
  <key>StandardErrorPath</key><string>$LOG</string>
</dict></plist>
PLIST
        chmod 644 "$PLIST"
        # bootout selesai belakangan; bootstrap ditolak selama yang lama belum hilang
        for _ in 1 2 3 4 5 6; do
            launchctl bootstrap system "$PLIST" 2>/dev/null && return
            sleep 2
        done
        return 1
    elif ada crontab; then
        { tanpa_cron; echo "* * * * * /bin/sh $PROGRAM jalankan >>$LOG 2>&1"; } | crontab - || return 1
        nohup /bin/sh "$PROGRAM" jalankan >>"$LOG" 2>&1 </dev/null &
        for c in crond cronie cron; do # di Alpine dan OpenWrt cron belum tentu menyala
            [ -x "/etc/init.d/$c" ] || continue
            if ada rc-update; then rc-update add "$c" default; rc-service "$c" start; else "/etc/init.d/$c" enable; "/etc/init.d/$c" start; fi >/dev/null 2>&1
            break
        done
        echo "Agent dijaga oleh cron. Pastikan layanan cron menyala saat boot."
    else
        return 1
    fi
}

pasang() { # server kode
    ada curl || gagal "curl belum terpasang. Pasang dulu, misalnya: apt install curl, apk add curl, atau pkg install curl"
    alamat=$(periksa_alamat "$1") || exit 1
    echo "Mendaftarkan perangkat ini ke $alamat ..."
    token=$(daftar "$alamat" "$2") || exit 1 # agent lama, jika ada, tetap berjalan seperti semula
    # disalin lewat nama sementara: menimpa skrip yang sedang dijalankan sh membuatnya kacau
    mkdir -p "${PROGRAM%/*}" "${CONF%/*}" && cp "$0" "$PROGRAM.baru" && chmod 755 "$PROGRAM.baru" && mv -f "$PROGRAM.baru" "$PROGRAM" ||
        gagal "Gagal menyalin agent ke $PROGRAM"
    hentikan
    rm -f "$CONF" "$PUTUS"
    printf 'url = "%s/api/agent/lapor"\nheader = "Authorization: Bearer %s"\n' "$alamat" "$token" >"$CONF" || gagal "Gagal menulis $CONF"
    nyalakan || gagal "Agent terdaftar, tapi tidak bisa dijalankan otomatis. Jalankan sendiri saat boot: $PROGRAM jalankan"
    echo "Agent terpasang dan berjalan. Dalam 2 menit perangkat ini tampil Online di Arunika Netra."
}

copot() {
    hentikan
    rm -f "$UNIT" "$PLIST" "$CONF" "$PUTUS" "$LOG" "$PROGRAM"
    rmdir "${CONF%/*}" 2>/dev/null
    if [ -d /run/systemd/system ]; then systemctl daemon-reload; fi
    echo "Agent dihapus dari perangkat ini. Cabut juga tokennya di halaman aset Arunika Netra."
}

utama() {
    perintah=${1:-}
    server= kode=
    while [ $# -gt 1 ]; do
        shift
        case $1 in
            --server) server=${2:-} ;;
            --kode) kode=${2:-} ;;
        esac
    done
    case $perintah in
        install) [ -n "$server" ] && [ -n "$kode" ] || gagal "$CARA_PAKAI"; jadi_root install --server "$server" --kode "$kode"; pasang "$server" "$kode" ;;
        uninstall) jadi_root uninstall; copot ;;
        jalankan) jalankan ;;
        cek)
            lama=$(cpu_mentah)
            sleep 1
            laporan "$lama" "$(cpu_mentah)" "$(disk)" "$(spek)" "" ""
            echo
            ;;
        *) gagal "$CARA_PAKAI" ;;
    esac
}

utama "$@"
