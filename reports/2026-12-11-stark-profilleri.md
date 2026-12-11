# STARK profilleri: ölçüm raporu (B6) — 2026-12-11

Bu rapor, Faz 1'deki güvenlik hesabında tanımlanan üç ispat profilinin maliyetini ölçer
(`docs/decisions.md`, "Kriptografik parametre incelemesi"). Ölçümler kaynak prototipin
(`OrhunTokdemir/plonky3-test-with-wasm@90ee868`) yamalı bir kopyasında yapıldı. Bu repodaki kod
değişmedi. **Karar (proje sahibi, 2026-12-11):** hedef standart-128; Faz 2'de BabyBear⁵ hiding birleştirme
için zaman kutulu bir deneme yapılır, tutmazsa mevcut profil kalır (`docs/decisions.md`).
**Sonuç (2026-12-12):** deneme tutmadı; mevcut profil kalır, 101,5 bit bilinen sınırdır. BabyBear⁵ hiding
ispat devre içinde tanık düzeyinde doğrulanıyor, ama dış ispat iki kütüphane sınırında duruyor
(`docs/decisions.md`, Faz 2; `crates/circuits/tests/bb5_trial.rs`).

**Birleştirme ispatı (2026-12-12):** tablo biçimleriyle tam hesap yapıldı. 32'lik grup ispatı **90,2 bit**
tahmini, 74,0 kanıtlanabilir; birleştirme ispatı 93,2 / 74,8. Yalnızca birleşik ispatı doğrulayan için
en zayıf halka budur; Arweave'deki oy ispatlarından tam yeniden sayım 101,5 bite dayanır
(`docs/decisions.md`, "Birleştirme ispatının güvenliği"; `cargo run --release -p zk-pqc-voting-circuits
--example aggregation_security`).

| Profil | Oy ispatı | Tahmini güvenlik | Kanıtlanabilir |
|---|---|---|---|
| mevcut | BabyBear⁴, blowup 8, 38 sorgu, 16 bit grinding, arity 8 | 101,5 bit | 72,9 bit |
| standart-128 | BabyBear⁵, aynı FRI | 128,4 bit | 72,9 bit |
| yüksek | BabyBear⁸, 62 sorgu | 200,4 bit | 108,8 bit |

Birleştirme ispatı her profilde BabyBear⁴ ile sınandı: hiding değil, 40 sorgu, arity 2. "yüksek"
profilde 62 sorgu kullanılır.

## Özet

| Profil | Oy ispatı, native (d10) | WASM, simd128 kapalı, ısınmış (d10) | Boyut | 8 oyun birleştirilmesi |
|---|---|---|---|---|
| mevcut | 40,6 ms | 435 ms | 118,6 KiB | **çalışıyor:** 10,9 s, 2,25 GiB |
| standart-128 | 46,5 ms | 397 ms | 127,8 KiB | **yok:** recursion BabyBear⁵ hiding ispatı doğrulamıyor |
| yüksek | 51,5 ms | 540 ms | 231,9 KiB | **yok:** recursion'da 8. derece arka uç yok |

1. **Oy ispatında maliyet küçük.** standart-128 native'de %12–15 daha yavaş, ispat %8 daha büyük.
   WASM'da fark ölçüm gürültüsünün içinde. yüksek profilde ispat boyutu iki katına çıkıyor, süre
   %25–40 artıyor.
2. **Birleştirme yalnızca mevcut profilde çalışıyor.** Sabitlenmiş `Plonky3-recursion@3a69ba6`
   (2026-12-11 itibarıyla upstream'in en son commit'i) FRI doğrulama devresini yalnızca 2., 4. ve 5.
   derece için sunuyor. 5. derece arka ucu (`FriRecursionBackendD5`) yalnızca hiding olmayan KoalaBear
   beşinci derece yapılandırmalarında var ve sınanmış. Hiding (salted ya da random codeword) FRI'nin
   devre içi doğrulaması yalnızca 4. derece (BabyBear, KoalaBear) ve 2. derece (Goldilocks) için var. Oy ispatları gizlilik için hiding olduğundan,
   standart-128 oy ispatları birleştirilemiyor. BabyBear⁵ için yapılan uyarlama denemesi
   (`b6-d5.patch`) derleniyor, ama çalışırken Merkle kökü boyut denetiminde duruyor
   (`InvalidDimension { expected: 5, actual: 3 }`). Bu yol upstream'de sınanmadığı için daha fazla
   uyarlama yapılmadı.
3. **WASM'da simd128 yavaşlatıyor.** simd128 açıkken ispat yaklaşık 1,9 kat yavaş: ısınmış ortanca
   814 ms, kapalıyken 435 ms. İki modülün `target_features` bölümü denetlendi: farklılar. Nedeni
   incelenmedi. Kaynak repo wasm derlemesinde simd128'i açıyor; kaynağın "0,89 s" ölçümü bizim
   simd128 açık sayılarımızla uyuşuyor.
4. **Bellek sınırı uzak.** WASM doğrusal bellek tepesi 10,4–13,1 MiB; bu, wasm32'nin 4 GiB sınırının
   %0,3'ünden az. Node RSS 83–94 MiB.
5. **Önceki "106–150 s / 2,3 GB" ölçümü genel x86-64 derlemesine karşılık geliyor.** Aynı makinede
   genel derlemede 8 oyun uçtan uca süresi 103,5 s (birleştirme 83,7 s), tepe 2,24 GiB. AVX2'de
   birleştirme 15,4 s, AVX-512'de 10,9 s. Bellek derleme hedefine bağlı değil. Bu sonuçlar kaynak
   README'deki değerlerle de uyumlu: 8 oy için 13 s, 2,4 GB, 363 KiB. Birleştirme sunucusunun kendi
   işlemcisine göre derlenmesi sonucu yaklaşık 7,7 kat değiştiriyor.

## Makine ve araçlar

- Intel Core i7-1165G7 (4 çekirdek / 8 iş parçacığı, AVX2 ve AVX-512), 30,6 GiB RAM, Linux 7.0.0.
- `rustc 1.100.1` (stable), Node v24.21.0. Plonky3 `=0.9.0-rc.2`, Plonky3-recursion `3a69ba6`.
- CPU bayrakları, RUSTFLAGS, ham sonuçlar ve her çalıştırmanın değerleri `run.json` dosyasında.

## Native oy ispatı

Değerler 5 çalıştırmanın ortancası. d = Merkle derinliği. Tepe RSS, `/usr/bin/time -v` ile ölçülen
sürecin tamamına aittir.

| Derleme | Profil | d | İspat (ms) | Doğrulama (ms) | Boyut (KiB) | Tepe RSS (MiB) |
|---|---|---|---|---|---|---|
| AVX-512 (`native`) | mevcut | 3 | 40,2 | 3,6 | 117,3 | 12,7 |
| AVX-512 (`native`) | mevcut | 10 | 40,6 | 3,6 | 118,6 | 12,7 |
| AVX-512 (`native`) | standart-128 | 3 | 44,9 | 3,8 | 126,1 | 13,1 |
| AVX-512 (`native`) | standart-128 | 10 | 46,5 | 3,7 | 127,8 | 13,2 |
| AVX-512 (`native`) | yüksek | 3 | 55,1 | 6,4 | 230,2 | 14,8 |
| AVX-512 (`native`) | yüksek | 10 | 51,5 | 6,4 | 231,9 | 14,9 |
| AVX2 (`x86-64-v3`) | mevcut | 3 | 56,1 | 3,2 | 117,5 | 12,7 |
| AVX2 (`x86-64-v3`) | mevcut | 10 | 59,5 | 3,2 | 119,0 | 12,7 |
| genel (`x86-64`) | mevcut | 3 | 426,1 | 5,3 | 117,6 | 12,4 |
| genel (`x86-64`) | mevcut | 10 | 342,5 | 5,4 | 118,0 | 12,6 |

## WASM oy ispatı

Koşullar: derinlik 10, tek iş parçacığı, Node v24.21.0 (masaüstü; tarayıcı değil). Her modülde 10
ispat alındı. "İlk" ölçümü soğuk ispattır: V8 bu sırada henüz temel derleyicinin kodunu
çalıştırıyor olabilir. Bir seçmen tek ispat yaptığı için bu değer önemlidir. "Isınmış" ölçümü son 5
ispatın ortancasıdır.

| simd128 | Profil | İlk (ms) | Isınmış (ms) | Doğrulama (ms) | Boyut (KiB) | Doğrusal bellek (MiB) | Node RSS (MiB) | 4 GiB'ın payı |
|---|---|---|---|---|---|---|---|---|
| açık | mevcut | 987 | 814 | 10,0 | 118,6 | 10,4 | 83 | %0,25 |
| açık | standart-128 | 985 | 826 | 10,8 | 127,6 | 10,9 | 93 | %0,27 |
| açık | yüksek | 987 | 1008 | 19,7 | 232,4 | 13,0 | 94 | %0,32 |
| kapalı | mevcut | 553 | 435 | 6,1 | 118,6 | 10,4 | 89 | %0,25 |
| kapalı | standart-128 | 469 | 397 | 6,7 | 127,9 | 10,9 | 84 | %0,27 |
| kapalı | yüksek | 603 | 540 | 11,6 | 233,2 | 13,1 | 86 | %0,32 |

İlk turda 5 ispatla yapılan ölçüm de aynı sırayı verdi: simd128 açıkken 740 / 768 / 976 ms, kapalıyken
397 / 397 / 444 ms.

## 8 oyun birleştirilmesi (yalnızca mevcut profil)

Derinlik 3, tek çalıştırma. "Doğrulayıcı" sütunu, doğrulayıcı anahtarının devreden türetilmesinin
süresidir.

| Derleme | 8 oy ispatı (s) | Birleştirme (s) | Doğrulayıcı (s) | Doğrulama (ms) | Boyut (KiB) | Tepe RSS (GiB) | Süreç toplamı (s) |
|---|---|---|---|---|---|---|---|
| AVX-512 (`native`) | 0,35 | 10,9 | 2,2 | 11 | 362,7 | 2,25 | 13,5 |
| AVX2 (`x86-64-v3`) | 0,54 | 15,4 | 3,1 | 10 | 363,8 | 2,24 | 19,1 |
| genel (`x86-64`) | 2,97 | 83,7 | 16,8 | 17 | 366,9 | 2,24 | 103,5 |

- standart-128: derleme `b6-d5.patch` ile geçiyor, çalıştırma yukarıdaki boyut hatasıyla duruyor.
- yüksek: derlenmiyor. `PcsRecursionBackend<_, _, 8>` uygulaması yok.

## Açık kalanlar

- Birleştirme ispatının kendi tahmini güvenliği yalnızca sorgu terimi için hesaplandı (134,0 bit).
  Bütün terimler için batch-stark tablo biçimleri gerekir; recursion reposunda bunun için bir
  yardımcı yok. Faz 2'de `from_air` geçişiyle birlikte ele alınacak.
- simd128'in neden yavaşlattığı ve tarayıcılardaki (V8 dışı) davranış incelenmedi.

## Yeniden üretme

Ölçüm düzeneği `2026-12-11-stark-profilleri/tools/` klasöründedir. **Yalnızca ölçüm içindir:** ürün kodu
değildir ve workspace üyesi değildir. Özel `getrandom` arka ucu yalnızca bu düzenekte bulunur.

| Dosya | İş |
|---|---|
| `build.sh` | Native ikililer: AVX-512 (`native`, üç profil) ve AVX2 (`x86-64-v3`, mevcut) |
| `build-wasm.sh` | WASM modülleri: üç profil, simd128 açık ve kapalı |
| `run-extra.sh` | Genel (`x86-64`) derleme, ardından WASM'ın 10 ispatlı ölçümü |
| `run_all.py` | Ölçümleri `/usr/bin/time -v` ile çalıştırır, sonuçları `results/run-<tür>.json`'a yazar |
| `wasmbench/` | wasm-bindgen'siz `cdylib` (`setup`, `prove`, `verify`) ve Node çalıştırıcısı (`run.mjs`) |

```sh
B=/bir/çalışma/klasörü
cp -r <bu repo>/reports/2026-12-11-stark-profilleri "$B" && cd "$B"
git clone https://github.com/OrhunTokdemir/plonky3-test-with-wasm src
git -C src checkout 90ee868 && git -C src apply ../b6.patch
B="$B" tools/build.sh && B="$B" tools/build-wasm.sh
B="$B" python3 -I tools/run_all.py        # native oy ispatı, WASM (5 ispat), birleştirme
B="$B" tools/run-extra.sh                 # genel derleme ve WASM (10 ispat)
```

`run.json`, iki çalıştırmanın sonuçlarının birleşimidir. BabyBear⁵ birleştirme denemesi için ayrı bir
kopyaya `b6-d5.patch` da uygulanır, sonra `cargo build --release --features ext5 --example b6_aggregate`
ile derlenir. RUSTFLAGS, kaynağın `.cargo/config.toml` dosyasındaki genel AVX2 ayarını geçersiz kılar.
Bu repoya `target-cpu` yazılmaz.

WASM modülü `voter_stark`'a (`default-features = false`) bağlanır ve `setup(depth)`, `prove(i)`,
`verify()` işlevlerini dışa açar. Rastgelelik `getrandom`'ın özel arka ucuyla
(`--cfg getrandom_backend="custom"`) Node'un `crypto.getRandomValues` işlevinden gelir. Node betiği
`performance.now()` ile süreyi, `memory.buffer.byteLength` ile doğrusal belleği,
`process.memoryUsage().rss` ile RSS'i ölçer.
