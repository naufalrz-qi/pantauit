package id.pantauit.agent;

import android.annotation.SuppressLint;
import android.app.Activity;
import android.app.AlertDialog;
import android.content.ActivityNotFoundException;
import android.content.Intent;
import android.content.SharedPreferences;
import android.net.Uri;
import android.os.Bundle;
import android.os.PowerManager;
import android.provider.Settings;
import android.text.InputType;
import android.view.View;
import android.widget.Button;
import android.widget.EditText;
import android.widget.LinearLayout;
import android.widget.ScrollView;
import android.widget.TextView;
import android.widget.Toast;

/** Satu layar: form pendaftaran, atau status setelah terdaftar. */
public class LayarAgent extends Activity {
    private LinearLayout isi;
    /** disimpan di sini karena SharedPreferences hanya memegang pendengarnya lewat weak reference */
    private final SharedPreferences.OnSharedPreferenceChangeListener pendengar = (d, kunci) -> runOnUiThread(this::tampilkan);

    @Override
    protected void onCreate(Bundle simpanan) {
        super.onCreate(simpanan);
        int tepi = (int) (20 * getResources().getDisplayMetrics().density);
        isi = new LinearLayout(this);
        isi.setOrientation(LinearLayout.VERTICAL);
        isi.setPadding(tepi, tepi, tepi, tepi);
        ScrollView gulir = new ScrollView(this);
        gulir.setFitsSystemWindows(true);
        gulir.addView(isi);
        setContentView(gulir);
    }

    @Override
    protected void onStart() {
        super.onStart();
        Lapor.data(this).registerOnSharedPreferenceChangeListener(pendengar);
        tampilkan(); // juga setelah kembali dari dialog izin baterai
    }

    @Override
    protected void onStop() {
        Lapor.data(this).unregisterOnSharedPreferenceChangeListener(pendengar);
        super.onStop();
    }

    private boolean terdaftarTampil;

    private void tampilkan() {
        SharedPreferences d = Lapor.data(this);
        boolean terdaftar = d.contains("token");
        if (!terdaftar && !terdaftarTampil && isi.getChildCount() > 0) return; // jangan menghapus isian yang sedang diketik
        terdaftarTampil = terdaftar;
        isi.removeAllViews();
        teks("Agent Arunika Netra", 22);
        if (terdaftar) status(d);
        else form(d);
    }

    private void form(SharedPreferences d) {
        teks("Melaporkan kondisi perangkat ini ke tim IT: nama, model, versi Android, IP address, RAM, dan sisa penyimpanan. "
                + "Lokasi, foto, chat, dan aplikasi tidak dibaca.", 15);
        EditText alamat = kolom("Alamat server, misalnya it.perusahaan.com", InputType.TYPE_TEXT_VARIATION_URI);
        alamat.setText(d.getString("alamat", ""));
        EditText kode = kolom("Kode pendaftaran cabang", InputType.TYPE_TEXT_FLAG_CAP_CHARACTERS);
        EditText seri = kolom("Nomor seri (opsional)", InputType.TYPE_TEXT_FLAG_CAP_CHARACTERS);
        teks("Isi nomor seri jika perangkat ini sudah tercatat di Arunika Netra, supaya ditautkan ke aset yang sama.", 13);
        Button b = tombol("Daftarkan");
        TextView pesan = teks("", 15);
        b.setOnClickListener(v -> {
            String a = Lapor.rapikan(alamat.getText().toString());
            if (a == null) {
                alamat.setError("Contoh: it.perusahaan.com");
                return;
            }
            String k = kode.getText().toString().trim();
            if (k.isEmpty()) {
                kode.setError("Lihat di halaman cabang Arunika Netra");
                return;
            }
            b.setEnabled(false);
            pesan.setText("Mendaftarkan ...");
            new Thread(() -> {
                String gagal = Lapor.daftar(getApplicationContext(), a, k, seri.getText().toString().trim());
                runOnUiThread(() -> {
                    b.setEnabled(true);
                    if (gagal != null) pesan.setText(gagal);
                    else if (!hematBateraiMati() && !isFinishing()) mintaBaterai();
                });
            }).start();
        });
    }

    private void status(SharedPreferences d) {
        teks("Terdaftar di " + Uri.parse(d.getString("alamat", "")).getAuthority(), 15);
        teks(d.getString("status", "Mengirim laporan pertama ..."), 15);
        if (!hematBateraiMati()) {
            teks("Izinkan aplikasi ini berjalan di latar belakang. Tanpa izin itu, perangkat tampak mati di Arunika Netra saat layarnya mati.", 15);
            tombol("Izinkan di latar belakang").setOnClickListener(v -> mintaBaterai());
        }
        tombol("Kirim laporan sekarang").setOnClickListener(v -> {
            v.setEnabled(false); // layar digambar ulang setelah statusnya berubah
            new Thread(() -> Lapor.lapor(getApplicationContext())).start();
        });
        tombol("Hapus pendaftaran").setOnClickListener(v -> new AlertDialog.Builder(this)
                .setTitle("Hapus pendaftaran?")
                .setMessage("Perangkat ini berhenti melapor ke Arunika Netra.")
                .setPositiveButton("Hapus", (x, y) -> Lapor.berhenti(getApplicationContext()))
                .setNegativeButton("Batal", null)
                .show());
    }

    private boolean hematBateraiMati() {
        return getSystemService(PowerManager.class).isIgnoringBatteryOptimizations(getPackageName());
    }

    /** Dilarang untuk aplikasi umum di Play Store; aplikasi ini dibagikan sendiri dan memang harus melapor terus. */
    @SuppressLint("BatteryLife")
    private void mintaBaterai() {
        try {
            startActivity(new Intent(Settings.ACTION_REQUEST_IGNORE_BATTERY_OPTIMIZATIONS, Uri.parse("package:" + getPackageName())));
        } catch (ActivityNotFoundException e) { // sebagian TV dan box
            Toast.makeText(this, "Perangkat ini tidak punya layar izinnya. Jika nanti tampak mati, matikan penghemat baterai di Setelan.", Toast.LENGTH_LONG).show();
        }
    }

    private void tambah(View v) {
        LinearLayout.LayoutParams p = new LinearLayout.LayoutParams(LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT);
        p.topMargin = (int) (12 * getResources().getDisplayMetrics().density);
        isi.addView(v, p);
    }

    private TextView teks(String s, int sp) {
        TextView t = new TextView(this);
        t.setText(s);
        t.setTextSize(sp);
        tambah(t);
        return t;
    }

    private EditText kolom(String petunjuk, int jenis) {
        EditText e = new EditText(this);
        e.setHint(petunjuk);
        e.setSingleLine();
        e.setInputType(InputType.TYPE_CLASS_TEXT | InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS | jenis);
        tambah(e);
        return e;
    }

    private Button tombol(String s) {
        Button b = new Button(this);
        b.setText(s);
        tambah(b);
        return b;
    }
}
