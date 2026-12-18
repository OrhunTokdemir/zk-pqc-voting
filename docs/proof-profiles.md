# İspat profilleri

Sistemde iki ispat profili var (biri planlı). İkisi de yalnızca hash tabanlıdır (STARK, Poseidon2). Aralarındaki seçim,
**güvenlik payı** (bit) ile **doğrulamanın maliyeti** arasındadır: Ethereum'a ne yazılabildiği ve bağımsız doğrulayanın ne
kadar indirip doğruladığı. Kararlar: [`decisions.md`](decisions.md) (Faz 1, Faz 2, "Ek ispat profili"). Sayılar Plonky3'ün kendi
güvenlik hesaplayıcısıyla (`p3-security`) ve [`METRICS.md`](METRICS.md)'deki ölçümlerle bulunmuştur.

## Varsayılan profil: BabyBear⁴ ve özyinelemeli birleştirme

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

**Gelecek:** Plonky3-recursion 5. ya da 8. derece uzantıda hiding FRI doğrulamasını desteklediğinde, aynı birleştirme yüksek bitlerle
yapılabilir; o zaman yüksek bitli birleşik ispat Ethereum'a da yazılabilir. Kanarya testi (`crates/circuits/tests/bb5_trial.rs`) bu
desteği fark eder. Kütüphane sürümü projede sabittir, yükseltme proje sahibinin onayıyla yapılır.

Bu profilde bile bağımsız doğrulayan birleşik ispata mahkûm değildir: tam yeniden sayım ([`apps/verifier-cli`](../apps/verifier-cli/README.md),
[`apps/verifier-web`](../apps/verifier-web/README.md)) Arweave'deki oy ispatlarını tek tek doğrular ve 90,2'ye değil 101,5 bite dayanır.

## Yüksek profil: BabyBear⁸, birleştirmesiz (planlı)

**Ne:** oy ve izin ispatları BabyBear⁸ uzantısında. Profilin asıl kazancı **kanıtlanabilir** (proven) bittir: ~2²⁴⁷'lik alan, alan
boyutuna bağlı hata terimlerini uzağa iter. 62 sorguyla bugün 108,8 kanıtlanabilir bit hesaplanıyor; yaklaşık 75 sorguyla ~128'e
ulaşılabileceği tahmin ediliyor (faz başında `p3-security` ile doğrulanacak). Bu, Ethereum Vakfı'nın 2026'da zkVM'ler için koyduğu
"128 bit kanıtlanabilir" çıtasıdır. Tahmini (conjectured) değer 200,4 bittir, ama yalnızca ikincil bir göstergedir: 2025–2026'da
çürütülen yakınlık varsayımlarının yerine konan daha zayıf bir varsayıma dayanır; küçük taban alanına özgü bir saldırı hesaba katılınca
~190'a iner (kendi kaba hesabımız). Hash'ler: genişlik-32 Poseidon2 ve 13–16 elemanlı özet (~200–247 bit genel çakışma sınırı).
Ancak Plonky3, Poseidon2'nin tur sayılarını her genişlikte yalnızca 128 bit için ayarlar; devre içi hash Poseidon2'de kalacağı için
uçtan uca iddia 128 bitin üstüne çıkmaz.

**Denendi:** Faz 1'de (B6 ölçümleri, 8 elemanlı özetle) bir oy ispatı native 51,5 ms, tarayıcıda (WASM) 540 ms, 231,9 KiB tuttu;
varsayılan profilde 40,6 ms, 435 ms, 118,6 KiB. Yani seçmen cihazında yaklaşık yarım saniye; daha ağır ama kullanılabilir. Geniş
hash'lerle yeniden ölçülecek; profilin kendisi Faz 12'den önce ayrı bir fazda yapılacak.

**NIST ile ilişkisi:** NIST, STARK'lar ve Poseidon2 için bir standart yayımlamamıştır; bu yüzden "NIST uyumlu" ya da "onaylı" değil,
"denk güvenlik düzeyi hedefi" denir.
- NIST'in güvenlik kategorileri simetrik ilkellere göre tanımlanır: kategori 1 AES-128 anahtar araması, kategori 2 SHA-256 çakışması,
  kategori 3 AES-192, kategori 5 AES-256.
- Yüksek profilin hedefi, ispatlarda **kategori 1'e denk** düzeyi (≥ 128 bit) varsayıma değil, kanıtlanabilir bite dayanarak
  tutturmaktır. Hash'lerde genel çakışma sınırı SHA-256'nın (kategori 2) üstündedir; permütasyonun cebirsel analizi 128 bittir.
- Kuantum değeri bitlerin yarısıdır. Bu, kuantum rastgele kâhin modelinde (QROM) Fiat–Shamir ile derlenen STARK'lar için kanıtlanmış en
  kötü durumdur (Chiesa–Manohar–Spooner, 2019); Grover iyi paralelleşmediği için pratikte karamsardır. NIST de AES-128'i kuantuma karşı
  kategori 1 sayar.
- "256 bit klasik, Grover ile 128" (AES-256, kategori 5) bu yığında mümkün değildir: ~2²⁵⁶'nın çok üstünde bir alan, 384 bitten uzun
  çıktılı ve 256 bit için analiz edilmiş bir hash gerekir. Hiçbir standart kurumu STARK sağlamlığını bir NIST kategorisine eşlemez.

**Bedeli:** birleşik ispat yoktur. Sayım da bağımsız doğrulama da her oy ispatını tek tek doğrular: 1.024 oyda ~232 MiB indirme.

## Ethereum: yüksek profilde neden yalnızca N_e

Birleşik ispat olmayınca, sonucun ispatı olarak zincire yazılabilecek tek şey bütün oy ispatlarıdır. Bu, maddi açıdan uygulanabilir
değildir. Gas miktarları ölçümdür: Faz 7'de yerel Anvil'de iki kural setiyle ölçülen bayt başı oranla (Osaka ~220, Amsterdam
~1.562 gas/bayt; [`METRICS.md`](METRICS.md)) hesaplandı. Gerçek ağdaki ölçüm (Sepolia; gas, ödenen ücret, onay süresi) Faz
14'tedir; Sepolia 2026-10-06'dan beri Amsterdam kurallarındadır. **ETH tutarları ise canlı fiyat değildir:**
ETH = gas × gas fiyatı, burada fiyat 1 gwei varsayılmıştır. Gerçek tutar o günkü gas fiyatıyla çarpılarak bulunur.

| | Bayt | Osaka gas (1 gwei'de) | Amsterdam gas (1 gwei'de) |
|---|---|---|---|
| Varsayılan: birleşik ispat ve 1.024 N_e | ~0,37 MB | ~83 M (~0,08 ETH) | ~580 M (~0,58 ETH) |
| Yüksek: 1.024 oy ispatının hepsi | ~243 MB | ~53,5 milyar (~53 ETH) | ~380 milyar (~380 ETH) |

- Yaklaşık **650 kat** pahalı. Tek bir oy ispatı Osaka'da ~52 M gas tutar, neredeyse bir tam blok. 1.024 oy, Osaka'da ~890 tam bloğu,
  yani Ethereum'un ~3 saatlik kapasitesinin tamamını kaplardı (ölçümlerdeki 60 M gas'lık blok sınırı ve 12 saniyelik bloklarla).
  Oran gas fiyatından bağımsızdır: hangi fiyatta olursa olsun ~650 kattır.
- Bu yüzden yüksek profilde Ethereum'a **yalnızca N_e kaydı** (`NullifierRegistry`; 1.024 N_e ~1,7–2,2 M gas) yazılır. Bütün oy
  ispatları ve imzalı sonuç Arweave'de durur; sayım ispatlar tek tek doğrulanarak yapılır.
- **Bilinen sınır:** bu profilde Ethereum sonucun ispatını taşımaz. Sonucu ve ispatlarını değişmez biçimde taşıyan Arweave'dir; Ethereum
  her N_e'nin bir kez sayıldığını değişmez biçimde kaydeder.
