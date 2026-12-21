# Deney raporu: 1024 sahte seçmen, BabyBear⁴, anvil + arlocal

2026-12-21T00:39:44Z · commit `20a0669ce520` (kaydedilmemiş değişiklikle) · oylama `bf75b05a04d2973da54961393e4e4b368ef9db716b85352ff5a4b404`

Testler ve ölçümler sahte seçmenlerle yapılır; sistem gerçek seçmenler içindir.

## Koşu

| Alan | Değer |
|---|---|
| İspat profili | BabyBear⁴ |
| Ethereum / Arweave | anvil / arlocal |
| Seçmen / aday | 1.024 / 2 |
| Ağaç derinliği / grup boyutu | 10 / 32 |
| Gönderim | aktarıcı (OHTTP) üzerinden |
| Aynı anda ispat / istek | 8 / 32 |
| Enjeksiyon payları | double %1,0, invalid %1,0, race %1,0, unsigned %1,0, wrong_root %1,0 |
| İşlemci | 11th Gen Intel(R) Core(TM) i7-1165G7 @ 2.80GHz, 8 mantıksal çekirdek (x86_64 linux) |
| AVX2 / AVX-512 (işlemci) | var / var |
| AVX2 / AVX-512 (derleme) | var / var |
| Bellek (GB): toplam; koşuda en çok kullanılan (başta) | 30,6; 19,6 (13,3) |
| Konteyner | hayır (makinede, Docker dışında) |
| Rastgelelik | seed yok: seçmen sırları, oylama kimliği ve beklemeler işletim sisteminin rastgele kaynağından; oyların ve enjeksiyonların dağılımı seçeneklerden belirlenir |
| devtool tepe belleği (MiB) | 2.523 |
| Toplam süre (s) | 3.108,3 |

## Son denetimler (13 / 13 geçti)

| Denetim | Durum | Ayrıntı |
|---|---|---|
| imzasız taahhütler reddedildi | ✓ geçti | 10 gönderildi, 10 reddedildi |
| oy enjeksiyonları reddedildi | ✓ geçti | 40 gönderildi, 40 reddedildi |
| aynı anda gönderilen iki oydan tam biri sayıldı | ✓ geçti | 10 seçmen; önce varan sayıldı: a oyu 8, b oyu 2 kez |
| ankete yalnızca oyun sahibi yanıt verebildi, ilk yanıt geçerli | ✓ geçti | 1014 yanıt (onay 761, itiraz 253); 3 hile denemesinden 3 reddedildi; ikinci yanıt ilkini değiştirmedi; yayımlanan toplam: onay 761, itiraz 253 |
| ispatlanan sayım beklenen sayıma eşit | ✓ geçti | beklenen [339, 337, 338], ispatlanan [339, 337, 338] |
| sonuçtaki sayılar ağaçlara ve sayılan oylara eşit | ✓ geçti | uygun 1024, taahhüt 1014, geçerli oy 1014 |
| zincirden geri okunan paket klasördekiyle aynı | ✓ geçti | 368612 bayt |
| Arweave öğeleri beklenenle bayt bayt aynı | ✓ geçti | 1081 öğe; eksik ya da farklı 0, fazla 0 |
| listeden kurulan fiş taahhüdü imzalı sonuçtakiyle aynı | ✓ geçti | 1014 oy, 32 grup |
| her sahte seçmenin oyu yayımlanan listede | ✓ geçti | 1014 seçmen, 0 eksik ya da farklı |
| harcamalar veritabanına kaydedildi | ✓ geçti | kayıtlı 11 işlem, 82555491 gas (zincirde 11 işlem, 82555491 gas); yüklenen 1081 öğe, maliyeti kayıtsız 0 |
| metriklerde seçmen değeri ve adres yok | ✓ geçti | 7 metrik ucu okundu, 9219 değer tarandı; sorun: yok |
| açık dosyalarda seçmen değeri ve adres yok | ✓ geçti | 27 dosya, 9219 değer tarandı; bulunan dosya: yok |

## Sayım

| Seçenek | Beklenen | İspatlanan |
|---|---:|---:|
| Aday 1 | 339 | 339 |
| Aday 2 | 337 | 337 |
| Boş oy | 338 | 338 |

## Aşamalar

| Aşama | Başlangıç (s) | Süre (s) |
|---|---:|---:|
| hazırlık (anahtarlar, servisler, zincir) | 0,0 | 0,8 |
| sahte seçmenler ve TEST- hesapları | 0,8 | 10,1 |
| e-Devlet kaydı | 10,9 | 11,0 |
| bildirgenin yayımı ve kesim | 21,8 | 17,2 |
| izinler ve taahhütler | 39,0 | 39,4 |
| oylama kökünün imzası | 78,4 | 36,6 |
| oylar | 115,0 | 35,4 |
| kapanış ve birleştirme | 150,4 | 2.614,1 |
| Ethereum ve Arweave yayını | 2.764,6 | 316,3 |
| anket | 3.080,9 | 23,8 |
| son denetimler | 3.104,7 | 3,6 |

## Süreler (ms)

| Ölçüm | n | p50 | p90 | p95 | p99 | en kötü | ortalama |
|---|---:|---:|---:|---:|---:|---:|---:|
| e-Devlet kaydı | 1.024 | 335,2 | 377,0 | 390,1 | 415,2 | 434,9 | 336,4 |
| İzin ispatı (1. ispat) | 1.024 | 303,9 | 425,0 | 476,5 | 537,2 | 639,8 | 304,5 |
| Oy ispatı (2. ispat) | 1.055 | 263,4 | 381,3 | 408,6 | 485,7 | 547,5 | 264,1 |
| İstek süresi (aktarıcı üzerinden) | 4.110 | 148,0 | 280,0 | 308,9 | 386,7 | 773,3 | 156,9 |
| Taahhüt karar süresi | 1.014 | 256,0 | 328,9 | 355,6 | 447,8 | 773,6 | 264,1 |
| Oy karar süresi | 1.014 | 217,2 | 281,3 | 305,7 | 410,0 | 611,5 | 223,6 |

## Ret nedenleri

| Ret | Sayı |
|---|---:|
| taahhüt: bad_request | 10 |
| oy: conflict | 10 |
| oy: duplicate | 10 |
| oy: invalid_proof | 20 |

## Boyutlar

| Ölçüm | Değer |
|---|---:|
| Zincirdeki paket (bayt) | 368.612 |
| Arweave öğe baytları | 151.663.898 |
| Arweave mantıksal öğe sayısı | 1.081 |
| Oy ispatı (bayt) | 118.485–123.734 |
| Son ispat, final.bin (bayt) | 364.998 |
| İzin ispatı (bayt) | 118.445–123.950 |

## Ethereum işlemleri

| # | Tür | Gas | Gas fiyatı (gwei) | Ücret (ETH) | USD |
|---:|---|---:|---:|---:|---:|
| 1 | sstore2_write | 10.637.415 | 0,6744 | 0,007174 | 11,19 |
| 2 | sstore2_write | 10.713.039 | 0,6200 | 0,006642 | 10,36 |
| 3 | sstore2_write | 10.730.607 | 0,5701 | 0,006118 | 9,544 |
| 4 | sstore2_write | 10.724.007 | 0,5244 | 0,005623 | 8,772 |
| 5 | sstore2_write | 10.730.139 | 0,4822 | 0,005175 | 8,072 |
| 6 | sstore2_write | 10.736.523 | 0,4435 | 0,004762 | 7,429 |
| 7 | sstore2_write | 10.736.007 | 0,4079 | 0,004380 | 6,832 |
| 8 | sstore2_write | 5.374.253 | 0,3752 | 0,002016 | 3,145 |
| 9 | register | 500.833 | 0,3367 | 0,0001686 | 0,2631 |
| 10 | nullifiers_record | 1.640.771 | 0,2953 | 0,0004845 | 0,7559 |
| 11 | nullifiers_close | 31.897 | 0,2604 | 0,000008306 | 0,01296 |
| | **toplam (11 işlem)** | **82.555.491** | | **0,04255** | **66,38** |

## Arweave yüklemeleri

| Öğe türü | Öğe | Yüklenen | Maliyeti kayıtsız | Bayt | Kredi | USD |
|---|---:|---:|---:|---:|---:|---:|
| aggregate-proof | 1 | 1 | 0 | 371.430 | 0 | 0 |
| ballot-list | 1 | 1 | 0 | 34.639 | 0 | 0 |
| ballot-proof | 1.014 | 1.014 | 0 | 125.029.228 | 0 | 0 |
| eligibility-tree | 1 | 1 | 0 | 37.306 | 0 | 0 |
| layer-proof | 62 | 62 | 0 | 24.959.231 | 0 | 0 |
| manifest | 1 | 1 | 0 | 10.621 | 0 | 0 |
| voting-tree | 1 | 1 | 0 | 3.473.893 | 0 | 0 |

## Maliyet

| | ETH | Turbo kredisi | USD (ETH) | USD (kredi) | USD |
|---|---:|---:|---:|---:|---:|
| Toplam | 0,04255 | 0 | 66,38 | 0 | 66,38 |
| Sayılan oy başına (1.014 oy) | 0,00004196 | 0 | 0,06546 | 0 | 0,06546 |

Kurlar: 1 ETH = 1.560,00 USD (tahmin (yerel kur, 2026-12-20)); 1 Turbo kredisi (10¹² winc) = 3,31 USD (tahmin (yerel kur, 2026-12-20)).

Anvil'in gas fiyatı yapaydır ve ArLocal ücret almaz: tutarlar bu koşunun harcamasının biçimidir, gerçek ağdaki maliyet değildir (gerçek ağ ölçümleri Faz 14'te).

## Bağımsız doğrulayıcı

`verifier-cli`, bütün servisler durduktan sonra yalnızca Ethereum ve Arweave'den okuyarak, bütün katmanlar ve tam yeniden sayımla: **VALID (14.8 s)**. Çıktının tamamı `verifier.txt`'de.

## Dosyalar

- `charts/ballot_decision.svg`
- `charts/ballot_proof.svg`
- `charts/commitment_decision.svg`
- `charts/gas.svg`
- `charts/permit_proof.svg`
- `charts/phases.svg`
- `charts/register.svg`
- `charts/request.svg`
- `charts/tally.svg`
- `charts/uploads.svg`
- `costs.csv`
- `expected.json`
- `injections.csv`
- `phases.csv`
- `rates.csv`
- `refusals.csv`
- `report.html`
- `run.json`
- `sizes.csv`
- `spending.json`
- `stages.csv`
- `summary.json`
- `summary.md`
- `tally.csv`
- `timings.csv`
- `transactions.csv`
- `uploads.csv`
- `verifier.txt`
