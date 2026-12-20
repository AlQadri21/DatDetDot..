$ErrorActionPreference = "Stop"

Write-Host "=== 1/3 Menjalankan unit test Rust ===" -ForegroundColor Cyan
cargo test --manifest-path src-tauri/Cargo.toml
if ($LASTEXITCODE -ne 0) {
    throw "Unit test gagal! Build dibatalkan."
}

Write-Host "`n=== 2/3 Membangun DatDetDot Release + Installer NSIS ===" -ForegroundColor Cyan
npx tauri build --bundles nsis
if ($LASTEXITCODE -ne 0) {
    throw "Build Tauri gagal!"
}

Write-Host "`n=== 3/3 Memisahkan hasil Portable dan Installer ===" -ForegroundColor Cyan
$portableDir = Join-Path $PSScriptRoot "dist-windows\portable"
$installerDir = Join-Path $PSScriptRoot "dist-windows\installer"

New-Item -ItemType Directory -Force -Path $portableDir, $installerDir | Out-Null

$portableDest = Join-Path $portableDir "DatDetDot.exe"
if (Test-Path $portableDest) {
    try {
        Remove-Item $portableDest -Force -ErrorAction Stop
    } catch {
        # If previous DatDetDot.exe is currently open, move it aside to TEMP so new build can be placed cleanly
        $aside = Join-Path $env:TEMP ("DatDetDot-prev-" + [guid]::NewGuid().ToString("N").Substring(0,8) + ".exe")
        Move-Item $portableDest $aside -Force
        Write-Host "  (Info: DatDetDot.exe lama masih terbuka, dipindahkan sementara agar versi baru bisa disalin)" -ForegroundColor Yellow
    }
}

$installerDest = Join-Path $installerDir "DatDetDot-Setup.exe"
if (Test-Path $installerDest) { Remove-Item $installerDest -Force }

$releaseExe = Join-Path $PSScriptRoot "src-tauri\target\release\datdetdot.exe"
if (-not (Test-Path $releaseExe)) {
    throw "File release tidak ditemukan: $releaseExe"
}
Copy-Item $releaseExe $portableDest -Force

$nsisDir = Join-Path $PSScriptRoot "src-tauri\target\release\bundle\nsis"
$setupExe = Get-ChildItem -Path $nsisDir -Filter "*-setup.exe" | Sort-Object LastWriteTime -Descending | Select-Object -First 1
if (-not $setupExe) {
    throw "Installer NSIS tidak ditemukan di: $nsisDir"
}
Copy-Item $setupExe.FullName $installerDest -Force

$pInfo = Get-Item (Join-Path $portableDir "DatDetDot.exe")
$iInfo = Get-Item (Join-Path $installerDir "DatDetDot-Setup.exe")

Write-Host "`n=== SELESAI! Hasil siap dibagikan ===" -ForegroundColor Green
Write-Host ("  [PORTABLE]  {0} ({1:N2} MB)" -f $pInfo.FullName, ($pInfo.Length / 1MB))
Write-Host ("  [INSTALLER] {0} ({1:N2} MB)" -f $iInfo.FullName, ($iInfo.Length / 1MB))
