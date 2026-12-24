import id.pantauit.agent.Lapor;

/** Dijalankan android\bangun.ps1 setiap kali APK agent dibangun. */
class TesLapor {
    public static void main(String[] a) {
        String[][] alamat = {
            {"it.contoh.com", "https://it.contoh.com"},
            {"  IT.Contoh.com/login?x=1 ", "https://it.contoh.com"},
            {"https://it.contoh.com:8443/", "https://it.contoh.com:8443"},
            {"http://it.contoh.com", null},
            {"file:///data/x", null},
            {"it.contoh.com@jahat.com", null},
            {"it contoh.com", null},
            {"", null},
        };
        for (String[] t : alamat) sama(t[0], Lapor.rapikan(t[0]), t[1]);
        sama("kosong", Lapor.teks("  ", 5), null);
        sama("null", Lapor.teks(null, 5), null);
        sama("dipotong", Lapor.teks(" Galaxy A9 ", 6), "Galaxy");
        sama("emoji utuh", Lapor.teks("HP😀😀", 3), "HP😀");
    }

    private static void sama(String nama, String hasil, String harus) {
        if (!java.util.Objects.equals(hasil, harus)) throw new AssertionError(nama + " -> " + hasil);
    }
}
