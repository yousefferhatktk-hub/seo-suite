# Creates the key that signs the Android APK. Run once and keep the folder safe:
# phones only accept updates signed with the same key.
$ErrorActionPreference = 'Stop'
$dir = Join-Path ([Environment]::GetFolderPath('MyDocuments')) 'seo-suite-android-anahtar'
if (Test-Path $dir) { Write-Host "Anahtar zaten var, yenisi yapilmadi: $dir"; exit 1 }
# git.exe may be found in cmd\ or mingw64\bin\, so look in every folder above it.
$openssl = $null
$p = Split-Path (Get-Command git).Source
while ($p -and -not $openssl) {
    $c = Join-Path $p 'usr\bin\openssl.exe'
    if (Test-Path $c) { $openssl = $c }
    $p = Split-Path $p
}
if (-not $openssl) { Write-Host 'Git for Windows icindeki openssl bulunamadi.'; exit 1 }
$bytes = New-Object byte[] 24
[Security.Cryptography.RandomNumberGenerator]::Create().GetBytes($bytes)
$env:SEO_KEY_PASS = [BitConverter]::ToString($bytes).Replace('-', '')
New-Item -ItemType Directory $dir | Out-Null
$ErrorActionPreference = 'Continue'
& $openssl req -x509 -newkey rsa:3072 -sha256 -days 10950 -subj '/CN=SEO Suite' -keyout "$dir\key.pem" -out "$dir\cert.pem" -passout env:SEO_KEY_PASS
if ($LASTEXITCODE -eq 0) { & $openssl pkcs12 -export -name seosuite -inkey "$dir\key.pem" -in "$dir\cert.pem" -out "$dir\release.p12" -passin env:SEO_KEY_PASS -passout env:SEO_KEY_PASS }
if ($LASTEXITCODE -ne 0) { Write-Host 'Anahtar olusturulamadi.'; exit 1 }
Remove-Item "$dir\key.pem", "$dir\cert.pem"
[IO.File]::WriteAllText("$dir\ANDROID_KEYSTORE_B64.txt", [Convert]::ToBase64String([IO.File]::ReadAllBytes("$dir\release.p12")))
[IO.File]::WriteAllText("$dir\ANDROID_KEYSTORE_PASSWORD.txt", $env:SEO_KEY_PASS)
Remove-Item Env:\SEO_KEY_PASS
Write-Host "Hazir: $dir"
Write-Host 'Iki .txt dosyasinin icerigini GitHub > Settings > Secrets and variables > Actions altina ayni adlarla ekle.'
Write-Host 'Bu klasoru yedekle ve kimseyle paylasma.'
