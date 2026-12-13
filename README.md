# KunciNFC

Aplikasi Android untuk menyimpan cadangan data kartu akses NFC apartemen dan gerbang perumahan ke ponsel, mengaktifkan emulasi kartu langsung dari ponsel (Host Card Emulation / HCE), serta menyalin data kartu tersimpan ke kartu fisik cadangan kosong (CUID Gen2 atau NTAG). Seluruh logika protokol NFC, kriptografi brankas, mesin APDU ISO 7816-4, jembatan JNI, dan antarmuka grafis ditulis dalam bahasa Rust.

## Arsitektur Rust Penuh
- `src/core/chip.rs`: Identifikasi jenis IC kartu akses dari parameter ATQA, SAK, panjang UID, dan analisis jujur kapabilitas emulasi HCE ponsel dibanding duplikasi fisik.
- `src/core/mifare.rs`: Struktur dump sektor dan blok 16-byte MIFARE Classic 1K/4K, halaman 4-byte MIFARE Ultralight/NTAG, kamus kunci standar publik, validator bit akses trailer sektor agar tidak mengunci kartu cadangan secara tidak sengaja, serta pembangun Blok 0 CUID otomatis dengan perhitungan checksum XOR BCC.
- `src/core/ndef.rs`: Parser dan enkoder biner pesan NFC Forum NDEF (Teks, URI, MIME, Eksternal).
- `src/core/hce.rs`: Mesin status ISO/IEC 7816-4 dan NFC Forum Type 4 Tag (`AID D2760000850101` dan `AID Kustom F04B554E434901`) beserta aturan respons APDU kustom dan pencatatan log APDU.
- `src/core/vault.rs`: Penyimpanan brankas lokal atomik dan ekspor/impor paket cadangan terenkripsi ChaCha20-Poly1305 (`.knfc`).
- `src/jni_bridge.rs`: Pengendali JNI Rust langsung ke API `android.nfc.NfcAdapter`, `CardEmulation`, `NfcA`, `IsoDep`, `MifareClassic`, `MifareUltralight`, `Ndef`, dan `NdefFormatable`.
- `src/ui/`: Antarmuka pengguna native berbasis `egui` + `eframe` + `android-activity` dengan desain Utilitarian Hardware (`DESIGN.md`), tema Terang dan Gelap terverifikasi WCAG AA, serta tiga tab utama (`Dompet Kartu`, `Pindai & Tulis`, `Diagnostik & Pengaturan`).

## Cara Pemakaian Nyata untuk Apartemen & Gerbang Perumahan
1. **Simpan Kartu Asli ke Ponsel**: Buka tab `Pindai & Tulis`, pilih `Baca Kartu Asli`, tekan `Mulai Pindai Kartu`, lalu tempelkan kartu akses apartemen atau gerbang pada bagian belakang ponsel selama 2 sampai 3 detik hingga seluruh sektor terbaca, kemudian tekan `Simpan ke Dompet Kartu`.
2. **Gunakan Ponsel Sebagai Kartu (Emulasi HCE)**: Pada tab `Dompet Kartu`, tekan `Aktifkan di HP` pada kartu pilihan Anda. Untuk sistem pintu pembaca pintar berbasis ISO-DEP / NDEF (Layer 4) atau sistem gedung yang mengizinkan pendaftaran kartu akses baru, buka kunci layar ponsel dan tempelkan ponsel ke pembaca pintu.
3. **Buat Kartu Fisik Cadangan (Untuk Pembaca UID Layer 3 MIFARE Classic)**: Banyak pembaca palang gerbang perumahan dan lift apartemen generasi lama hanya memeriksa UID statis 4-byte Layer 3. Karena firmware NFC Android tanpa akses root selalu mengacak UID Layer 3 demi keamanan sistem operasi, gunakan tab `Pindai & Tulis` -> `Tulis ke Kartu Cadangan`, aktifkan opsi `Salin UID 4-byte ke Blok 0 (khusus kartu kosong CUID / Gen2)`, lalu tempelkan kartu atau stiker CUID 13.56 MHz kosong untuk mencetak kartu cadangan fisik yang identik dengan kartu asli Anda.

## Perintah Build & Pengujian
### 1. Jalankan Pengujian Unit & Verifikasi Antarmuka (Host)
```powershell
cargo test
```

### 2. Jalankan Pratinjau & Simulator Perangkat Keras di Desktop
```powershell
cargo run
```

### 3. Kompilasi Paket APK Android Siap Pasang
```powershell
powershell -ExecutionPolicy Bypass -File .\scripts\build_apk.ps1
```
Hasil paket APK bertanda tangan tersimpan di `dist\KunciNFC-v1.0.0.apk`.

### 4. Pasang APK ke Ponsel Android via ADB
```powershell
adb install -r .\dist\KunciNFC-v1.0.0.apk
```
