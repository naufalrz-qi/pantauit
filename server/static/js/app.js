// PantauIT: perilaku kecil lewat atribut data-* (design.md bagian 8).
// Tanpa JS semua halaman tetap jalan; file ini hanya menambah kenyamanan.
document.documentElement.classList.add('js');

const $$ = (sel, root = document) => root.querySelectorAll(sel);
const on = (type, sel, fn) => document.addEventListener(type, e => {
  const el = e.target.closest?.(sel);
  if (el) fn(el, e);
});

/* ---- data-time="2026-12-18T03:15:00Z" -> "12 menit lalu" ---- */
const BULAN = ['Jan', 'Feb', 'Mar', 'Apr', 'Mei', 'Jun', 'Jul', 'Agu', 'Sep', 'Okt', 'Nov', 'Des'];
const WIB = 7 * 3600e3; // Indonesia tanpa DST, offset tetap cukup
const pad = n => String(n).padStart(2, '0');
const wib = ms => new Date(ms + WIB);
const jam = d => `${pad(d.getUTCHours())}:${pad(d.getUTCMinutes())}`;
const tanggal = d => `${d.getUTCDate()} ${BULAN[d.getUTCMonth()]} ${d.getUTCFullYear()}`;

// Jam server, bukan jam perangkat: PC yang zona waktunya WIB tapi jamnya dimajukan ke WITA membuat semua laporan tampak telat 1 jam
const selisih = (+document.documentElement.dataset.kini || Date.now()) - Date.now();
const kini = () => Date.now() + selisih;

function relatif(ms) {
  const now = kini(), s = Math.floor((now - ms) / 1000);
  if (s < 5) return 'baru saja';
  if (s < 60) return `${s} detik lalu`;
  if (s < 3600) return `${Math.floor(s / 60)} menit lalu`;
  const hari = Math.floor((now + WIB) / 864e5) - Math.floor((ms + WIB) / 864e5);
  if (hari === 0) return `${Math.floor(s / 3600)} jam lalu`;
  if (hari === 1) return `kemarin ${jam(wib(ms))}`;
  return tanggal(wib(ms));
}

function waktu(root = document) {
  for (const el of $$('[data-time]', root)) {
    const ms = Date.parse(el.dataset.time);
    el.textContent = relatif(ms);
    el.title = `${tanggal(wib(ms))}, ${jam(wib(ms))} WIB`;
  }
}
waktu();
setInterval(() => waktu(), 30000);

/* ---- data-refresh="60": ganti isi tiap N detik, dari data-src atau dari halaman ini sendiri (elemen ber-id sama) ---- */
for (const box of $$('[data-refresh]')) {
  const live = document.querySelector('[data-refresh-live]');
  const gagal = document.querySelector('[data-refresh-error]');
  let timer;
  const jadwalkan = () => {
    clearTimeout(timer);
    if (!document.hidden) timer = setTimeout(muat, box.dataset.refresh * 1000);
  };
  // jangan mengganti isi yang sedang dipakai: ada yang dicentang, teks diblok, dialog terbuka, atau fokus keyboard
  const dipakai = () => document.querySelector('dialog[open]') || box.querySelector(':checked, :focus-visible') || !getSelection().isCollapsed;
  async function muat() {
    try {
      const res = await fetch(box.dataset.src || location.href, { cache: 'no-store' });
      if (res.redirected || res.status === 401) return location.reload(); // sesi habis -> login
      if (!res.ok) throw new Error(res.status);
      let isi = await res.text();
      if (!box.dataset.src) {
        isi = new DOMParser().parseFromString(isi, 'text/html').getElementById(box.id)?.innerHTML;
        if (isi == null) return location.reload(); // mis. daftarnya jadi kosong
        if (dipakai()) return jadwalkan();
      }
      const buka = [...$$('details[open][id]', box)].map(d => d.id);
      const lama = new Map([...$$('[data-id]', box)].map(r => [r.dataset.id, r.dataset.status]));
      box.innerHTML = isi;
      for (const id of buka) document.getElementById(id)?.setAttribute('open', '');
      for (const r of $$('[data-id]', box)) {
        if (lama.get(r.dataset.id) === r.dataset.status) continue;
        r.classList.add('is-changed'); // CSS: tanda 2 detik, atau statis 10 detik jika reduced motion
        setTimeout(() => r.classList.remove('is-changed'), 10000);
      }
      waktu(box);
      if (live) live.textContent = `Data diperbarui ${jam(wib(kini()))}`;
      if (gagal) gagal.hidden = true;
    } catch {
      if (gagal) gagal.hidden = false;
      if (live && gagal) live.textContent = gagal.textContent;
    }
    jadwalkan();
  }
  document.addEventListener('visibilitychange', () => (document.hidden ? clearTimeout(timer) : muat()));
  jadwalkan();
}

/* ---- data-copy="#id" ---- */
on('click', '[data-copy]', async b => {
  const sumber = document.querySelector(b.dataset.copy);
  const label = b.querySelector('span') || b;
  label.dataset.t ??= label.textContent;
  try {
    await navigator.clipboard.writeText(sumber.textContent.trim());
  } catch {
    return getSelection().selectAllChildren(sumber); // tanpa HTTPS: pilih teksnya, salin manual
  }
  label.textContent = 'Tersalin';
  setTimeout(() => (label.textContent = label.dataset.t), 2000);
});

/* ---- data-confirm="#dialog" pada tombol kirim ---- */
let tertunda;
on('click', '[data-confirm]', (b, e) => {
  const d = document.querySelector(b.dataset.confirm);
  if (!d) return;
  e.preventDefault();
  tertunda = b;
  const label = d.querySelector('[data-confirm-label]');
  if (label && b.dataset.label) label.textContent = b.dataset.label;
  const ketik = d.querySelector('[data-match]');
  if (ketik) ketik.value = '';
  d.showModal();
});
on('click', '[data-confirm-ok]', b => {
  const d = b.closest('dialog');
  const ketik = d.querySelector('[data-match]');
  if (ketik && ketik.value !== ketik.dataset.match) {
    ketik.setCustomValidity(`Ketik ${ketik.dataset.match} untuk melanjutkan`);
    return ketik.reportValidity();
  }
  d.close();
  tertunda.form.requestSubmit(tertunda);
});
on('input', '[data-match]', i => i.setCustomValidity(''));
// Enter bawaan browser menekan tombol kirim pertama di form (baris lain), bukan tombol di dialog
on('keydown', '[data-match]', (i, e) => {
  if (e.key !== 'Enter') return;
  e.preventDefault();
  i.closest('dialog').querySelector('[data-confirm-ok]').click();
});
on('click', '[data-close]', b => {
  const d = b.closest('dialog');
  d ? d.close() : b.closest('.flash')?.remove();
});

/* ---- data-once: cegah kirim dua kali ---- */
document.addEventListener('submit', e => {
  const f = e.target;
  if (!f.matches('[data-once]')) return;
  if (f.dataset.sent) return e.preventDefault();
  f.dataset.sent = '1';
  const b = e.submitter;
  // dinonaktifkan setelah event selesai, supaya name/value tombol tetap ikut terkirim
  if (b) setTimeout(() => {
    b.dataset.t ??= b.innerHTML;
    b.textContent = b.dataset.busy || 'Menyimpan…';
    b.disabled = true;
  });
});
addEventListener('pageshow', () => { // kembali lewat tombol Back: pulihkan tombol
  for (const f of $$('form[data-sent]')) {
    delete f.dataset.sent;
    for (const b of f.elements) if (b.dataset.t) { b.innerHTML = b.dataset.t; b.disabled = false; }
  }
});

/* ---- data-autosubmit="400": kirim form setelah berhenti mengetik ---- */
let ketikTimer;
on('input', '[data-autosubmit]', el => {
  clearTimeout(ketikTimer);
  ketikTimer = setTimeout(() => {
    if (el.type === 'search') sessionStorage.setItem('fokus', el.name);
    el.form.requestSubmit();
  }, +el.dataset.autosubmit);
});
const fokus = sessionStorage.getItem('fokus');
if (fokus) {
  sessionStorage.removeItem('fokus');
  const el = document.querySelector(`[data-autosubmit][name="${fokus}"]`);
  if (el) { el.focus(); el.setSelectionRange(el.value.length, el.value.length); }
}

/* ---- data-jadwal="WIB": ringkasan jadwal pantau ---- */
const HARI = ['Sen', 'Sel', 'Rab', 'Kam', 'Jum', 'Sab', 'Min'];
on('input', '[data-jadwal]', box => {
  const aktif = [...$$('input[name="hari"]', box)].map(c => c.checked);
  const [mulai, selesai] = [...$$('input[type="time"]', box)].map(i => i.value);
  let teks;
  if (!aktif.includes(true)) teks = 'Tanpa jadwal: aset ini tidak akan tampil merah saat mati.';
  else if (!mulai || !selesai) teks = 'Isi jam mulai dan jam selesai.';
  else if (mulai === selesai) teks = 'Jam mulai dan jam selesai tidak boleh sama.';
  else {
    const bagian = [];
    for (let i = 0; i < 7; i++) {
      if (!aktif[i]) continue;
      let j = i;
      while (j < 6 && aktif[j + 1]) j++;
      bagian.push(j - i >= 2 ? `${HARI[i]}–${HARI[j]}` : HARI.slice(i, j + 1).join(', '));
      i = j;
    }
    const hari = bagian[0] === 'Sen–Min' ? 'setiap hari' : bagian.join(', ');
    teks = `Dipantau ${hari}, ${mulai}–${selesai} ${box.dataset.jadwal}${selesai < mulai ? ', selesai keesokan harinya' : ''}.`;
  }
  box.querySelector('[data-jadwal-out]').textContent = teks;
});

/* ---- data-rupiah: "12500000" -> "12.500.000" saat input ditinggalkan ---- */
on('focusout', '[data-rupiah]', i => {
  const s = i.value.replace(/^\s*rp/i, '').replace(/\s/g, '').replace(/,0{1,2}$/, '');
  // format lain (mis. "1.250,50") dibiarkan; server yang menolak dengan pesan jelas (BR-18)
  if (/^(\d{1,3}(\.\d{3})+|\d+)$/.test(s)) i.value = Number(s.replace(/\./g, '')).toLocaleString('id-ID');
});

/* ---- Pesan berhasil hilang sendiri setelah 5 detik ---- */
const diam = matchMedia('(prefers-reduced-motion: reduce)');
for (const f of $$('.flash[data-status="ok"]')) setTimeout(() => {
  if (diam.matches) return f.remove();
  f.style.overflow = 'hidden';
  f.animate({ height: [`${f.offsetHeight}px`, '0'], paddingBlock: ['12px', '0'], opacity: [1, 0] }, { duration: 220, easing: 'ease-out' }).onfinish = () => f.remove();
}, 5000);

/* ---- HP: sembunyikan menu bawah selama keyboard terbuka, supaya tidak melayang di tengah layar ---- */
const vv = window.visualViewport, akar = document.documentElement;
vv?.addEventListener('resize', () => akar.classList.toggle('kb', akar.clientHeight - vv.height * vv.scale > 150));

/* ---- HP: menu yang ditekan berdenyut sampai halamannya datang ---- */
on('click', '.nav a', a => a.classList.add('is-tuju'));
addEventListener('pageshow', () => $$('.is-tuju').forEach(a => a.classList.remove('is-tuju')));
// hasil pencarian muncul sambil mengetik: tanpa animasi pindah halaman
addEventListener('pageswap', e => { if (document.activeElement?.type === 'search') e.viewTransition?.skipTransition(); });

/* ---- Esc menutup filter dan menu titik tiga ---- */
on('keydown', '.filters[open], .titik[open]', (d, e) => {
  if (e.key !== 'Escape') return;
  d.open = false;
  d.querySelector('summary').focus();
});
