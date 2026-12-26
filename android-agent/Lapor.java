package id.pantauit.agent;

import android.app.ActivityManager;
import android.app.AlarmManager;
import android.app.PendingIntent;
import android.content.BroadcastReceiver;
import android.content.Context;
import android.content.Intent;
import android.content.SharedPreferences;
import android.os.Build;
import android.os.Environment;
import android.os.PowerManager;
import android.os.StatFs;
import android.os.SystemClock;
import android.provider.Settings;
import java.io.IOException;
import java.io.InputStream;
import java.net.HttpURLConnection;
import java.net.Inet4Address;
import java.net.InetAddress;
import java.net.NetworkInterface;
import java.net.URI;
import java.net.URL;
import java.nio.charset.StandardCharsets;
import java.text.DateFormat;
import java.util.Collections;
import java.util.Date;
import java.util.Locale;
import org.json.JSONArray;
import org.json.JSONException;
import org.json.JSONObject;

/**
 * Melapor tiap 5 menit. Dibangunkan alarm, jadi tidak ada proses yang terus menyala.
 * Server memberi Android kelonggaran 20 menit sebelum dianggap mati (KELONGGARAN_ANDROID di server/src/agent.rs).
 */
public class Lapor extends BroadcastReceiver {
    private static final long MENIT = 60_000;

    static SharedPreferences data(Context c) {
        return c.getSharedPreferences("agent", Context.MODE_PRIVATE);
    }

    /** Alarm, HP baru menyala, atau aplikasi baru diperbarui. */
    @Override
    public void onReceive(Context c, Intent i) {
        if (!data(c).contains("token")) return;
        jadwalkan(c, 5); // paling awal, supaya rantainya tidak putus walau laporan ini gagal
        PowerManager.WakeLock bangun = c.getSystemService(PowerManager.class).newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "pantauit:lapor");
        bangun.acquire(MENIT);
        PendingResult selesai = goAsync();
        new Thread(() -> {
            try {
                lapor(c);
            } finally {
                if (bangun.isHeld()) bangun.release();
                selesai.finish();
            }
        }).start();
    }

    private static PendingIntent alarm(Context c) {
        return PendingIntent.getBroadcast(c, 0, new Intent(c, Lapor.class), PendingIntent.FLAG_IMMUTABLE | PendingIntent.FLAG_UPDATE_CURRENT);
    }

    static void jadwalkan(Context c, int menit) {
        AlarmManager a = c.getSystemService(AlarmManager.class);
        long kapan = SystemClock.elapsedRealtime() + menit * MENIT + (long) (Math.random() * 20_000);
        try {
            a.setExactAndAllowWhileIdle(AlarmManager.ELAPSED_REALTIME_WAKEUP, kapan, alarm(c));
        } catch (SecurityException e) { // Android 12: izin alarm bisa dimatikan pengguna
            a.setAndAllowWhileIdle(AlarmManager.ELAPSED_REALTIME_WAKEUP, kapan, alarm(c));
        }
    }

    static void berhenti(Context c) {
        c.getSystemService(AlarmManager.class).cancel(alarm(c));
        // token lama disimpan: dipakai server mengenali perangkat yang sama saat didaftarkan lagi
        SharedPreferences d = data(c);
        d.edit().putString("token_lama", d.getString("token", null)).remove("token").remove("status").apply();
    }

    /** Kirim satu laporan dan catat hasilnya untuk ditampilkan di layar. Jangan dipanggil dari main thread. */
    static void lapor(Context c) {
        SharedPreferences d = data(c);
        String status;
        try {
            Balasan b = post(c, d.getString("alamat", "") + "/api/agent/lapor", d.getString("token", ""), laporan(c));
            if (b.kode == 401) {
                status = "Token tidak berlaku. Hapus pendaftaran, lalu daftarkan ulang.";
                jadwalkan(c, 15);
            } else {
                status = b.kode / 100 == 2 ? "Laporan diterima server" : "Laporan gagal: server membalas HTTP " + b.kode;
            }
        } catch (IOException | JSONException e) {
            status = "Laporan gagal: " + e.getMessage();
        }
        // tidak ditulis jika pendaftarannya dihapus selagi laporan ini dikirim
        if (d.contains("token")) d.edit().putString("status", status + "\n" + DateFormat.getDateTimeInstance().format(new Date())).apply();
    }

    /** Mendaftar ke server (FR-05), lalu mulai melapor. Hasilnya null jika berhasil, selain itu pesan untuk pengguna. */
    static String daftar(Context c, String alamat, String kode, String seri) {
        SharedPreferences d = data(c);
        try {
            if (!seri.isEmpty()) d.edit().putString("seri", seri).apply();
            boolean sama = alamat.equals(d.getString("alamat", null)); // token tidak dikirim ke server lain
            JSONObject isi = identitas(c).put("kode", kode).put("token_lama", sama ? d.getString("token_lama", null) : null);
            Balasan b = post(c, alamat + "/api/agent/daftar", null, isi);
            if (b.kode != 201) return b.isi.has("error") ? b.isi.getString("error") : "Server Arunika Netra tidak ditemukan di alamat ini (HTTP " + b.kode + ")";
            d.edit().putString("alamat", alamat).putString("token", b.isi.getString("token")).apply();
        } catch (IOException e) {
            return "Server tidak bisa dihubungi. Periksa alamat dan internet perangkat ini.";
        } catch (JSONException e) {
            return "Balasan server tidak dikenal. Periksa alamatnya.";
        }
        jadwalkan(c, 5);
        lapor(c);
        return null;
    }

    /** "IT.contoh.com/login" → "https://it.contoh.com"; null = bukan alamat. HTTP ditolak karena token ikut terkirim. */
    public static String rapikan(String isian) {
        String s = isian.trim().toLowerCase(Locale.ROOT);
        if (s.startsWith("https://")) s = s.substring(8);
        try {
            URI u = URI.create("https://" + s);
            boolean sah = !s.contains("://") && u.getHost() != null && u.getUserInfo() == null;
            return sah ? "https://" + u.getHost() + (u.getPort() < 0 ? "" : ":" + u.getPort()) : null;
        } catch (IllegalArgumentException e) {
            return null;
        }
    }

    // ---------- HTTP ----------

    private static class Balasan {
        int kode;
        JSONObject isi = new JSONObject();
    }

    private static Balasan post(Context c, String url, String token, JSONObject isi) throws IOException {
        HttpURLConnection h = (HttpURLConnection) new URL(url).openConnection();
        try {
            h.setConnectTimeout(10_000);
            h.setReadTimeout(10_000);
            h.setInstanceFollowRedirects(false);
            h.setDoOutput(true);
            h.setRequestProperty("Content-Type", "application/json");
            h.setRequestProperty("User-Agent", "pantauit-agent/" + versi(c) + " (Android)");
            if (token != null) h.setRequestProperty("Authorization", "Bearer " + token);
            h.getOutputStream().write(isi.toString().getBytes(StandardCharsets.UTF_8));
            Balasan b = new Balasan();
            b.kode = h.getResponseCode();
            try (InputStream s = b.kode < 400 ? h.getInputStream() : h.getErrorStream()) {
                byte[] buf = new byte[8192]; // balasan server jauh di bawah ini
                int n = 0;
                for (int k; s != null && n < buf.length && (k = s.read(buf, n, buf.length - n)) > 0; ) n += k;
                b.isi = new JSONObject(new String(buf, 0, n, StandardCharsets.UTF_8));
            } catch (JSONException e) {
                // bukan JSON: 204 tanpa isi, atau halaman HTML dari server lain
            }
            return b;
        } finally {
            h.disconnect();
        }
    }

    // ---------- Isi laporan (shared/src/lib.rs). put(..., null) berarti tidak dikirim. ----------

    private static String versi(Context c) {
        try {
            return c.getPackageManager().getPackageInfo(c.getPackageName(), 0).versionName;
        } catch (android.content.pm.PackageManager.NameNotFoundException e) {
            throw new AssertionError(e); // paket ini sendiri
        }
    }

    /** Kosong dan "unknown" → null; dipotong sesuai batas server. */
    public static String teks(String s, int maks) {
        s = s == null ? "" : s.trim();
        if (s.isEmpty() || s.equalsIgnoreCase(Build.UNKNOWN)) return null;
        return s.codePointCount(0, s.length()) <= maks ? s : s.substring(0, s.offsetByCodePoints(0, maks));
    }

    private static JSONObject identitas(Context c) throws JSONException {
        String nama = teks(Settings.Global.getString(c.getContentResolver(), Settings.Global.DEVICE_NAME), 63);
        // Nomor seri pabrik tertutup untuk aplikasi biasa sejak Android 10. Penggantinya ANDROID_ID: tetap sama
        // walau aplikasi dipasang ulang, jadi perangkat ini tidak menjadi aset baru.
        String id = Settings.Secure.getString(c.getContentResolver(), Settings.Secure.ANDROID_ID);
        return new JSONObject()
                .put("hostname", nama != null ? nama : teks(Build.MODEL, 63))
                .put("nomor_seri", teks(data(c).getString("seri", id == null ? null : "ANDROID-" + id.toUpperCase(Locale.ROOT)), 100))
                .put("os", "Android " + Build.VERSION.RELEASE)
                .put("versi_agent", versi(c));
    }

    private static JSONObject laporan(Context c) throws IOException, JSONException {
        ActivityManager.MemoryInfo ram = new ActivityManager.MemoryInfo();
        c.getSystemService(ActivityManager.class).getMemoryInfo(ram);
        long ramMb = ram.totalMem >> 20;
        StatFs disk = new StatFs(Environment.getDataDirectory().getPath());
        JSONArray ip = new JSONArray();
        for (NetworkInterface n : Collections.list(NetworkInterface.getNetworkInterfaces()))
            for (InetAddress a : Collections.list(n.getInetAddresses()))
                if (a instanceof Inet4Address && !a.isLoopbackAddress() && !a.isLinkLocalAddress() && ip.length() < 16) ip.put(a.getHostAddress());
        String soc = Build.VERSION.SDK_INT >= 31 ? teks(Build.SOC_MANUFACTURER + " " + Build.SOC_MODEL, 100) : null;
        JSONObject spek = new JSONObject()
                .put("pabrikan", teks(Build.MANUFACTURER, 100))
                .put("model", teks(Build.MODEL, 100))
                .put("cpu", soc != null ? soc : teks(Build.HARDWARE, 100))
                .put("cpu_core", Runtime.getRuntime().availableProcessors())
                .put("ram", new JSONArray().put(new JSONObject().put("kapasitas_mb", ramMb)))
                .put("os_build", "API " + Build.VERSION.SDK_INT + ", patch " + Build.VERSION.SECURITY_PATCH);
        return identitas(c)
                .put("ip_lokal", ip)
                .put("uptime_detik", SystemClock.elapsedRealtime() / 1000)
                .put("ram_persen", (ram.totalMem - ram.availMem) * 100 / ram.totalMem)
                .put("ram_total_mb", ramMb)
                .put("drive", new JSONArray().put(new JSONObject()
                        .put("huruf", "Penyimpanan")
                        .put("total_gb", disk.getTotalBytes() >> 30)
                        .put("sisa_persen", disk.getAvailableBytes() * 100 / disk.getTotalBytes())))
                .put("spek", spek);
    }
}
