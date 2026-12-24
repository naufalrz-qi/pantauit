// FR-20: layar perangkat di <canvas>, mouse dan keyboard dikirim balik. Formatnya ada di shared/src/lib.rs (Masukan)
// dan agent/src/remote.rs (kemas).
const el = id => document.getElementById(id);
const layar = el('r-layar'), status = el('r-status'), penuh = el('r-penuh'), ulang = el('r-ulang');
const ctx = layar.getContext('2d', { alpha: false });

const ws = new WebSocket(`${location.origin.replace(/^http/, 'ws')}${location.pathname}/ws`);
ws.binaryType = 'arraybuffer';
const kirim = m => ws.readyState === WebSocket.OPEN && ws.send(JSON.stringify(m));

let berakhir = false;
function selesai(sebab) {
  if (berakhir) return;
  berakhir = true;
  if (document.fullscreenElement) document.exitFullscreen();
  status.textContent = sebab;
  layar.hidden = penuh.hidden = true;
  ulang.hidden = false;
}
ws.onclose = () => selesai('Koneksi ke server terputus.');
ulang.onclick = () => location.reload();

/* ---- Gambar: [lebar, tinggi] lalu [x, y, w, h, panjang, jpeg] per bagian yang berubah ---- */
async function gambar(buf) {
  const d = new DataView(buf), lebar = d.getUint16(0, true), tinggi = d.getUint16(2, true), bagian = [];
  for (let i = 4; i < buf.byteLength;) {
    const [x, y] = [d.getUint16(i, true), d.getUint16(i + 2, true)], n = d.getUint32(i + 8, true);
    bagian.push(createImageBitmap(new Blob([new Uint8Array(buf, i + 12, n)], { type: 'image/jpeg' })).then(b => [b, x, y]));
    i += 12 + n;
  }
  const siap = await Promise.all(bagian);
  if (layar.width !== lebar || layar.height !== tinggi) [layar.width, layar.height] = [lebar, tinggi];
  for (const [b, x, y] of siap) {
    ctx.drawImage(b, x, y);
    b.close();
  }
}

ws.onmessage = async ({ data }) => {
  if (typeof data === 'string') {
    const m = JSON.parse(data);
    if (m.akhir) selesai(m.akhir);
    else if (m.izin) status.textContent = 'Menunggu izin. Orang di perangkat itu harus menekan Ya.';
    return;
  }
  try {
    await gambar(data);
  } catch {
    selesai('Gambar layar tidak bisa dibaca browser ini.');
    return ws.close();
  }
  if (berakhir) return;
  if (layar.hidden) {
    layar.hidden = false;
    penuh.hidden = !document.fullscreenEnabled;
    status.textContent = 'Terhubung. Ctrl+Alt+Home mengembalikan keyboard ke halaman ini.';
    layar.focus();
  }
  ws.send('ok'); // baru setelah ini server mengirim gambar berikutnya
};

/* ---- Mouse, pena, dan sentuhan ---- */
const posisi = e => {
  const k = layar.getBoundingClientRect();
  const skala = Math.min(k.width / layar.width, k.height / layar.height); // di layar penuh ada pinggiran kosong
  const p = (n, tengah, ukuran) => Math.round(Math.min(1, Math.max(0, (n - tengah) / (ukuran * skala) + 0.5)) * 65535);
  return { x: p(e.clientX, k.left + k.width / 2, layar.width), y: p(e.clientY, k.top + k.height / 2, layar.height) };
};
let geser, jeda;
const kirimGeser = () => {
  if (geser) kirim({ t: 'geser', ...geser });
  geser = null;
};
layar.addEventListener('pointermove', e => {
  geser = posisi(e);
  jeda ??= setTimeout(() => { jeda = null; kirimGeser(); }, 30);
});
const tombol = (e, turun) => {
  e.preventDefault();
  if (e.button > 2) return;
  geser = null; // posisinya sudah ikut di sini
  kirim({ t: 'tombol', ...posisi(e), tombol: Math.max(0, e.button), turun });
};
layar.addEventListener('pointerdown', e => {
  layar.focus();
  layar.setPointerCapture(e.pointerId);
  tombol(e, true);
});
layar.addEventListener('pointerup', e => tombol(e, false));
layar.addEventListener('pointercancel', e => kirim({ t: 'tombol', ...posisi(e), tombol: 0, turun: false }));
layar.addEventListener('contextmenu', e => e.preventDefault());
layar.addEventListener('wheel', e => {
  e.preventDefault();
  // browser: ±100 piksel atau ±3 baris per gerigi; Windows: ±120
  const n = d => Math.max(-1200, Math.min(1200, Math.round(d * (e.deltaMode ? 40 : 1.2))));
  kirim({ t: 'gulir', x: n(e.deltaX), y: -n(e.deltaY) });
}, { passive: false });

/* ---- Keyboard: keyCode sama dengan virtual key Windows, kecuali tiga tombol di Firefox ---- */
const FIREFOX = { 59: 186, 61: 187, 173: 189 };
const KANAN = { 16: 0xA1, 17: 0xA3, 18: 0xA5 }; // Shift, Ctrl, Alt sebelah kanan
const ditekan = new Set();
function kunci(e, turun) {
  e.preventDefault();
  const vk = (e.location === 2 && KANAN[e.keyCode]) || (navigator.userAgent.includes('Firefox/') && FIREFOX[e.keyCode]) || e.keyCode;
  if (vk < 1 || vk > 254 || vk === 229) return;
  if (turun) ditekan.add(vk);
  else ditekan.delete(vk);
  kirim({ t: 'kunci', vk, turun });
}
layar.addEventListener('keydown', e => {
  if (e.ctrlKey && e.altKey && e.key === 'Home') {
    e.preventDefault();
    return el('r-akhiri').focus();
  }
  kunci(e, true);
});
layar.addEventListener('keyup', e => kunci(e, false));
layar.addEventListener('blur', () => { // Alt+Tab ke jendela lain: jangan ada tombol yang tertahan di sana
  for (const vk of ditekan) kirim({ t: 'kunci', vk, turun: false });
  ditekan.clear();
});

penuh.onclick = async () => {
  await layar.requestFullscreen();
  layar.focus();
  navigator.keyboard?.lock?.().catch(() => {}); // Chrome dan Edge: tombol Windows dan Alt+Tab ikut diteruskan
};
