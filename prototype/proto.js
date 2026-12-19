// Khusus prototipe, tidak dibawa ke app: jam dibekukan ke 18 Des 2026 10:00 WIB
// (+ lama halaman terbuka) supaya waktu relatif di data contoh tetap masuk akal.
const __t0 = performance.now();
Date.now = () => Date.parse('2026-12-18T03:00:00Z') + (performance.now() - __t0);
