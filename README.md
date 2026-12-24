# SEO Suite

Google, Bing ve Yandex için sıralama takip ve SEO aracı. Rust + Tauri ile yazılmış Windows programı.

## Kurulum

[Releases](../../releases/latest) sayfasından en son `SEO Suite_x.y.z_x64-setup.exe` dosyasını indirip çalıştır.
Windows "bilinmeyen yayıncı" uyarısı verirse **Ek bilgi → Yine de çalıştır** de (kurulum dosyası imzasız).

**Android (7.0+):** aynı sayfadan `SEO-Suite_x.y.z.apk` dosyasını telefona indirip aç; Android sorarsa tarayıcıya "bilinmeyen uygulama yükleme" izni ver.
Telefonda sıralama taraması API ile çalışır (DataForSEO / Yandex); ücretsiz tarayıcı taraması, proxy ve sistem tepsisi yalnızca Windows'ta var. Zamanlama ve izleme uygulama açıkken çalışır. Telefon ve bilgisayar verileri ayrıdır.

## Kullanım

1. **+ Yeni proje**: site adresi (ör. `www.asdsad.com`), rakip siteler, ülke, dil, şehir ve arama motorlarını seç.
2. **Kelime ekle**: her satıra bir anahtar kelime.
3. **Tümünü tara**: her kelime için Google, Bing ve Yandex'te ilk 100 sonuç taranır.
   Tabloda en iyi sıra, sayfa numarası, önceki taramaya göre değişim (▲▼) ve sitenin birden fazla çıktığı yerler (+N) görünür.
4. Bir satıra tıkla: sitenin tüm sıraları ve URL'leri, sıralama grafiği ve taranan tüm sonuçlar.

## Araçlar

| Sekme | Ne yapar | Ücret |
|---|---|---|
| Genel bakış | Açılış ekranı: görünürlük, ortalama sıra, ilk 10, site sağlığı, güvenlik notu, erişilebilirlik, SSL ve alan adı kartları; motor bazında görünürlük grafiği; öncelikli işler; son taramada yükselen/düşen kelimeler; 4–20. sıradaki fırsat kelimeleri; 24 saatlik erişilebilirlik çubuğu | Ücretsiz |
| Aksiyon planı | Sıralama, site denetimi, site istihbaratı ve yönlendirme kontrollerinden çıkan tüm işler; Kritik / Önemli / İyileştirme önceliği, nerede olduğu, nasıl düzeltileceği ve kopyalanabilir .htaccess / nginx / DNS satırları; yapıldı işareti, Markdown olarak kaydetme; isteğe bağlı Claude yapay zekâ yorumu (Ayarlar'a Claude API anahtarı) | Ücretsiz (AI yorumu ücretli API) |
| Site istihbaratı | DNS (NS, MX, SPF, DMARC, CAA, IPv6), alan adı yaşı ve bitişi (RDAP), SSL sertifikası, http→https, karışık içerik, güvenlik başlıkları, yanıt süresi ve sıkıştırma, Google Safe Browsing + oltalama/zararlı yazılım listeleri, alt alan adları ve sahipsiz CNAME'ler (crt.sh), Tranco sırası, ilk arşiv tarihi, teknoloji tespiti; kendi sitende açık .git/.env/yedek/phpinfo kontrolü; 0–100 puan ve not; rakiplerle karşılaştırma | Ücretsiz (Safe Browsing için Google API anahtarı) |
| İzleme | Program açıkken siteyi her N dakikada kontrol eder, çökünce ve düzelince Windows/Telegram/e-posta bildirimi; her gün site istihbaratını yeniler, SSL bitiyorsa, kara listeye girdiyse, açık dosya veya sahipsiz alt alan adı çıktıysa haber verir | Ücretsiz |
| Sıralama | Google, Bing, Yandex ilk 100 veya ilk 200 (Ayarlar); çoklu şehir (proje ayarında ek şehirler, her biri ayrı taranır; şehir seçici ve "Şehirleri karşılaştır" tablosu); "Sayfalar" görünümü: siteyi tarar, her iç sayfanın hangi kelimede kaçıncı olduğunu gösterir, takipte olmayan sayfalar için başlık/H1'den kelime önerip tek tıkla takibe ekler, iç linki olmayan ama sıralamada çıkan sayfaları işaretler; tüm sıralar, rakipler, ▲▼ değişim, grafik, Excel/PDF rapor | Ücretsiz (tarayıcı) veya API |
| Rakipler | Son taramaya göre görünürlük payı (sıraya göre tahmini tıklama payı), rakibin ilk 10'da olup senin olmadığın kelimeler, kanibalizasyon (aynı kelimede birden fazla kendi sayfan) | Ücretsiz (önce tara) |
| Teknik araçlar | Yönlendirme zinciri (sitenin http/https, www'li/www'siz 4 hali tek adrese gidiyor mu), robots.txt test (Googlebot/Bingbot için yol açık mı, sitemap var mı), Google sonuç önizlemesi (başlık/açıklama piksel genişliği) | Ücretsiz |
| Kelime araştırma | Google/Bing/Yandex otomatik tamamlama + harf genişletme; isteğe bağlı Google Ads hacim/CPC/rekabet, zorluk (DataForSEO) ve Yandex Wordstat | Öneriler ücretsiz, metrikler ücretli |
| Backlink analizi | Özet, backlink listesi (canlı/yeni/kaybedilen), referans domainler, anchor metinleri, rakiplerde olup sende olmayan link fırsatları | DataForSEO |
| Backlinklerim | Aldığın linkleri girersin; sayfa hâlâ link veriyor mu, dofollow mu kontrol eder | Ücretsiz |
| Sayfa SEO | Bir sayfayı bir kelime için ilk 10 rakip sayfayla karşılaştırır: title/description/H1/H2/URL'de kelime, içerik uzunluğu, kelime sayısı, yoğunluk, alt metin, iç/dış link, schema, canonical, hız; rakiplerin kullanıp senin kullanmadığın terimler; 100 üzerinden puan | Ücretsiz (önce kelimeyi tara) |
| Link fırsatları | Konuna göre misafir yazı kabul eden siteleri, kaynak/link sayfalarını, rehberleri, forumları bulur; iletişim sayfası ve e-postayı çıkarır, sana/rakibe link veriyor mu gösterir; durum takibi ve CSV | Ücretsiz (tarayıcı) veya API |
| Google & İndeks | IndexNow ile yeni/değişen sayfaları Bing, Yandex vb.'ye anında bildirme (sitemap'ten otomatik, zamanlanabilir); Google Search Console: gerçek tıklama/gösterim/ortalama sıra, 8–20. sıradaki kolay kazanılır kelimeler, düşük tıklama oranı, sitemap gönderme, indeks kontrolü | Ücretsiz (Search Console için servis hesabı) |
| Hız · İç link | Google PageSpeed ile hız ve Core Web Vitals (ücretsiz API anahtarı önerilir); kelimeden bahsedip hedef sayfaya link vermeyen iç sayfaları bulma; Yerel işletme / SSS / Makale / Ürün / Breadcrumb schema üretici | Ücretsiz |
| Site denetimi | Kırık sayfalar, başlık/açıklama, H1, yavaş sayfa, noindex, kopya içerik, alt metni, robots/sitemap; sağlık puanı, Excel/PDF | Ücretsiz |

**Zamanlama ve bildirim:** Ayarlar'dan her gün belirli saatte otomatik tarama (program açıkken veya sistem tepsisindeyken). Sıra değişimleri ve kaybolan backlinkler Windows bildirimi, Telegram ve e-posta ile gelir.

**Güncelleme:** Depo herkese açıksa program açılışta yeni sürümü görür ve tek tıkla kurar (Android'de APK tarayıcıyla iner, dokunup kurarsın). Depo gizliyse yeni setup'ı Releases sayfasından indir.

Not: Başka sitelerde otomatik hesap açıp link basan (Money Robot tarzı) özellik bilinçli olarak yok; arama motorları bu tür linkleri cezalandırır.

## Tarama yöntemleri (Ayarlar)

| Yöntem | Ücret | Not |
|---|---|---|
| Gömülü tarayıcı | Ücretsiz | Sayfalar gerçek tarayıcıyla açılır. Arama motoru CAPTCHA isterse pencere açılır, çözünce tarama devam eder. Proxy listesi girilirse önce proxy değiştirilir. |
| API | Kullandıkça öde | Google ve Bing için [DataForSEO](https://dataforseo.com), Yandex için [Yandex Search API](https://yandex.cloud/en/docs/search-api). CAPTCHA yok, hızlı. |

Proxy biçimi: `http://ip:port` veya `socks5://ip:port` (kullanıcı adı/şifreli proxy'ler tarayıcı modunda desteklenmez, IP yetkilendirmeli proxy kullan).

## Konum

- Google: şehir için `uule` parametresi (Google Ads konum adı, ör. `Istanbul,Istanbul,Turkey`).
- Yandex: bölge kodu `lr` (ör. İstanbul 11508). Listede olmayan şehir için yandex.com.tr'de bölgeyi seçip adres çubuğundaki `lr=` değerini gir.
- Bing şehir bazlı sonuç için URL parametresi sunmaz; ülke ve dil uygulanır.

## Geliştirme

```bash
npm ci
npx tauri dev        # geliştirme
npx tauri build      # setup.exe (Windows)
cd src-tauri && cargo test
```

Her `main` push'unda GitHub Actions Windows setup dosyasını ve APK'yı üretip Releases sayfasına yükler. `patch/**` dalları derlenip test edilir (APK emülatörde açılır), yayınlanmaz.

### APK imza anahtarı (bir kez)

Telefonlar yalnızca aynı anahtarla imzalanmış güncellemeyi kabul eder. Anahtar yoksa APK sürüme eklenmez, Windows sürümü yine çıkar.

1. `powershell -ExecutionPolicy Bypass -File scripts\make-android-key.ps1` çalıştır; Belgeler'de `seo-suite-android-anahtar` klasörü oluşur.
2. GitHub'da Settings → Secrets and variables → Actions → New repository secret ile `ANDROID_KEYSTORE_B64` ve `ANDROID_KEYSTORE_PASSWORD` ekle (içerikleri aynı adlı .txt dosyalarında).
3. Actions'ta son `main` çalışmasını "Re-run all jobs" ile yeniden çalıştır; APK aynı sürüme eklenir.
4. Klasörü yedekle. Kaybolursa kullanıcılar güncelleme için uygulamayı silip yeniden kurmak zorunda kalır.

## Google Search Console bağlantısı

1. console.cloud.google.com'da bir proje aç, "Google Search Console API"yi etkinleştir.
2. IAM > Servis hesapları > yeni servis hesabı > Anahtarlar > JSON anahtarı indir.
3. JSON içeriğini programda Ayarlar > Google kutusuna yapıştır.
4. Search Console > Ayarlar > Kullanıcılar ve izinler > servis hesabının e-postasını "Tam" yetkiyle ekle.
5. Proje ayarlarında mülk adı boşsa `sc-domain:alanadi.com` kullanılır; URL önekli mülk için `https://www.alanadi.com/` yaz.

## IndexNow

Google & İndeks sekmesinde "Anahtar dosyasını kaydet" ile `<anahtar>.txt` dosyasını indir ve sitenin kök klasörüne yükle (`https://alanadi.com/<anahtar>.txt` açılmalı). Sonra sitemap'teki yeni/değişen sayfalar tek tıkla (veya zamanlanmış çalışmada otomatik) gönderilir.
