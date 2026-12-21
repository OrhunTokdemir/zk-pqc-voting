# Deney raporu: 1024 sahte seçmen, BabyBear⁸, anvil + arlocal

2026-12-21T09:18:54Z · commit `6ff4b3843a54` · oylama `181f8e6bd51aeb3a4292b051ebabf600ac6cd23b3c7d292d419b503c`

Testler ve ölçümler sahte seçmenlerle yapılır; sistem gerçek seçmenler içindir.

## Koşu

| Alan | Değer |
|---|---|
| İspat profili | BabyBear⁸ |
| Ethereum / Arweave | anvil / arlocal |
| Seçmen / aday | 1.024 / 2 |
| Ağaç derinliği / grup boyutu | 10 / – (birleştirme yok) |
| Gönderim | aktarıcı (OHTTP) üzerinden |
| Aynı anda ispat / istek | 8 / 32 |
| Enjeksiyon payları | double %1,0, invalid %1,0, race %1,0, unsigned %1,0, wrong_root %1,0 |
| İşlemci | 11th Gen Intel(R) Core(TM) i7-1165G7 @ 2.80GHz, 8 mantıksal çekirdek (x86_64 linux) |
| AVX2 / AVX-512 (işlemci) | var / var |
| AVX2 / AVX-512 (derleme) | var / var |
| Bellek (GB): toplam; koşuda en çok kullanılan (başta) | 30,6; 19,2 (11,8) |
| Konteyner | hayır (makinede, Docker dışında) |
| Rastgelelik | seed yok: seçmen sırları, oylama kimliği ve beklemeler işletim sisteminin rastgele kaynağından; oyların ve enjeksiyonların dağılımı seçeneklerden belirlenir |
| devtool tepe belleği (MiB) | 1.843 |
| Toplam süre (s) | 8.556,7 |

## Son denetimler (13 / 13 geçti)

| Denetim | Durum | Ayrıntı |
|---|---|---|
| imzasız taahhütler reddedildi | ✓ geçti | 10 gönderildi, 10 reddedildi |
| oy enjeksiyonları reddedildi | ✓ geçti | 40 gönderildi, 40 reddedildi |
| aynı anda gönderilen iki oydan tam biri sayıldı | ✓ geçti | 10 seçmen; önce varan sayıldı: a oyu 7, b oyu 3 kez |
| ankete yalnızca oyun sahibi yanıt verebildi, ilk yanıt geçerli | ✓ geçti | 1014 yanıt (onay 761, itiraz 253); 3 hile denemesinden 3 reddedildi; ikinci yanıt ilkini değiştirmedi; yayımlanan toplam: onay 761, itiraz 253 |
| ispatlanan sayım beklenen sayıma eşit | ✓ geçti | beklenen [337, 340, 337], ispatlanan [337, 340, 337] |
| sonuçtaki sayılar ağaçlara ve sayılan oylara eşit | ✓ geçti | uygun 1024, taahhüt 1014, geçerli oy 1014 |
| zincirden geri okunan paket klasördekiyle aynı | ✓ geçti | 3413 bayt |
| Arweave öğeleri beklenenle bayt bayt aynı | ✓ geçti | 1019 öğe; eksik ya da farklı 0, fazla 0 |
| listeden kurulan fiş taahhüdü imzalı sonuçtakiyle aynı | ✓ geçti | 1014 oy, grupsuz (BabyBear⁸) |
| her sahte seçmenin oyu yayımlanan listede | ✓ geçti | 1014 seçmen, 0 eksik ya da farklı |
| harcamalar veritabanına kaydedildi | ✓ geçti | kayıtlı 4 işlem, 2610580 gas (zincirde 4 işlem, 2610580 gas); yüklenen 1019 öğe, maliyeti kayıtsız 0 |
| metriklerde seçmen değeri ve adres yok | ✓ geçti | 7 metrik ucu okundu, 9219 değer tarandı; sorun: yok |
| açık dosyalarda seçmen değeri ve adres yok | ✓ geçti | 27 dosya, 9219 değer tarandı; bulunan dosya: yok |

## Sayım

| Seçenek | Beklenen | İspatlanan |
|---|---:|---:|
| Aday 1 | 337 | 337 |
| Aday 2 | 340 | 340 |
| Boş oy | 337 | 337 |

## Aşamalar

| Aşama | Başlangıç (s) | Süre (s) |
|---|---:|---:|
| hazırlık (anahtarlar, servisler, zincir) | 0,0 | 0,7 |
| sahte seçmenler ve TEST- hesapları | 0,7 | 7,0 |
| e-Devlet kaydı | 7,7 | 9,7 |
| bildirgenin yayımı ve kesim | 17,4 | 17,2 |
| izinler ve taahhütler | 34,5 | 36,1 |
| oylama kökünün imzası | 70,6 | 34,5 |
| oylar | 105,1 | 33,0 |
| kapanış ve yeniden sayım | 138,1 | 8.349,4 |
| Ethereum ve Arweave yayını | 8.487,5 | 7,0 |
| anket | 8.494,5 | 49,4 |
| son denetimler | 8.544,0 | 12,7 |

## Süreler (ms)

| Ölçüm | n | p50 | p90 | p95 | p99 | en kötü | ortalama |
|---|---:|---:|---:|---:|---:|---:|---:|
| e-Devlet kaydı | 1.024 | 321,6 | 365,3 | 378,8 | 400,0 | 426,9 | 297,6 |
| İzin ispatı (1. ispat) | 1.024 | 262,5 | 381,8 | 414,2 | 478,1 | 587,3 | 263,1 |
| Oy ispatı (2. ispat) | 1.055 | 198,4 | 323,1 | 353,0 | 403,5 | 501,4 | 209,7 |
| İstek süresi (aktarıcı üzerinden) | 4.637 | 162,6 | 1.186,5 | 1.216,9 | 1.276,0 | 1.354,1 | 495,1 |
| Taahhüt karar süresi | 1.014 | 3.092,7 | 3.308,5 | 3.369,4 | 5.716,2 | 5.833,9 | 2.694,9 |
| Oy karar süresi | 1.014 | 8.055,7 | 14.895,1 | 15.145,3 | 15.320,2 | 15.479,1 | 8.689,7 |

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
| Zincirdeki paket (bayt) | 3.413 |
| Arweave öğe baytları | 411.424.989 |
| Arweave mantıksal öğe sayısı | 1.019 |
| Oy ispatı (bayt) | 398.118–405.318 |
| İzin ispatı (bayt) | 397.910–406.102 |

## Ethereum işlemleri

| # | Tür | Gas | Gas fiyatı (gwei) | Ücret (ETH) | USD |
|---:|---|---:|---:|---:|---:|
| 1 | sstore2_write | 796.887 | 0,6744 | 0,0005374 | 0,8383 |
| 2 | register | 140.809 | 0,5923 | 0,00008340 | 0,1301 |
| 3 | nullifiers_record | 1.640.999 | 0,5186 | 0,0008511 | 1,328 |
| 4 | nullifiers_close | 31.885 | 0,4573 | 0,00001458 | 0,02275 |
| | **toplam (4 işlem)** | **2.610.580** | | **0,001486** | **2,319** |

## Arweave yüklemeleri

| Öğe türü | Öğe | Yüklenen | Maliyeti kayıtsız | Bayt | Kredi | USD |
|---|---:|---:|---:|---:|---:|---:|
| aggregate-proof | 1 | 1 | 0 | 4.569 | 0 | 0 |
| ballot-list | 1 | 1 | 0 | 63.031 | 0 | 0 |
| ballot-proof | 1.014 | 1.014 | 0 | 412.084.118 | 0 | 0 |
| eligibility-tree | 1 | 1 | 0 | 66.006 | 0 | 0 |
| manifest | 1 | 1 | 0 | 10.620 | 0 | 0 |
| voting-tree | 1 | 1 | 0 | 3.531.256 | 0 | 0 |

## Maliyet

| | ETH | Turbo kredisi | USD (ETH) | USD (kredi) | USD |
|---|---:|---:|---:|---:|---:|
| Toplam | 0,001486 | 0 | 2,319 | 0 | 2,319 |
| Sayılan oy başına (1.014 oy) | 0,000001466 | 0 | 0,002287 | 0 | 0,002287 |

Kurlar: 1 ETH = 1.560,00 USD (tahmin (yerel kur, 2026-12-20)); 1 Turbo kredisi (10¹² winc) = 3,31 USD (tahmin (yerel kur, 2026-12-20)).

Anvil'in gas fiyatı yapaydır ve ArLocal ücret almaz: tutarlar bu koşunun harcamasının biçimidir, gerçek ağdaki maliyet değildir (gerçek ağ ölçümleri Faz 14'te).

## Bağımsız doğrulayıcı

`verifier-cli`, bütün servisler durduktan sonra yalnızca Ethereum ve Arweave'den okuyarak, bütün katmanlar ve tam yeniden sayımla: **VALID (11.4 s)**. Çıktının tamamı `verifier.txt`'de.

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
