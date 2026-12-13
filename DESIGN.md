# DESIGN.md: KunciNFC

## Identitas Produk
- Nama Aplikasi: KunciNFC
- Platform: Android Native (100% dibangun dengan Rust melalui `egui`, `eframe`, `android-activity`, dan jembatan JNI ke Android NFC & `HostApduService`)
- Pengguna Utama: Penghuni apartemen dan perumahan yang menyimpan cadangan data kartu akses NFC di ponsel, menggunakan ponsel sebagai kartu akses (Host Card Emulation / HCE), atau menggandakan data tersimpan ke kartu fisik cadangan kosong.
- Bahasa Antarmuka: Bahasa Indonesia yang lugas, teknis bila diperlukan, tanpa jargon pemasaran.

## Design Read & Dials
Reading this as: mobile NFC access-card vault, cloner, and HCE emulator for apartment and housing-gate residents, in a utilitarian hardware style, dial ENERGY 2 / RHYTHM 2 / MOTION 1.

- ENERGY: 2 (Tegas dan terukur seperti perangkat keras pembaca akses fisik, tidak steril namun bebas dekorasi berlebihan)
- RHYTHM: 2 (Struktur konsisten dengan variasi komposisi yang disengaja antara plakat kartu aktif, daftar kartu tersimpan, meja kerja baca/tulis, dan tabel diagnostik)
- MOTION: 1 (Hanya umpan balik sentuh, fokus papan ketik, dan pergantian status instan tanpa animasi berulang tanpa henti)

## Palet Warna & Tema (Terverifikasi WCAG AA)
Aplikasi wajib menyediakan mode Terang dan Gelap dengan tombol pengalih langsung di bilah atas yang berfungsi penuh pada kedua mode. Palet dibatasi pada permukaan netral hangat dan satu warna aksen tembaga kumparan antena NFC.

### Mode Terang (Warm Paper Hardware)
- Latar Dasar (`bg_base`): `#F5F2EB`
- Permukaan Plakat & Panel (`bg_surface`): `#FFFFFF`
- Permukaan Cekung / Data Hex (`bg_recessed`): `#EAE5DA`
- Teks Utama (`text_primary`): `#1C1B18` (kontras 15.40:1 di latar dasar, 17.22:1 di permukaan)
- Teks Sekunder (`text_secondary`): `#524E46` (kontras 7.40:1 di latar dasar, 6.59:1 di area cekung)
- Garis Batas Komponen (`border_strong`): `#787268` (kontras 4.26:1 hingga 4.77:1, melampaui syarat 3.0:1 non-teks)
- Aksen Utama Kumparan Tembaga (`accent_copper`): `#B84314` dengan teks `#FFFFFF` (kontras 5.45:1)
- Status Berhasil (selalu disertai teks): `#1B6B3A` di `#FFFFFF` (6.54:1)
- Status Peringatan (selalu disertai teks): `#8A4B08` di `#FFFFFF` (6.79:1)
- Status Galat (selalu disertai teks): `#A61E22` di `#FFFFFF` (7.42:1)

### Mode Gelap (Charcoal Field Reader)
- Latar Dasar (`bg_base`): `#141413`
- Permukaan Plakat & Panel (`bg_surface`): `#1F1E1C`
- Permukaan Cekung / Data Hex (`bg_recessed`): `#292724`
- Teks Utama (`text_primary`): `#F2EFE9` (kontras 16.06:1 di latar dasar, 14.51:1 di permukaan)
- Teks Sekunder (`text_secondary`): `#B8B2A6` (kontras 8.74:1 di latar dasar, 7.06:1 di area cekung)
- Garis Batas Komponen (`border_strong`): `#8A8479` (kontras 4.49:1 hingga 4.97:1, melampaui syarat 3.0:1 non-teks)
- Aksen Utama Kumparan Tembaga (`accent_copper`): `#EE7A48` dengan teks `#141413` (kontras 6.59:1)
- Status Berhasil (selalu disertai teks): `#5CD68D` di `#1F1E1C` (9.09:1)
- Status Peringatan (selalu disertai teks): `#F5B553` di `#1F1E1C` (9.21:1)
- Status Galat (selalu disertai teks): `#FF8080` di `#1F1E1C` (6.86:1)

## Motif Identitas & Ikon
- Motif Identitas: Proporsi plakat kartu fisik ISO/IEC 7810 ID-1 dengan penanda sudut geometris kumparan tembaga dan nomor UID heksadesimal berformat kelompok byte (`04 : A2 : 9C : 11`).
- Ikon Aplikasi (`KunciNFC`): Siluet geometris kartu persegi panjang dengan tiga busur gelombang induksi NFC berwarna tembaga sesuai pilihan pengguna.

## Struktur Navigasi (3 Tab Bawah Fungsional)
1. Dompet Kartu: Menampilkan satu plakat kartu aktif untuk emulasi HCE di bagian atas (titik fokus utama layar) diikuti daftar kartu tersimpan dengan filter kategori (`Semua`, `Apartemen`, `Gerbang`), detail dump memori, serta aksi aktifkan/ubah/hapus.
2. Pindai & Tulis: Meja kerja dua mode nyata, yaitu `Baca Kartu Asli` (membaca UID, ATQA, SAK, NDEF, sektor MIFARE Classic dengan kunci standar/kustom, halaman Ultralight, dan profil ISO-DEP) serta `Tulis ke Kartu Cadangan` (menyalin profil kartu tersimpan ke kartu/stiker NFC kosong seperti CUID/Gen2 atau NTAG).
3. Diagnostik & Pengaturan: Pemeriksaan jujur kapabilitas perangkat keras NFC ponsel (status adaptor NFC, dukungan HCE, analisis apakah kartu apartemen/gerbang berbasis ISO-DEP/NDEF yang bisa langsung diemulasikan HP atau kartu UID-only Layer 3 yang memerlukan pendaftaran AID/penulisan kartu fisik cadangan), log lalu lintas APDU nyata, pengalih tema, serta ekspor/impor cadangan brankas JSON.

## Alasan Keputusan Desain Satu Baris (R-31)
- Warna: Kertas hangat dan arang merepresentasikan permukaan fisik kartu akses PVC matte, sedangkan oranye-tembaga melambangkan lilitan antena tembaga NFC dan hanya dipakai pada aksi sinyal utama.
- Tata Letak: Setiap layar disusun mengelilingi satu keputusan fisik pengguna saat berada di depan pembaca pintu apartemen atau palang gerbang perumahan.
- Tipografi: Huruf sans-serif proporsional menjaga keterbacaan instruksi Bahasa Indonesia saat berjalan, sementara huruf monospace dikhususkan bagi byte heksadesimal UID, blok sektor, dan APDU agar sejajar vertikal.
- Jarak & Ukuran Sentuh: Skala ruang 8/12/16/24dp dengan area sentuh minimal 48x48dp dan jeda antar-tombol minimal 8dp mencegah salah tekan saat dioperasikan satu tangan.
- Penggunaan Kartu Visual: Wadah menyerupai kartu hanya dipakai untuk objek kartu NFC nyata, sedangkan pengaturan, diagnostik, dan log APDU memakai baris daftar datar agar hierarki objek tetap jelas.
- Radius Sudut: Radius `12dp` khusus plakat kartu fisik (mengikuti sudut kartu ID-1), `6dp` untuk tombol dan kolom input, serta `4dp` untuk label protokol teknis, menghindari bentuk kapsul seragam.
- Bayangan & Cahaya: Seluruh elemen dibuat datar kecuali satu tingkat bayangan tipis pada plakat kartu yang sedang aktif diemulasikan untuk menandai kartu tersebut diangkat ke antena NFC.
