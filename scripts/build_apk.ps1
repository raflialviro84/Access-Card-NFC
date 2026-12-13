param(
    [switch]$Release = $true
)

$ErrorActionPreference = "Stop"
$ProjectRoot = Split-Path -Parent $PSScriptRoot
Set-Location $ProjectRoot

$env:PATH = "$HOME\.cargo\bin;$HOME\scoop\apps\mingw\current\bin;$HOME\scoop\shims;$env:PATH"
if (-not $env:JAVA_HOME -or -not (Test-Path "$env:JAVA_HOME\bin\javac.exe")) {
    $env:JAVA_HOME = "D:\jdk-21.0.10"
}
$SdkRoot = if ($env:ANDROID_HOME -and (Test-Path $env:ANDROID_HOME)) {
    $env:ANDROID_HOME
} else {
    "$env:LOCALAPPDATA\Android\Sdk"
}

$env:ANDROID_HOME = $SdkRoot
$env:ANDROID_SDK_ROOT = $SdkRoot
$NdkDir = Get-ChildItem "$SdkRoot\ndk" -Directory | Sort-Object Name -Descending | Select-Object -First 1
if (-not $NdkDir) {
    throw "Android NDK tidak ditemukan di $SdkRoot\ndk"
}
$env:ANDROID_NDK_HOME = $NdkDir.FullName

$BuildToolsDir = Get-ChildItem "$SdkRoot\build-tools" -Directory | Sort-Object Name -Descending | Select-Object -First 1
if (-not $BuildToolsDir) {
    throw "Android build-tools tidak ditemukan di $SdkRoot\build-tools"
}
$Bt = $BuildToolsDir.FullName
$AndroidJar = "$SdkRoot\platforms\android-34\android.jar"
if (-not (Test-Path $AndroidJar)) {
    throw "Platform android-34 tidak ditemukan di $AndroidJar"
}

$OutDir = Join-Path $ProjectRoot "target\android-apk"
$JniLibsDir = Join-Path $ProjectRoot "android\app\src\main\jniLibs"
$ClassesDir = Join-Path $OutDir "classes"
$DexDir = Join-Path $OutDir "dex"
$ResZip = Join-Path $OutDir "compiled_res.zip"
$UnalignedApk = Join-Path $OutDir "kuncinfc-unaligned.apk"
$AlignedApk = Join-Path $OutDir "kuncinfc-aligned.apk"
$DistDir = Join-Path $ProjectRoot "dist"
$FinalApk = Join-Path $DistDir "KunciNFC-v1.0.0.apk"

if (Test-Path $OutDir) { Remove-Item -Recurse -Force $OutDir }
New-Item -ItemType Directory -Force -Path $OutDir, $ClassesDir, $DexDir, $JniLibsDir, $DistDir | Out-Null

Write-Host "[1/5] Mengompilasi pustaka Rust native (arm64-v8a & x86_64) melalui cargo-ndk..."
if ($Release) {
    cargo ndk -t arm64-v8a -t x86_64 --platform 26 -o $JniLibsDir build --lib --release
} else {
    cargo ndk -t arm64-v8a -t x86_64 --platform 26 -o $JniLibsDir build --lib
}
if ($LASTEXITCODE -ne 0) { throw "Kompilasi Rust cargo-ndk gagal." }

Write-Host "[2/5] Mengompilasi sumber daya XML & ikon vektor menggunakan AAPT2..."
$Aapt2 = Join-Path $Bt "aapt2.exe"
$ResDir = Join-Path $ProjectRoot "android\app\src\main\res"
$Manifest = Join-Path $ProjectRoot "android\app\src\main\AndroidManifest.xml"

& $Aapt2 compile --dir $ResDir -o $ResZip
if ($LASTEXITCODE -ne 0) { throw "AAPT2 compile gagal." }

& $Aapt2 link -I $AndroidJar --manifest $Manifest -R $ResZip --java (Join-Path $OutDir "gen") --auto-add-overlay -o $UnalignedApk
if ($LASTEXITCODE -ne 0) { throw "AAPT2 link gagal." }

Write-Host "[3/5] Mengompilasi pengait OS Android (NativeActivity & HostApduService) ke DEX..."
$Javac = Join-Path $env:JAVA_HOME "bin\javac.exe"
$JavaSrcRoot = Join-Path $ProjectRoot "android\app\src\main\java\id\kuncinfc\app"
$GenR = Get-ChildItem (Join-Path $OutDir "gen") -Recurse -Filter "*.java" | ForEach-Object { $_.FullName }
$JavaFiles = @(
    (Join-Path $JavaSrcRoot "NfcBridge.java"),
    (Join-Path $JavaSrcRoot "MainActivity.java"),
    (Join-Path $JavaSrcRoot "KunciHostApduService.java")
) + $GenR

& $Javac -source 17 -target 17 -Xlint:-options -cp $AndroidJar -d $ClassesDir $JavaFiles
if ($LASTEXITCODE -ne 0) { throw "javac gagal." }

$JarExe = Join-Path $env:JAVA_HOME "bin\jar.exe"
$ClassesJar = Join-Path $OutDir "app_classes.jar"
& $JarExe --create --file $ClassesJar -C $ClassesDir .
if ($LASTEXITCODE -ne 0) { throw "jar gagal." }

$D8 = Join-Path $Bt "d8.bat"
& $D8 --lib $AndroidJar --min-api 26 --output $DexDir $ClassesJar
if ($LASTEXITCODE -ne 0) { throw "d8 gagal." }

Write-Host "[4/5] Mengemas classes.dex dan libkuncinfc.so ke dalam paket APK..."
Add-Type -AssemblyName System.IO.Compression
Add-Type -AssemblyName System.IO.Compression.FileSystem

$Zip = [System.IO.Compression.ZipFile]::Open($UnalignedApk, [System.IO.Compression.ZipArchiveMode]::Update)
try {
    [System.IO.Compression.ZipFileExtensions]::CreateEntryFromFile(
        $Zip,
        (Join-Path $DexDir "classes.dex"),
        "classes.dex",
        [System.IO.Compression.CompressionLevel]::Optimal
    ) | Out-Null

    foreach ($abi in @("arm64-v8a", "x86_64")) {
        $soPath = Join-Path $JniLibsDir "$abi\libkuncinfc.so"
        if (Test-Path $soPath) {
            [System.IO.Compression.ZipFileExtensions]::CreateEntryFromFile(
                $Zip,
                $soPath,
                "lib/$abi/libkuncinfc.so",
                [System.IO.Compression.CompressionLevel]::Optimal
            ) | Out-Null
        }
    }
} finally {
    $Zip.Dispose()
}

Write-Host "[5/5] Meratakan batas halaman (zipalign) dan menandatangani APK (apksigner v2/v3)..."
$ZipAlign = Join-Path $Bt "zipalign.exe"
& $ZipAlign -f -p 4 $UnalignedApk $AlignedApk
if ($LASTEXITCODE -ne 0) { throw "zipalign gagal." }

$Keystore = Join-Path $HOME ".android\debug.keystore"
if (-not (Test-Path $Keystore)) {
    $Keytool = Join-Path $env:JAVA_HOME "bin\keytool.exe"
    New-Item -ItemType Directory -Force -Path (Split-Path $Keystore) | Out-Null
    & $Keytool -genkeypair -v -keystore $Keystore -storepass android -alias androiddebugkey -keypass android -keyalg RSA -keysize 2048 -validity 10000 -dname "CN=Android Debug,O=Android,C=ID"
}

$ApkSigner = Join-Path $Bt "apksigner.bat"
& $ApkSigner sign --ks $Keystore --ks-key-alias androiddebugkey --ks-pass pass:android --key-pass pass:android --out $FinalApk $AlignedApk
if ($LASTEXITCODE -ne 0) { throw "apksigner gagal." }

& $ApkSigner verify --verbose $FinalApk
if ($LASTEXITCODE -ne 0) { throw "Verifikasi tanda tangan APK gagal." }

$SizeMB = [math]::Round((Get-Item $FinalApk).Length / 1MB, 2)
Write-Host "APK Siap Dipasang: $FinalApk ($SizeMB MB)"
