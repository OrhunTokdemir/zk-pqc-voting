# Deney raporu: 64 sahte seçmen, BabyBear⁴, sepolia + turbo-dev

2026-12-22T22:01:07Z · LENOVO ThinkPad X1 Carbon Gen 9 (20XW0055UK) · oylama `51f9da1d48ebab1deab4ef46a0c099506903752f04b31f2a1479ed32`

Testler ve ölçümler sahte seçmenlerle yapılır; sistem gerçek seçmenler içindir.

## Koşu ve cihaz

| Alan | Değer |
|---|---|
| İspat profili | BabyBear⁴ |
| Ethereum / Arweave | sepolia / turbo-dev |
| Seçmen / aday | 64 / 2 |
| Ağaç derinliği / grup boyutu | 7 / 32 |
| Gönderim | aktarıcı (OHTTP) üzerinden |
| Aynı anda ispat / istek | 8 / 32 |
| Karar süresinin başı | isteğin gönderilmesinden |
| Enjeksiyon payları | double %1,0, invalid %1,0, race %1,0, unsigned %1,0, wrong_root %1,0 |
| Cihaz modeli | LENOVO ThinkPad X1 Carbon Gen 9 (20XW0055UK) |
| İşlemci | 11th Gen Intel(R) Core(TM) i7-1165G7 @ 2.80GHz, 8 mantıksal çekirdek (x86_64) |
| RAM | 30,6 GiB; koşuda en çok 22,2 GiB kullanıldı (başta 13,2 GiB) |
| İşletim sistemi | Ubuntu 26.04.1 LTS, Linux 7.0.0-48-generic |
| Postgres | Docker Desktop'ın sanal makinesi: 8 çekirdek, 7,4 GiB |
| Postgres ayarları | shared_buffers 128MB, wal_buffers 4MB, max_wal_size 1GB, max_connections 150, server_version 18.7 |
| Postgres dayanıklılığı | fsync on, synchronous_commit on, full_page_writes on |
| İşçinin aynı anda yaptığı iş | 8 |
| AVX2 / AVX-512 | işlemcide var / var; derlemede yok / yok |
| Konteyner | hayır (makinede, Docker dışında) |
| Rastgelelik | seed yok: seçmen sırları, oylama kimliği ve beklemeler işletim sisteminin rastgele kaynağından; oyların ve enjeksiyonların dağılımı seçeneklerden belirlenir |
| Commit | f92d6a59f0ab |
| Başlangıç (UTC) | 2026-12-22T22:01:07Z |
| devtool tepe belleği | 2.392 MiB |
| Toplam süre | 712 s (11 dk 52 s) |

## Son denetimler (11 / 11 geçti)

| Denetim | Durum | Ayrıntı |
|---|---|---|
| imzasız taahhütler reddedildi | ✓ geçti | 1 gönderildi, 1 reddedildi |
| oy enjeksiyonları reddedildi | ✓ geçti | 4 gönderildi, 4 reddedildi |
| aynı anda gönderilen iki oydan tam biri sayıldı | ✓ geçti | 1 seçmen; önce varan sayıldı: a oyu 0, b oyu 1 kez |
| ankete yalnızca oyun sahibi yanıt verebildi, ilk yanıt geçerli | ✓ geçti | 63 yanıt (onay 48, itiraz 15); 3 hile denemesinden 3 reddedildi; ikinci yanıt ilkini değiştirmedi; yayımlanan toplam: onay 48, itiraz 15 |
| ispatlanan sayım beklenen sayıma eşit | ✓ geçti | beklenen [20, 22, 21], ispatlanan [20, 22, 21] |
| sonuçtaki sayılar ağaçlara ve sayılan oylara eşit | ✓ geçti | uygun 64, taahhüt 63, geçerli oy 63 |
| zincirden geri okunan paket klasördekiyle aynı | ✓ geçti | 371484 bayt |
| fiş taahhüdü (bu koşunun listesinden) imzalı sonuçtakiyle aynı | ✓ geçti | turbo-dev: Arweave'den geri okuma yapılmadı |
| harcamalar veritabanına kaydedildi | ✓ geçti | kayıtlı 19 işlem, 587591890 gas (zincirde 19 işlem, 587591890 gas); yüklenen 70 öğe, maliyeti kayıtsız 0 |
| metriklerde seçmen değeri ve adres yok | ✓ geçti | 7 metrik ucu okundu, 582 değer tarandı; sorun: yok |
| açık dosyalarda seçmen değeri ve adres yok | ✓ geçti | 31 dosya, 582 değer tarandı; bulunan dosya: yok |

## Sayım

| Seçenek | Beklenen | İspatlanan |
|---|---:|---:|
| Aday 1 | 20 | 20 |
| Aday 2 | 22 | 22 |
| Boş oy | 21 | 21 |

## Aşamalar

| Aşama | Başlangıç (s) | Süre (s) |
|---|---:|---:|
| hazırlık (anahtarlar, servisler, zincir) | 0,0 | 1,0 |
| sahte seçmenler ve TEST- hesapları | 1,0 | 0,5 |
| e-Devlet kaydı | 1,5 | 0,6 |
| bildirgenin yayımı ve kesim | 2,0 | 17,1 |
| izinler ve taahhütler | 19,1 | 7,5 |
| oylama kökünün imzası | 26,6 | 54,2 |
| oylar | 80,9 | 8,2 |
| kapanış ve birleştirme | 89,1 | 315,5 |
| Ethereum ve Arweave yayını | 404,5 | 295,9 |
| anket | 700,4 | 7,5 |
| son denetimler | 708,0 | 4,2 |

## Süreler (milisaniye)

| Ölçüm | n | p50 | p90 | p95 | p99 | en kötü | ortalama |
|---|---:|---:|---:|---:|---:|---:|---:|
| e-Devlet kaydı | 64 | 192,2 | 226,5 | 233,4 | 250,2 | 250,2 | 181,6 |
| İzin ispatı (1. ispat) | 64 | 898,7 | 1.215,6 | 1.301,8 | 1.685,4 | 1.685,4 | 914,6 |
| Oy ispatı (2. ispat) | 68 | 923,0 | 1.335,7 | 1.456,6 | 1.614,4 | 1.614,4 | 937,4 |
| İstek süresi (aktarıcı üzerinden) | 261 | 74,9 | 166,0 | 190,0 | 241,7 | 260,0 | 90,5 |
| devtool'un istek sırasında bekleme | 261 | 0,0 | 0,0 | 0,0 | 0,0 | 0,0 | 0,0 |
| Taahhüt karar süresi | 63 | 123,4 | 190,1 | 197,3 | 260,2 | 260,2 | 127,5 |
| Oy karar süresi | 63 | 133,6 | 190,4 | 216,0 | 252,2 | 252,2 | 136,6 |

## İşçinin süresi, adım adım

| İş | Adım | n | Ortalama (ms) | Toplam (s) | Pay (%) |
|---|---|---:|---:|---:|---:|
| Taahhüt | kuyruktan alma | 63 | 11,49 | 0,72 | 18,6 |
| Taahhüt | satırın okunması | 63 | 10,02 | 0,63 | 16,2 |
| Taahhüt | ispat denetimi | 63 | 19,06 | 1,20 | 30,8 |
| Taahhüt | kararın yazılması | 63 | 10,97 | 0,69 | 17,7 |
| Taahhüt | işlemin kapanması (commit) | 63 | 10,36 | 0,65 | 16,7 |
| Taahhüt | toplam | 63 | 61,91 | 3,90 | 100,0 |
| Oy | kuyruktan alma | 66 | 14,60 | 0,96 | 20,6 |
| Oy | satırın okunması | 66 | 14,52 | 0,96 | 20,5 |
| Oy | ispat denetimi | 66 | 15,84 | 1,05 | 22,3 |
| Oy | fiş imzası | 63 | 1,70 | 0,11 | 2,3 |
| Oy | kararın yazılması | 66 | 15,42 | 1,02 | 21,7 |
| Oy | işlemin kapanması (commit) | 66 | 9,01 | 0,59 | 12,7 |
| Oy | toplam | 66 | 71,02 | 4,69 | 100,0 |

## Ret nedenleri

| Ret | Sayı |
|---|---:|
| taahhüt: bad_request | 1 |
| oy: conflict | 1 |
| oy: duplicate | 1 |
| oy: invalid_proof | 2 |

## Boyutlar

| Ölçüm | Boyut |
|---|---:|
| İzin ispatı (en küçük–en büyük) | 118,8–123,1 kB |
| Oy ispatı (en küçük–en büyük) | 118,3–123,1 kB |
| Son ispat (final.bin) | 367,9 kB |
| Zincirdeki paket | 371,5 kB |

## Oyların kapladığı alan

| Ölçüm | Boyut |
|---|---:|
| Gönderilen bütün oylar (67 oy, reddedilenler dahil) | 8,1 MB |
| Sayılan oylar (63 oy) | 7,6 MB |
| Arweave'e yüklenen toplam (70 öğe, bütün türler) | 9,2 MB |

## Ethereum harcaması, kaleme göre

| Kalem | İşlem | Gas | Ücret (SepoliaETH) | USD | Dahil edilme (ort.) |
|---|---:|---:|---:|---:|---:|
| Sonuç paketi (SSTORE2) | 16 | 577.890.600 | 0,000003839 | 0,005996 | 14,1 s |
| Kayıt (ProofRegistry) | 1 | 2.287.261 | 0,000000000073 | 0,0000001143 | 7,3 s |
| N_e listesi (NullifierRegistry) | 2 | 7.414.029 | 0,000000000237 | 0,0000003705 | 24,5 s |
| Toplam | 19 | 587.591.890 | 0,000003839 | 0,005996 |  |

## Ethereum işlemleri

| # | Tür | Gas | Gas fiyatı (gwei) | Ücret (SepoliaETH) | USD |
|---:|---|---:|---:|---:|---:|
| 1 | sstore2_write | 38.204.905 | 0,0001000 | 0,000003822 | 0,005969 |
| 2 | sstore2_write | 38.149.141 | 0,00000003300 | 0,000000001259 | 0,000001966 |
| 3 | sstore2_write | 38.214.205 | 0,00000003200 | 0,000000001223 | 0,000001910 |
| 4 | sstore2_write | 38.214.481 | 0,00000003200 | 0,000000001223 | 0,000001910 |
| 5 | sstore2_write | 38.223.421 | 0,00000003200 | 0,000000001223 | 0,000001910 |
| 6 | sstore2_write | 38.224.273 | 0,00000003200 | 0,000000001223 | 0,000001910 |
| 7 | sstore2_write | 38.216.161 | 0,00000003200 | 0,000000001223 | 0,000001910 |
| 8 | sstore2_write | 38.225.269 | 0,00000003200 | 0,000000001223 | 0,000001910 |
| 9 | sstore2_write | 38.223.589 | 0,00000003100 | 0,000000001185 | 0,000001851 |
| 10 | sstore2_write | 38.224.069 | 0,00000003200 | 0,000000001223 | 0,000001910 |
| 11 | sstore2_write | 38.226.577 | 0,00000003200 | 0,000000001223 | 0,000001911 |
| 12 | sstore2_write | 38.226.589 | 0,00000003200 | 0,000000001223 | 0,000001911 |
| 13 | sstore2_write | 38.226.769 | 0,00000003200 | 0,000000001223 | 0,000001911 |
| 14 | sstore2_write | 38.226.637 | 0,00000003200 | 0,000000001223 | 0,000001911 |
| 15 | sstore2_write | 38.226.301 | 0,00000003200 | 0,000000001223 | 0,000001911 |
| 16 | sstore2_write | 4.638.213 | 0,00000003200 | 0,000000000148 | 0,0000002318 |
| 17 | register | 2.287.261 | 0,00000003200 | 0,000000000073 | 0,0000001143 |
| 18 | nullifiers_record | 7.380.944 | 0,00000003200 | 0,000000000236 | 0,0000003689 |
| 19 | nullifiers_close | 33.085 | 0,00000003100 | 0,000000000001 | 0,000000001602 |
| | **toplam (19 işlem)** | **587.591.890** | | **0,000003839** | **0,005996** |

## Arweave yüklemeleri

| Öğe türü | Öğe | Yüklenen | Maliyeti kayıtsız | Boyut | Kredi | USD |
|---|---:|---:|---:|---:|---:|---:|
| aggregate-proof | 1 | 1 | 0 | 374,3 kB | 0 | 0 |
| ballot-list | 1 | 1 | 0 | 3,3 kB | 0 | 0 |
| ballot-proof | 63 | 63 | 0 | 7,7 MB | 0 | 0 |
| eligibility-tree | 1 | 1 | 0 | 6,6 kB | 0 | 0 |
| layer-proof | 2 | 2 | 0 | 879,6 kB | 0 | 0 |
| manifest | 1 | 1 | 0 | 10,6 kB | 0 | 0 |
| voting-tree | 1 | 1 | 0 | 220,0 kB | 0 | 0 |

## Maliyet (test ağı: gerçek para değil; USD ana ağ kuruyla, tahmin)

| | SepoliaETH | Turbo kredisi | USD (ETH) | USD (kredi) | USD |
|---|---:|---:|---:|---:|---:|
| Toplam | 0,000003839 | 0 | 0,005996 | 0 | 0,005996 |
| Sayılan oy başına (63 oy) | 0,00000006094 | 0 | 0,00009518 | 0 | 0,00009518 |

Kurlar: 1 ETH = 1.561,85 USD, canlı; 1 Turbo kredisi (10¹² winc) = 3,20 USD, canlı; canlı kur 2026-12-22T22:13:00Z UTC'de okundu.

## Ana ağdaki karşılığı (tahmin)

| Ölçüm | Değer |
|---|---|
| Ethereum: bu koşunun gas'ı, ana ağın gas fiyatıyla | 587.591.890 gas × 0,486 gwei = 0,2853 ETH ≈ 445,7 USD; gas fiyatı canlı |
| Turbo kredisinin SOL karşılığı | 0 kredi = 0 SOL ≈ 0 USD; 1 SOL = 19,15 kredi, canlı; 1 SOL = 61,66 USD, canlı |

Sepolia test ağıdır, harcanan ETH gerçek para değildir: USD karşılığı ana ağ kuruyla hesaplanmış bir tahmindir. Sepolia'nın gas fiyatı ana ağınkinden farklıdır; ana ağdaki karşılık ayrıca, koşu günündeki ana ağ gas fiyatıyla tahmin edilir. Sepolia Amsterdam kurallarındadır: ana ağ bu kurallara geçene kadar aynı paket orada yaklaşık 7 kat az gas tüketir. turbo-dev'in kredisi Solana devnet SOL'uyla alınan test kredisidir, gerçek para değildir: SOL ve USD karşılıkları ana ağ fiyatlarıyla hesaplanmış tahminlerdir.

## Bağımsız doğrulayıcı

`verifier-cli`, bütün servisler durduktan sonra yalnızca Ethereum ve Arweave'den okuyarak, bütün katmanlar ve tam yeniden sayımla: **VALID (42.5 s)**. Çıktının tamamı `verifier.txt`'de.

## Dosyalar

- `charts/ballot_decision.svg`
- `charts/ballot_proof.svg`
- `charts/commitment_decision.svg`
- `charts/gas.svg`
- `charts/permit_proof.svg`
- `charts/phases.svg`
- `charts/register.svg`
- `charts/request.svg`
- `charts/request_wait.svg`
- `charts/tally.svg`
- `charts/uploads.svg`
- `costs.csv`
- `expected.json`
- `injections.csv`
- `mainnet_prices.csv`
- `phases.csv`
- `rates.csv`
- `refusals.csv`
- `report.html`
- `run.json`
- `sizes.csv`
- `spending.json`
- `spending_items.csv`
- `stages.csv`
- `summary.json`
- `summary.md`
- `tally.csv`
- `timings.csv`
- `transactions.csv`
- `uploads.csv`
- `verifier.txt`
- `worker_steps.csv`
