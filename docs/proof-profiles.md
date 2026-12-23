# İspat profilleri

Sistemde iki ispat profili var: **BabyBear⁴ + birleştirme** (varsayılan) ve **BabyBear⁸** (Faz 11b). İkisi de
yalnızca hash tabanlıdır (STARK, Poseidon2). Aralarındaki seçim, **güvenlik payı** (bit) ile **doğrulamanın maliyeti** arasındadır:
Ethereum'a ne yazılabildiği ve bağımsız doğrulayanın ne kadar indirip doğruladığı. Oylamanın profili imzalı bildirgede yazar.
Kararlar: [`decisions.md`](decisions.md) (Faz 1, Faz 2, "Ek ispat profili", "Faz 11b"). Sayılar Plonky3'ün kendi güvenlik
hesaplayıcısıyla (`p3-security`) ve [`METRICS.md`](METRICS.md)'deki ölçümlerle bulunmuştur.

## BabyBear⁴ + birleştirme (varsayılan)

**Ne:** oy ispatları 32'lik gruplarda birleştirilir, gruplar ikişer ikişer birleştirilir (özyinelemeli birleştirme, recursive
aggregation). Sonunda bütün oyların yerine geçen tek bir **birleşik ispat** (aggregate proof) kalır. Boyutu oy sayısıyla neredeyse
büyümez: 64 oyda 361 KB, 1.024 oyda 366 KB.

**Neden yapıldı:** Ethereum'a yazılabilecek büyüklükte bir sonuç ispatı ancak böyle elde edilir. 1.024 oylu bir oylamanın zincire
yazdıkları (birleşik ispat ve N_e listesi) bugünkü kurallarda (Osaka) ~83 M gas, 1 gwei'de ~0,08 ETH; Amsterdam kurallarında
~580 M gas, ~0,58 ETH.

**Bedeli, düşük bit:**

| | Tahmini (conjectured) | Kanıtlanabilir (proven) | Kuantum (yarılanmış) |
|---|---|---|---|
| Oy ve izin ispatı | 101,5 | 72,9 | ~51 |
| Birleşik ispat | 90,2 | 74,0 | ~45 |
| Poseidon2 özeti (8 eleman), çakışma | ~123,6 | | |

**Neden düşük:** birleştirme, oy ispatlarını devre içinde doğrular. Sabitlenen Plonky3-recursion sürümü bu doğrulama devresini sıfır
bilgili (hiding) FRI için yalnızca **4. derece uzantıda** (BabyBear⁴) sunuyor. 4. derecede bazı sağlamlık terimleri (batch, DEEP,
katlama) 128 bitin altında kalır; sorgu sayısını artırmak bunu düzeltmez. Faz 2'de BabyBear⁵ ispatlarını birleştirme denendi;
kütüphanede desteklenmediği için durdu.

**Bilinen sınırlar:**
- **Devre içi doğrulayıcıda açık bir düzeltme (Plonky3-recursion PR #484).** Tuzlu (salted) Merkle yapraklarının katsayıları devre içi
  doğrulayıcıda yalnızca paketli toplamlarıyla kısıtlanıyor; düzeltme upstream'de henüz birleştirilmedi ve sabitlenen sürüm (`3a69ba6`)
  etkileniyor. Birleştirme devresi tam bu yolu kullanır. Somut bir sahte ispat gösterilmedi, ama birleşik ispatın 90,2 / 74,0 bitlik
  değerleri devrenin tam kısıtlı olduğu varsayımıyla hesaplandı. Tehdit, kötü niyetli ya da ele geçirilmiş bir birleştiricidir.
  **Etkilenmeyenler:** doğrulama işçisinin her oyu gönderildiği anda yaptığı doğal (native) doğrulama ve tam yeniden sayım. Bu yüzden
  önerilen denetim tam yeniden sayımdır (aşağıda). Düzeltme, upstream birleştirince sürüm yükseltmesiyle (proje sahibinin onayıyla)
  alınır.
- **Taahhüt tuzu 128 bitin altında.** Hiding Merkle taahhüdü yaprak başına 4 tuz elemanı kullanır: ~123,6 bit. Plonky3'ün kuralı
  "tuz × eleman boyu ≥ hedef güvenlik"tir; bu, taahhüdün gizlilik (hiding) payıdır, sağlamlık değil. Profil değişmez.

**Tam yeniden sayım önerilen yoldur:** bağımsız doğrulayan birleşik ispata mahkûm değildir. Tam yeniden sayım
([`apps/verifier-cli`](../apps/verifier-cli/README.md) `--recount`, [`apps/verifier-web`](../apps/verifier-web/README.md)) Arweave'deki
oy ispatlarını tek tek doğal doğrulayıcıyla doğrular; 90,2'ye ve PR #484'e değil, oy ispatının 101,5 bitine dayanır.

**Gelecek:** Plonky3-recursion 5. ya da 8. derece uzantıda hiding FRI doğrulamasını desteklediğinde, aynı birleştirme yüksek bitlerle
yapılabilir; o zaman yüksek bitli birleşik ispat Ethereum'a da yazılabilir. Kanarya testi (`crates/circuits/tests/bb5_trial.rs`) bu
desteği fark eder. Kütüphane sürümü projede sabittir, yükseltme proje sahibinin onayıyla yapılır.

## BabyBear⁸, birleştirmesiz

**Ne:** oy ve izin ispatları BabyBear⁸ uzantısında. Birleşik ispat yoktur: sayım da bağımsız doğrulama da her oy ispatını tek tek
doğal doğrulayıcıyla doğrular. Profilin asıl kazancı **kanıtlanabilir** (proven) bittir: ~2²⁴⁷'lik alan, alan boyutuna bağlı hata
terimlerini uzağa iter; geriye sorgu terimi kalır ve o da sorgu sayısıyla büyür.

| | Değer | Not |
|---|---|---|
| Kanıtlanabilir sağlamlık | **129,8** | Başlık değeri; 76 sorgu, ρ = 1/8, 16 bit sorgu grinding'i. Kategori 1'e denk hedef |
| Tahmini sağlamlık | 224,5 | İkincil; Diamond–Gruen "random words" varsayımı altında (ePrint 2025/2010) |
| Kuantum (yarılanmış) | ~65 / ~112 | Kanıtlanabilir / tahmini |
| Devre içi hash | genişlik-32 Poseidon2, 15 elemanlı özet | Genel çakışma ~231,8 bit; cebirsel analiz 128 bit |
| Merkle düğümü | `sol ‖ sağ ‖ 0 ‖ MERKLE` | Her hash alan ayırma etiketli |
| Taahhüt tuzu | 5 eleman | ~154,5 bit |
| STARK'ın iç katmanı | SHA-256 (FIPS 180-4) | Merkle taahhütleri ve Fiat–Shamir; çakışma 128 bit, profilin tavanı. Ölçümle seçildi |

**Neden 128'de durur:** Plonky3, Poseidon2'nin tur sayılarını her genişlikte yalnızca 128 bit için ayarlar ve devre içi hash Poseidon2'de
kalır. Uçtan uca güvenlik `min(sağlamlık, hash'in çakışma direnci)` olduğu için savunulabilir tavan 128 bittir; geniş özet yalnızca genel
çakışma sınırını yükseltir. ePrint 2026/306 (Poseidon2'nin iç matrisinden tur atlayan saldırılar) güvenlik payını daraltmıştır; makalenin
gövdesi okunamadığı için genişlik 32'de kaç tur atlandığı doğrulanmadı. Tur sayıları değiştirilmez: ek tur kendi sabitlerimiz, yani kendi
kriptografimiz olurdu.

**Ölçüldü (2026-12-18):** bir oy ispatı tarayıcıyla aynı tek iş parçacıklı WASM'da 242 ms, doğrulaması 7,4 ms, boyutu ~400 KB;
varsayılan profilde 504 ms, 8,4 ms, 122 KB. Varsayılan profilden hızlıdır, çünkü ispatçının işinin çoğu iç katmanın hash'idir ve
SHA-256, SIMD'siz WASM'da Poseidon2'den çok daha hızlıdır. Ayrıntı ve öteki iç katmanlar:
[`2026-12-18-babybear8-ic-katman.md`](../reports/2026-12-18-babybear8-ic-katman.md). Faz sonu ölçümleri (2026-12-20; native, AVX2,
AVX-512, WASM, tarayıcı, bellek): [`METRICS.md`](METRICS.md), "Faz 11b ölçümleri". Uygulamanın derlemesiyle (LTO yok) oy ispatı
Chromium'da 271 ms, Firefox'ta 338 ms; BabyBear⁴'te 539 ve 660 ms.

**NIST ile ilişkisi:** NIST, STARK'lar ve Poseidon2 için bir standart yayımlamamıştır; bu yüzden "NIST uyumlu" ya da "onaylı" değil,
"denk güvenlik düzeyi hedefi" denir. Profilin NIST standardı olan tek parçası iç katmanın SHA-256'sıdır (FIPS 180-4, `sha2` 0.11.3
üstünde `p3-sha256`). İspatların dışında sistemin gerçekten uyduğu standartların listesi (ML-DSA-65 FIPS 204, ML-KEM-768 FIPS 203,
SHA-256 FIPS 180-4, AES-256-GCM FIPS 197 + SP 800-38D; IETF protokolleri): [`security-levels.md`](security-levels.md#uyulan-standartlar).
- NIST'in güvenlik kategorileri simetrik ilkellere göre tanımlanır: kategori 1 AES-128 anahtar araması, kategori 2 SHA-256 çakışması,
  kategori 3 AES-192, kategori 5 AES-256.
- BabyBear⁸ profilinin hedefi, ispatlarda **kategori 1'e denk** düzeyi (≥ 128 bit) varsayıma değil, kanıtlanabilir bite dayanarak
  tutturmaktır. Hash'lerde genel çakışma sınırı SHA-256'nın (kategori 2) üstündedir; permütasyonun cebirsel analizi 128 bittir.
- Kuantum değeri bitlerin yarısıdır. Bu, kuantum rastgele kâhin modelinde (QROM) Fiat–Shamir ile derlenen STARK'lar için kanıtlanmış en
  kötü durumdur (Chiesa–Manohar–Spooner, 2019); Grover iyi paralelleşmediği için pratikte karamsardır. NIST de AES-128'i kuantuma karşı
  kategori 1 sayar.
- "256 bit klasik, Grover ile 128" (AES-256, kategori 5) bu yığında mümkün değildir: ~2²⁵⁶'nın çok üstünde bir alan, 384 bitten uzun
  çıktılı ve 256 bit için analiz edilmiş bir hash gerekir. Hiçbir standart kurumu STARK sağlamlığını bir NIST kategorisine eşlemez.

**Bedeli:** birleşik ispat yoktur. Sayım da bağımsız doğrulama da her oy ispatını indirip doğrular: 1.024 oyda ~414 MB indirme
(oy başına ~403 KB; aşağıda "Ayrı ispatların boyutu"); doğrulaması tarayıcıda oy başına ~8–11 ms. **Ölçüm (2026-12-20, 1.024 oy, yerelde):** bağımsız doğrulayıcı 1.014 oy
öğesini (~411 MB) ArLocal'dan indirip doğruladı; bütün denetimlerle 7,4–7,6 s. Yerelde indirme anlıktır; gerçek ağda süreyi bağlantı
belirler (100 Mbit/s'de ~33 s, tahmin). Ayrıntı: [`METRICS.md`](METRICS.md), "Faz 11b ölçümleri".

## Ayrı ispatların boyutu

Her seçmen ispatı ayrı bir STARK'tır: izin ispatı (e-Devlet'e), oy ispatı (oylama sunucusuna, sonra Arweave'e) ve isteğe bağlı anket
ispatı (oylama sunucusuna). BabyBear⁸'de birleşik ispat olmadığı için Arweave'deki oy ispatları sonucun tek ispatıdır; yeniden sayım
onları indirir.

**Ölçüm (2026-12-19):** `cargo run --release -p zk-pqc-voting-devtool --example proof_sizes 7`
([`proof_sizes.rs`](../apps/devtool/examples/proof_sizes.rs)); her tür için 7 ispat, ağaç derinliği 10 (bir oylamanın en büyüğü), 4
seçenek. Değerler ortanca, ayraç içinde en küçük ve en büyük; KB = 1.000 bayt. Boyutlar ispattan ispata biraz değişir, çünkü ispatın
kodlaması (postcard) sayıları değişken uzunlukta yazar. Derinlik boyutu pek değiştirmez.

| | BabyBear⁴ | BabyBear⁸ |
|---|---|---|
| İzin ispatı | 121,7 KB (120,8–122,2) | 402,6 KB (401,1–403,6) |
| Oy ispatı | 121,4 KB (120,4–122,6) | 402,6 KB (401,9–404,5) |
| Anket ispatı | 121,4 KB (120,6–122,9) | 402,6 KB (399,7–403,8) |
| İstek gövdesi (JSON; ispat base64) | ~162 KB | ~537 KB |
| OHTTP isteği (dolgulu Binary HTTP) | 1 kova, 320 KiB | 2 kova, 640 KiB (her istek) |
| Arweave'deki oy öğesi | 121,4 KB, 2 parça | 402,7 KB, 5 parça |

- **İstekler:** OHTTP isteği kovanın katına doldurulur (`crates/ohttp`, `padding.rs`); şifreleme buna KEM'in `enc`'ini ve etiketi
  ekler (X-Wing: ~1,1 KB). BabyBear⁸ ispatı tek kovaya sığmaz; cihaz bu yüzden o oylamadaki **her** isteğini 2 kovaya doldurur, durum
  sorguları da oylara benzer. Bir seçmenin izin ve oy isteği BabyBear⁸'de ~1,3 MiB, BabyBear⁴'te ~0,6 MiB'tır (ankete yanıt verirse bir
  istek daha).
- **Arweave:** bir öğe en çok 100.000 baytlık parçalara bölünür (`MAX_CHUNK_BYTES`); her parça ayrı bir ANS-104 veri öğesidir.
  İzin ve anket ispatları Arweave'e yazılmaz.
- **Ethereum:** iki profilde de seçmen ispatı zincire yazılmaz (aşağıda).

**Yeniden sayımın indirdiği** (yayımlanan oy öğeleri, ölçülen en büyük öğeyle):

| Oy | BabyBear⁴ | BabyBear⁸ |
|---|---|---|
| 64 | 7,9 MB, 128 parça | 25,9 MB, 320 parça |
| 256 | 31,4 MB, 512 parça | 103,6 MB, 1.280 parça |
| 1.024 | 125,7 MB, 2.048 parça | 414,3 MB, 5.120 parça |

BabyBear⁴ oylaması Arweave'e bunlara ek olarak grup, birleştirme ve son ispatları da yazar (birleşik ispat 64 oyda 361 KB, 1.024 oyda
366 KB; [`METRICS.md`](METRICS.md)); yeniden sayım onları indirmez. Doğrulayıcılar indirme tahminini bu ölçümden yapar
(`crates/verify`, `ballot_item_bytes`).

## Ethereum: BabyBear⁸ profilinde neden ispat yok

Birleşik ispat olmayınca, sonucun ispatı olarak zincire yazılabilecek tek şey bütün oy ispatlarıdır. Bu, maddi açıdan uygulanabilir
değildir. Gas miktarları ölçümdür: Faz 7'de yerel Anvil'de iki kural setiyle ölçülen bayt başı oranla (Osaka ~220, Amsterdam
~1.562 gas/bayt; [`METRICS.md`](METRICS.md)) hesaplandı. Sepolia'daki ölçüm (64 oy, yalnızca BabyBear⁴)
[`METRICS.md`](METRICS.md)'de, "Faz 14 ölçümleri"ndedir; Sepolia 2026-10-06'dan beri Amsterdam kurallarındadır. **ETH tutarları ise canlı fiyat değildir:**
ETH = gas × gas fiyatı, burada fiyat 1 gwei varsayılmıştır. Gerçek tutar o günkü gas fiyatıyla çarpılarak bulunur.

| | Bayt | Osaka gas (1 gwei'de) | Amsterdam gas (1 gwei'de) |
|---|---|---|---|
| Varsayılan: birleşik ispat ve 1.024 N_e | ~0,37 MB | ~83 M (~0,08 ETH) | ~580 M (~0,58 ETH) |
| 1.024 oy ispatının hepsi (yazılmaz; B6 boyutuyla) | ~243 MB | ~53,5 milyar (~53 ETH) | ~380 milyar (~380 ETH) |
| BabyBear⁸: 1.024 SHA-256(N_e) ve ispatsız imzalı sonuç | ~36 KB | ~1,7 M + ~0,9 M | ~2,2 M + ~6,2 M |

- Bütün oy ispatları varsayılan paketin yaklaşık **650 katı** tutar. Tek bir oy ispatı Osaka'da ~52 M gas, neredeyse bir tam blok.
  1.024 oy, Osaka'da ~890 tam bloğu, yani Ethereum'un ~3 saatlik kapasitesinin tamamını kaplardı (ölçümlerdeki 60 M gas'lık blok sınırı ve
  12 saniyelik bloklarla). Oran gas fiyatından bağımsızdır.
- Bu yüzden BabyBear⁸ profilinde Ethereum'a ispat yazılmaz. Yazılanlar: **N_e kaydı** (`NullifierRegistry`; her N_e'nin SHA-256'sı,
  çünkü 15 elemanlı N_e `bytes32`'ye sığmaz; 1.024 N_e ölçümle 1,69 M / 2,15 M gas) ve **ispatsız imzalı sonuç paketi** (~4 KB, mevcut
  `ProofRegistry`/`SSTORE2Store` yoluyla; gas'ı bayt başı orandan hesap, ölçüm değil). Bütün oy ispatları Arweave'de durur.
- **Bilinen sınır:** bu profilde Ethereum sonucun ispatını taşımaz; sonucu ve imzasını, her N_e'nin bir kez sayıldığını değişmez biçimde
  kaydeder. Zincirdeki teklik denetimi SHA-256'nın çakışma düzeyine (128 bit) dayanır. İspatları değişmez biçimde taşıyan Arweave'dir.
