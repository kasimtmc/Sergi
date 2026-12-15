# Sergi

<p align="center">
  <a href="https://github.com/kasimtmc/KompozR"><img src="https://raw.githubusercontent.com/kasimtmc/KompozR/main/docs/badges/kompozr-badge-animated.svg" alt="Powered by KompozR · Written in Rust"></a>
</p>

Rust ile [KompozR](https://github.com/kasimtmc/KompozR) üzerinde **𐰖𐰆𐰺𐱃 / Yurt** projesi için yazılmış bir fotoğraf ve video galerisi (KompozR:
Jetpack Compose'un çalışma zamanını ve Material 3'ü Rust'a getiren, kendi platform katmanları ve GPU çizicisi olan
çok platformlu bir uygulama platformu). Önce Android; Linux ve Windows arkasından gelecek. Neredeyse her videoyu oynatır,
fotoğrafları cihazda çalışan araçlarla düzenler ve [AirLink](https://github.com/kasimtmc/AirLink) ile birlikte çalışır.

English: [README.md](README.md).

## Neler yapar

**Gezinme**
- Gün ve aya göre fotoğraflar, iki parmakla yakınlaşan bir ızgarada; albümler (klasörler), favoriler, videolar,
  çöp kutusu; sabitlenmiş albümler.
- Anılar: fotoğrafların nerede ve ne zaman çekildiğinden bulunan "bugün geçmişte" ve geziler (yer adları cihazda
  bulunur).
- Uzun basıp sürükleyerek seçim; paylaşma, favorilere ekleme, silme, geri yükleme, AirLink ile bilgisayara gönderme.
- Fotoğrafta ya da videoda ne olduğuna göre kelimelerle arama (cihazda çalışan bir görüntü–metin modeli).
- Başka uygulamalardan fotoğraf ve video açma ("birlikte aç").
- Bir ayarlar ekranı; uygulama sistemin renklerinde (duvar kağıdından alınan), açık, koyu ya da sisteme uyarak.

**Video**
- libmpv üzerine kurulu bir oynatıcı: neredeyse her kapsayıcı ve kodek, ses ve altyazı izleri, hız, yakınlaştırma,
  hareketler (ileri-geri sarma, ses, parlaklık), resim içinde resim.
- Bir video düzenleyici: zaman çizelgesinde kesme ve bölme, her parçanın kendi hızı ve sesi, ayarlar ve filtreler;
  dışa aktarma, Dolby Vision'ı HEVC olarak.

**Fotoğraf düzenleyici**
- Kırpma, düzleştirme, döndürme, çevirme; ayarlar (pozlama, kontrast, parlak alanlar, gölgeler, sıcaklık, renk tonu,
  doygunluk, keskinlik, vinyet) ve filtreler; geri alma ve yineleme; kopya olarak ya da üzerine kaydetme.
- **Güzelleştir:** daha pürüzsüz, aydınlık ve sıcak cilt; daha ince yüz, daha büyük gözler, daha küçük burun,
  gülümseme (bulunan her yüzde); şekillendirme fırçası ve daha uzun bacaklar.
- **Katmanlar:** harmanlanmış başka fotoğraflar (sekiz karışım kipi, yumuşatılmış kenarlar), çıkartmalar, emoji,
  fotoğraflardan kesilmiş parçalar ve yazılar (indirilen herhangi bir Google yazı tipiyle); elle taşınır,
  büyütülür ve döndürülür.
- **Çizim:** kalem, fosforlu kalem, neon, mozaik ve bulanıklık; serbest çizgi, düz çizgi, ok, dikdörtgen ve elips;
  silgi.
- **Filigranlar:** fotoğrafın kamerası, lensi, pozlaması, zamanı ve yeriyle 38 tasarım (kamera çerçeveleri, film
  şeritleri, altyazılar); yazı tipleri, renkler, boyut, kenarlık, saydamlık.
- **Yapay zekâ araçları** (modeller ilk kullanımda indirilir, cihazda çalışır): arka plan kaldırma, dokunarak seçme
  (tutma ya da kaldırma), fırçayla nesne silme, iyileştirme, süper çözünürlük, renklendirme, sanat stilleri, kara
  kalem çizim, yüz onarma.
- **Kolaj:** şablonlarda ya da serbestçe yerleştirilmiş 2–9 fotoğraf; oran, kenar boşlukları, aralar, köşeler,
  arkada bir renk ya da bulanık bir fotoğraf.
- Tam boyutta kaydedilir, KompozR ile çizilip kodlanır, fotoğrafın EXIF'i korunur.

Nasıl kurulduğu, neden öyle kurulduğu, nelerin bitip nelerin kaldığı: [docs/design.md](docs/design.md) (İngilizce).
Bir şeyi değiştirmeden önce okumakta yarar var.

## Düzen

```text
app/                    uygulama (KompozR üzerinde): ekranlar, düzenleyici, oynatıcı, platform köprüsü,
                        küçük resimler
  kompozResources/      metinler (İngilizce, Türkçe), yazı tipleri
crates/gallery-index/   platformdan bağımsız medya dizini: öğeler, gruplar, albümler, seçim, EXIF, yerler, anılar,
                        küçük resim önbelleği
crates/gallery-edit/    veri ve piksel olarak fotoğraf düzenleme: düzenleme yığını, görüntü üretme, kırpma, renk, katmanlar,
                        çizimler, filigranlar, güzelleştirme, kolajlar, dışa aktarma
crates/gallery-ai/      cihazda çalışan yapay zekâ araçları (ONNX Runtime) ve modellerinin kataloğu
crates/plyg-mpv/        libmpv bağlamaları (oynatıcı, video kareleri ve küçük resimleri)
android/                Gradle projesi; Kotlin yapıştırıcısı (GalleryBridge.kt: MediaStore, izinler, küçük
                        resimler, sistemin onayları, başka uygulamalardan açma)
scripts/                Android için libmpv derleme, yer verisi, çıkartma paketleri; modelleri yükleme
docs/                   tasarım ve ilerleme, AirLink sözleşmesi, ölçümler, uygulamanın taşıdıklarının lisansları
```

## Derleme

Rust (kararlı; Cargo [KompozR](https://github.com/kasimtmc/KompozR)'ı `Cargo.toml`'un belirttiği etiketten alır, ya da
kendi `.cargo/config.toml`'unuzdaki bir `[patch]` ile yerel bir kopyayı kullanır) ve Android için SDK, NDK
29.0.14206865, `cargo-ndk` ile `aarch64-linux-android` hedefi gerekir. Android için libmpv
`scripts/build-libmpv-android.sh` ile derlenir (bkz. [docs/libmpv.md](docs/libmpv.md)).

```bash
cargo test --workspace
cargo run -p gallery                      # masaüstü, geliştirme için: ~/Pictures'ı (ya da $GALLERY_DIR) gösterir
cargo run -p gallery -- photo.jpg         # tek fotoğraf, "birlikte aç" gibi
cargo ndk -t arm64-v8a --platform 30 rustc -p gallery --lib --crate-type cdylib --profile android
cd android && ./gradlew installDebug      # telefonda
```

## Veri ve lisanslar

- Yerler: `crates/gallery-index/data/places.bin`, `scripts/build-places.py` ile
  [GeoNames](https://www.geonames.org)'in `cities5000` ve `admin1CodesASCII` verilerinden üretilir
  ([CC BY 4.0](https://creativecommons.org/licenses/by/4.0/)).
- Yapay zekâ modelleri: [kasimtmc/plyg-models](https://huggingface.co/kasimtmc/plyg-models) deposundan indirilir;
  kaynakları ve lisansları model kartında ([docs/models-README.md](docs/models-README.md)).
- Çıkartma paketleri (Fluent Emoji 3D, Twemoji, OpenMoji, Noto Emoji):
  [kasimtmc/gallery-stickers](https://github.com/kasimtmc/gallery-stickers) deposundan indirilir, her biri kendi
  lisansıyla ([docs/stickers.md](docs/stickers.md)).
- Uygulamanın taşıdığı yazı tipleri: [docs/fonts.md](docs/fonts.md).

## Lisans

GPL-3.0-or-later (bkz. [LICENSE](LICENSE)).
