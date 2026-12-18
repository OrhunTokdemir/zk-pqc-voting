# BabyBear⁸ profilinin iç katmanı: ölçüm raporu — 2026-12-18

BabyBear⁸ profilinde STARK'ın iç katmanı (Merkle taahhütleri, yaprak hash'i ve Fiat–Shamir sorgucusu) için üç
seçenek ölçüldü: genişlik-32 Poseidon2, SHA-256 ve BLAKE3. Birleştirme olmadığı için iç katmanın devre dostu
olması gerekmez. **Karar (proje sahibi, 2026-12-18): SHA-256** ([`docs/decisions.md`](../docs/decisions.md), "Faz 11b").

## Sonuç

Oy ispatı, oylama ağacı derinliği 10 (bir oylamanın en büyüğü), 4 seçenek. Ortanca değerler; ilk ispat ısınma
için sayılmadı.

| | WASM ispat | WASM doğrulama | AVX2, 8 iş parçacığı | AVX2, 1 iş parçacığı | Boyut |
|---|---|---|---|---|---|
| BabyBear⁴ (karşılaştırma) | 504 ms | 8,4 ms | 30 ms | 85 ms | 122 KB |
| BabyBear⁸ + Poseidon2-32 | 1.235 ms | 31,8 ms | 72 ms | 172 ms | 443 KB |
| **BabyBear⁸ + SHA-256** | **242 ms** | **7,4 ms** | **25 ms** | **39 ms** | **400 KB** |
| BabyBear⁸ + BLAKE3 | 188 ms | 5,1 ms | 22 ms | 38 ms | 400 KB |

1. **Bayt hash'leri belirgin biçimde hızlı.** Tarayıcıda (WASM) SHA-256'lı BabyBear⁸ ispatı, bugünkü BabyBear⁴
   ispatından yaklaşık iki kat hızlı çıkıyor. İspatçının işinin çoğu iç katmanın hash'idir: genişlik-16 ya da
   genişlik-32 Poseidon2, SIMD'siz WASM'da bayt hash'lerinden çok daha yavaştır. Devre içi hash (genişlik-32
   Poseidon2, 15 elemanlı özet) her seçenekte aynıdır.
2. **SHA-256 ile BLAKE3 arasındaki fark küçük:** tarayıcıda ispatta ~55 ms, doğrulamada ~2 ms. Native'de fark
   yok; `p3-sha256` bu işlemcide SHA-NI komutlarını kullanır.
3. **İspat ~400 KB:** BabyBear⁴'ün ~3,3 katı. Bugünkü OHTTP istek kovası (320 KiB) ve `MAX_PROOF_BYTES`'ın
   BabyBear⁴ değeri buna yetmez; BabyBear⁸ için ayrı sınır PR 3'te belirlenir. 1.024 oyluk tam yeniden sayımın
   indirmesi ~410 MB olur (PR 5'te ölçülür).
4. **Bellek:** WASM doğrusal belleği ~20,6 MiB (BabyBear⁴'te 9,9 MiB); wasm32'nin 4 GiB sınırından çok uzak.

Genel x86-64 derlemesinde (AVX2 olmadan) aynı sıralama çıkar: SHA-256 51 ms (8 iş parçacığı) / 110 ms (1 iş
parçacığı), Poseidon2-32 284 / 1.060 ms, BabyBear⁴ 106 / 427 ms. İzin ispatı oy ispatıyla aynı büyüklükte ve
sürededir. Ham veri bu klasörde: `native-generic-{mt,st}.jsonl`, `native-avx2-{mt,st}.jsonl`, `wasm.jsonl`.

## Neden SHA-256

- NIST standardıdır (FIPS 180-4) ve kategori 2'nin referans hash'idir. İç katmanda cebirsel hash kalmaz.
  Fiat–Shamir transkripti, devrenin hesapladığı uygulama hash'inden (Poseidon2) ayrılır (ePrint 2025/118).
- 256 bitlik çıktı genel çakışmayı 128 bitte keser. Bu, profilin tavanıdır: Poseidon2'nin tur sayıları da 128 bit
  için ayarlıdır. Toplam düzey `min(129,8 kanıtlanabilir, 128) = 128` bittir.
- BLAKE3'ten yalnızca biraz yavaştır. Poseidon2-32 hem yavaş hem büyüktür; transkript ile uygulama hash'i aynı
  permütasyonu kullanırdı.

## Güvenlik hesabı (aynı gün, `p3-security`)

Geniş devrelerin AIR biçimleri: oy 640 sütun, 732 kısıt; izin 647 sütun, 777 kısıt; derece 3; 2⁸ satır
(`cargo run -p zk-pqc-voting-circuits --example security_table`).

| | Kanıtlanabilir | Tahmini | Kuantum (yarılanmış) |
|---|---|---|---|
| Oy ve izin ispatı, 76 sorgu | **129,8** (düşük derece testi) | 224,5 (batch birleştirme) | 64,9 / 112,3 |
| SHA-256 iç katmanı, çakışma | 128 | | |
| Devre içi özet (15 eleman), genel çakışma | ~231,8 (cebirsel analiz 128) | | |
| Taahhüt tuzu (5 eleman) | ~154,5 | | |

Karar kaydındaki 225,3'lük tahmini değer dar devrelerin biçimiyle hesaplanmıştı; geniş devrelerin gerçek
biçimiyle 224,5'tir. Kanıtlanabilir değer biçimden bağımsızdır.

## Yöntem

- Makine: Intel i7-1165G7 (4 çekirdek, 8 iş parçacığı), Linux, rustc 1.100.1, Node v24.21.0. İşlemci sıcaklığı
  ölçümler boyunca 60–71 °C.
- **Native:** `cargo run --release -p zk-pqc-voting-circuits --no-default-features --example bb8_metrics 11`;
  genel derleme ve `CARGO_TARGET_DIR=target/x86-64-v3 RUSTFLAGS="-C target-cpu=x86-64-v3"` (AVX2, CI'ın ağır
  testleriyle aynı). Tek iş parçacığı için `RAYON_NUM_THREADS=1`. 11 ölçüm.
- **WASM:** `tools/wasmbench`, B6 düzeneğinin ([`2026-12-11-stark-profilleri.md`](2026-12-11-stark-profilleri.md))
  yöntemiyle: wasm-bindgen'siz `cdylib`, tek iş parçacığı, simd128 kapalı (seçmen uygulamasındaki gibi),
  rastgelelik `getrandom`'ın özel arka ucuyla Node'un `crypto.getRandomValues` işlevinden. `tools/build.sh 7`
  derleyip 7 ölçüm alır. Doğrulama süresi ispatın çözülmesini de kapsar. Bu düzenek **yalnızca ölçüm içindir**:
  ürün kodu ve workspace üyesi değildir; özel `getrandom` arka ucu yalnızca burada vardır.
- Üç iç katmanı içeren kod `e00a4df` commit'indedir (`crates/circuits/src/stark_bb8.rs`, `poseidon2`, `sha256`,
  `blake3` modülleri). Düzenek ve örneğin o hâli bu commit'te derlenir; seçimden sonra yalnızca SHA-256 kaldı.
