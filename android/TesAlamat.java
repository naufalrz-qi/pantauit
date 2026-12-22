import id.pantauit.app.MainActivity;

/** Dijalankan bangun.ps1 setiap kali APK dibangun. */
class TesAlamat {
    public static void main(String[] a) {
        String[][] tes = {
            {"it.contoh.com", "https://it.contoh.com"},
            {"  IT.Contoh.com/login?x=1 ", "https://it.contoh.com"},
            {"https://it.contoh.com:8443/", "https://it.contoh.com:8443"},
            {"http://it.contoh.com", null},
            {"javascript:alert(1)", null},
            {"file:///data/x", null},
            {"it.contoh.com@jahat.com", null},
            {"it contoh.com", null},
            {"", null},
        };
        for (String[] t : tes) {
            String hasil = MainActivity.rapikan(t[0]);
            if (!java.util.Objects.equals(hasil, t[1])) throw new AssertionError(t[0] + " -> " + hasil);
        }
    }
}
