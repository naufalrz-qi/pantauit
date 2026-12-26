package id.pantauit.app;

import android.app.Activity;
import android.app.AlertDialog;
import android.app.DownloadManager;
import android.content.ActivityNotFoundException;
import android.content.Intent;
import android.graphics.Insets;
import android.net.Uri;
import android.net.http.SslError;
import android.os.Build;
import android.os.Bundle;
import android.os.Environment;
import android.text.InputType;
import android.view.WindowInsets;
import android.webkit.CookieManager;
import android.webkit.SslErrorHandler;
import android.webkit.URLUtil;
import android.webkit.ValueCallback;
import android.webkit.WebChromeClient;
import android.webkit.WebResourceError;
import android.webkit.WebResourceRequest;
import android.webkit.WebView;
import android.webkit.WebViewClient;
import android.widget.EditText;
import android.widget.FrameLayout;
import android.widget.Toast;
import java.util.Locale;
import java.util.regex.Matcher;
import java.util.regex.Pattern;

/** Pembungkus web Arunika Netra. Alamat server diisi pengguna saat pertama dibuka, jadi tidak ada di dalam APK. */
public class MainActivity extends Activity {
    private static final Pattern NAMA_FILE = Pattern.compile("filename=\"([^\"/\\\\]+)\"");
    private static final Pattern ALAMAT = Pattern.compile("(?:https://)?([a-z0-9](?:[a-z0-9.-]*[a-z0-9])?(?::\\d{1,5})?)(?:/.*)?");
    private WebView web;
    private AlertDialog tanya;
    /** "https://host" yang sudah terbukti Arunika Netra; null = belum diisi */
    private String alamat;
    private ValueCallback<Uri[]> pilihFile;

    @Override
    protected void onCreate(Bundle simpanan) {
        super.onCreate(simpanan);
        web = new WebView(this);
        web.getSettings().setJavaScriptEnabled(true);
        web.getSettings().setDomStorageEnabled(true);
        web.setWebViewClient(new Halaman());
        web.setWebChromeClient(new PemilihFile());
        web.setDownloadListener((url, ua, lampiran, mime, ukuran) -> unduh(url, ua, lampiran, mime));

        FrameLayout kotak = new FrameLayout(this);
        kotak.addView(web);
        if (Build.VERSION.SDK_INT >= 30) {
            // Isi berhenti di tepi status bar, bar navigasi, dan keyboard. Sama di Android 11 sampai terbaru.
            getWindow().setDecorFitsSystemWindows(false);
            kotak.setOnApplyWindowInsetsListener((v, i) -> {
                int ime = WindowInsets.Type.ime();
                Insets s = i.getInsets(WindowInsets.Type.systemBars() | WindowInsets.Type.displayCutout() | ime);
                v.setPadding(s.left, s.top, s.right, s.bottom);
                // app.js mengenali keyboard dari visualViewport, sedangkan di sini seluruh WebView yang mengecil
                web.evaluateJavascript("{const n=document.querySelector('.nav');if(n)n.style.translate="
                        + i.isVisible(ime) + "&&innerWidth<768?'0 100%':''}", null);
                return WindowInsets.CONSUMED;
            });
        }
        setContentView(kotak);

        alamat = getPreferences(MODE_PRIVATE).getString("alamat", null);
        if (alamat == null) tanyaAlamat("", null);
        else if (simpanan == null || web.restoreState(simpanan) == null) web.loadUrl(alamat);
    }

    /** "IT.contoh.com/login" → "https://it.contoh.com"; null = bukan alamat. HTTP ditolak karena password ikut terkirim. */
    public static String rapikan(String isian) {
        Matcher m = ALAMAT.matcher(isian.trim().toLowerCase(Locale.ROOT));
        return m.matches() ? "https://" + m.group(1) : null;
    }

    private void tanyaAlamat(String isian, String salah) {
        if (isFinishing() || isDestroyed() || (tanya != null && tanya.isShowing())) return;
        EditText kolom = new EditText(this);
        kolom.setHint("it.perusahaan.com");
        kolom.setSingleLine();
        kolom.setInputType(InputType.TYPE_CLASS_TEXT | InputType.TYPE_TEXT_VARIATION_URI);
        kolom.setText(isian);
        FrameLayout tepi = new FrameLayout(this);
        int jarak = (int) (20 * getResources().getDisplayMetrics().density);
        tepi.setPadding(jarak, 0, jarak, 0);
        tepi.addView(kolom);
        AlertDialog.Builder b = new AlertDialog.Builder(this)
                .setTitle("Alamat server Arunika Netra")
                .setMessage(salah == null ? "Isi alamat yang diberikan tim IT. Cukup sekali." : salah)
                .setView(tepi)
                .setOnCancelListener(d -> { if (alamat == null) finish(); }) // tombol kembali
                .setPositiveButton("Sambungkan", null);
        if (alamat != null) b.setNegativeButton("Batal", null);
        tanya = b.show();
        tanya.setCanceledOnTouchOutside(false);
        // dipasang setelah tampil supaya dialog tidak tertutup saat isiannya salah
        tanya.getButton(AlertDialog.BUTTON_POSITIVE).setOnClickListener(v -> {
            String baru = rapikan(kolom.getText().toString());
            if (baru == null) {
                kolom.setError("Contoh: it.perusahaan.com");
                return;
            }
            alamat = null; // disimpan setelah halamannya terbukti Arunika Netra
            tanya.dismiss();
            web.loadUrl(baru);
        });
    }

    private void alamatSalah(String url) {
        String host = Uri.parse(url).getAuthority();
        tanyaAlamat(host == null ? "" : host, "Server Arunika Netra tidak ditemukan di alamat ini. Periksa alamat dan internet HP ini.");
    }

    @Override
    protected void onSaveInstanceState(Bundle simpanan) {
        super.onSaveInstanceState(simpanan);
        web.saveState(simpanan);
    }

    @Override
    protected void onPause() {
        super.onPause();
        CookieManager.getInstance().flush(); // tetap login walau aplikasi langsung ditutup
    }

    @Override
    public void onBackPressed() {
        if (web.canGoBack()) web.goBack();
        else super.onBackPressed();
    }

    /** DownloadManager meminta ulang filenya lewat GET, jadi cookie sesi ikut dikirim. */
    private void unduh(String url, String ua, String lampiran, String mime) {
        Matcher m = NAMA_FILE.matcher(lampiran == null ? "" : lampiran);
        String nama = m.find() ? m.group(1) : URLUtil.guessFileName(url, lampiran, mime);
        // "Unduh backup sekarang" itu POST; file yang baru dibuat ada di GET /backup/{nama}
        if (url.endsWith("/backup")) url += "/" + nama;
        DownloadManager.Request r = new DownloadManager.Request(Uri.parse(url))
                .setTitle(nama)
                .setMimeType(mime)
                .addRequestHeader("Cookie", CookieManager.getInstance().getCookie(url))
                .addRequestHeader("User-Agent", ua)
                .setNotificationVisibility(DownloadManager.Request.VISIBILITY_VISIBLE_NOTIFY_COMPLETED)
                .setDestinationInExternalPublicDir(Environment.DIRECTORY_DOWNLOADS, nama);
        getSystemService(DownloadManager.class).enqueue(r);
        Toast.makeText(this, "Mengunduh " + nama + " ke folder Download", Toast.LENGTH_LONG).show();
    }

    @Override
    protected void onActivityResult(int kode, int hasil, Intent data) {
        if (pilihFile == null) return;
        pilihFile.onReceiveValue(WebChromeClient.FileChooserParams.parseResult(hasil, data));
        pilihFile = null;
    }

    private class PemilihFile extends WebChromeClient {
        @Override
        public boolean onShowFileChooser(WebView v, ValueCallback<Uri[]> balasan, FileChooserParams p) {
            if (pilihFile != null) pilihFile.onReceiveValue(null);
            pilihFile = balasan;
            // semua jenis file: .db tidak punya MIME di Android, dan server tetap memeriksa isinya
            startActivityForResult(new Intent(Intent.ACTION_GET_CONTENT).addCategory(Intent.CATEGORY_OPENABLE).setType("*/*"), 1);
            return true;
        }
    }

    private class Halaman extends WebViewClient {
        /** Selain alamat Arunika Netra, buka di aplikasi lain. */
        @Override
        public boolean shouldOverrideUrlLoading(WebView v, WebResourceRequest r) {
            Uri u = r.getUrl();
            if (alamat == null) return false; // masih mencoba alamat baru
            Uri kita = Uri.parse(alamat);
            if (kita.getScheme().equals(u.getScheme()) && kita.getAuthority().equals(u.getAuthority())) return false;
            try {
                startActivity(new Intent(Intent.ACTION_VIEW, u));
            } catch (ActivityNotFoundException e) {
                Toast.makeText(MainActivity.this, "Tidak ada aplikasi untuk membuka tautan ini", Toast.LENGTH_LONG).show();
            }
            return true;
        }

        /** Alamat baru disimpan hanya jika judul halamannya memang Arunika Netra, atau PantauIT di server sebelum 1.14.0. */
        @Override
        public void onPageFinished(WebView v, String url) {
            if (alamat != null || (tanya != null && tanya.isShowing())) return;
            v.evaluateJavascript("/(Arunika Netra|PantauIT)$/.test(document.title)", ya -> {
                Uri u = Uri.parse(url);
                if (alamat != null) return;
                if (!"true".equals(ya) || !"https".equals(u.getScheme())) {
                    alamatSalah(url);
                    return;
                }
                alamat = "https://" + u.getAuthority();
                getPreferences(MODE_PRIVATE).edit().putString("alamat", alamat).apply();
                v.clearHistory(); // tombol kembali tidak membuka alamat yang salah tadi
            });
        }

        @Override
        public void onReceivedSslError(WebView v, SslErrorHandler h, SslError e) {
            h.cancel();
            if (alamat == null) alamatSalah(e.getUrl());
        }

        @Override
        public void onReceivedError(WebView v, WebResourceRequest r, WebResourceError e) {
            if (!r.isForMainFrame() || isFinishing() || isDestroyed()) return;
            if (alamat == null) {
                alamatSalah(r.getUrl().toString());
                return;
            }
            new AlertDialog.Builder(MainActivity.this)
                    .setTitle("Tidak bisa terhubung")
                    .setMessage("Periksa internet HP ini, lalu coba lagi.")
                    .setPositiveButton("Coba lagi", (d, w) -> v.reload())
                    .setNegativeButton("Tutup", null)
                    .setNeutralButton("Ganti alamat", (d, w) -> tanyaAlamat(Uri.parse(alamat).getAuthority(), null))
                    .show();
        }
    }
}
