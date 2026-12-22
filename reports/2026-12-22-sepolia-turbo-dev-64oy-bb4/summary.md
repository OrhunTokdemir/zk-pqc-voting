# Deney raporu: 64 sahte seçmen, BabyBear⁴, sepolia + turbo-dev

2026-12-22T21:08:05Z · LENOVO ThinkPad X1 Carbon Gen 9 (20XW0055UK) · oylama `259591756f056842038383711bda6575dd75be081c83932de6e33c27`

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
| RAM | 30,6 GiB; koşuda en çok 21,8 GiB kullanıldı (başta 13,3 GiB) |
| İşletim sistemi | Ubuntu 26.04.1 LTS, Linux 7.0.0-48-generic |
| Postgres | Docker Desktop'ın sanal makinesi: 8 çekirdek, 7,4 GiB |
| Postgres ayarları | shared_buffers 128MB, wal_buffers 4MB, max_wal_size 1GB, max_connections 150, server_version 18.7 |
| Postgres dayanıklılığı | fsync on, synchronous_commit on, full_page_writes on |
| İşçinin aynı anda yaptığı iş | 8 |
| AVX2 / AVX-512 | işlemcide var / var; derlemede var / var |
| Konteyner | hayır (makinede, Docker dışında) |
| Rastgelelik | seed yok: seçmen sırları, oylama kimliği ve beklemeler işletim sisteminin rastgele kaynağından; oyların ve enjeksiyonların dağılımı seçeneklerden belirlenir |
| Commit | f92d6a59f0ab |
| Başlangıç (UTC) | 2026-12-22T21:08:05Z |
| devtool tepe belleği | 2.471 MiB |
| Toplam süre | 442 s (7 dk 22 s) |

## Son denetimler (11 / 11 geçti)

| Denetim | Durum | Ayrıntı |
|---|---|---|
| imzasız taahhütler reddedildi | ✓ geçti | 1 gönderildi, 1 reddedildi |
| oy enjeksiyonları reddedildi | ✓ geçti | 4 gönderildi, 4 reddedildi |
| aynı anda gönderilen iki oydan tam biri sayıldı | ✓ geçti | 1 seçmen; önce varan sayıldı: a oyu 1, b oyu 0 kez |
| ankete yalnızca oyun sahibi yanıt verebildi, ilk yanıt geçerli | ✓ geçti | 63 yanıt (onay 48, itiraz 15); 3 hile denemesinden 3 reddedildi; ikinci yanıt ilkini değiştirmedi; yayımlanan toplam: onay 48, itiraz 15 |
| ispatlanan sayım beklenen sayıma eşit | ✓ geçti | beklenen [21, 21, 21], ispatlanan [21, 21, 21] |
| sonuçtaki sayılar ağaçlara ve sayılan oylara eşit | ✓ geçti | uygun 64, taahhüt 63, geçerli oy 63 |
| zincirden geri okunan paket klasördekiyle aynı | ✓ geçti | 366012 bayt |
| fiş taahhüdü (bu koşunun listesinden) imzalı sonuçtakiyle aynı | ✓ geçti | turbo-dev: Arweave'den geri okuma yapılmadı |
| harcamalar veritabanına kaydedildi | ✓ geçti | kayıtlı 18 işlem, 571860239 gas (zincirde 18 işlem, 571860239 gas); yüklenen 70 öğe, maliyeti kayıtsız 0 |
| metriklerde seçmen değeri ve adres yok | ✓ geçti | 7 metrik ucu okundu, 582 değer tarandı; sorun: yok |
| açık dosyalarda seçmen değeri ve adres yok | ✓ geçti | 31 dosya, 582 değer tarandı; bulunan dosya: yok |

## Sayım

| Seçenek | Beklenen | İspatlanan |
|---|---:|---:|
| Aday 1 | 21 | 21 |
| Aday 2 | 21 | 21 |
| Boş oy | 21 | 21 |

## Aşamalar

| Aşama | Başlangıç (s) | Süre (s) |
|---|---:|---:|
| hazırlık (anahtarlar, servisler, zincir) | 0,0 | 1,0 |
| sahte seçmenler ve TEST- hesapları | 1,0 | 0,5 |
| e-Devlet kaydı | 1,4 | 0,4 |
| bildirgenin yayımı ve kesim | 1,9 | 17,1 |
| izinler ve taahhütler | 19,0 | 1,5 |
| oylama kökünün imzası | 20,5 | 58,2 |
| oylar | 78,7 | 1,4 |
| kapanış ve birleştirme | 80,1 | 124,3 |
| Ethereum ve Arweave yayını | 204,4 | 232,7 |
| anket | 437,1 | 1,2 |
| son denetimler | 438,3 | 3,8 |

## Süreler (milisaniye)

| Ölçüm | n | p50 | p90 | p95 | p99 | en kötü | ortalama |
|---|---:|---:|---:|---:|---:|---:|---:|
| e-Devlet kaydı | 64 | 184,4 | 206,0 | 226,5 | 244,2 | 244,2 | 170,1 |
| İzin ispatı (1. ispat) | 64 | 171,3 | 231,6 | 243,5 | 297,0 | 297,0 | 172,4 |
| Oy ispatı (2. ispat) | 68 | 155,1 | 197,6 | 213,1 | 254,0 | 254,0 | 153,1 |
| İstek süresi (aktarıcı üzerinden) | 261 | 71,8 | 182,6 | 200,2 | 261,4 | 298,3 | 98,9 |
| devtool'un istek sırasında bekleme | 261 | 0,0 | 0,0 | 0,0 | 0,0 | 0,0 | 0,0 |
| Taahhüt karar süresi | 63 | 157,9 | 225,8 | 261,0 | 298,6 | 298,6 | 156,6 |
| Oy karar süresi | 63 | 157,0 | 197,3 | 202,5 | 223,2 | 223,2 | 152,3 |

## İşçinin süresi, adım adım

| İş | Adım | n | Ortalama (ms) | Toplam (s) | Pay (%) |
|---|---|---:|---:|---:|---:|
| Taahhüt | kuyruktan alma | 63 | 16,16 | 1,02 | 24,6 |
| Taahhüt | satırın okunması | 63 | 9,63 | 0,61 | 14,7 |
| Taahhüt | ispat denetimi | 63 | 7,72 | 0,49 | 11,8 |
| Taahhüt | kararın yazılması | 63 | 15,11 | 0,95 | 23,0 |
| Taahhüt | işlemin kapanması (commit) | 63 | 16,96 | 1,07 | 25,9 |
| Taahhüt | toplam | 63 | 65,57 | 4,13 | 100,0 |
| Oy | kuyruktan alma | 66 | 13,64 | 0,90 | 19,5 |
| Oy | satırın okunması | 66 | 13,68 | 0,90 | 19,6 |
| Oy | ispat denetimi | 66 | 8,28 | 0,55 | 11,9 |
| Oy | fiş imzası | 63 | 1,99 | 0,13 | 2,7 |
| Oy | kararın yazılması | 66 | 18,52 | 1,22 | 26,6 |
| Oy | işlemin kapanması (commit) | 66 | 13,73 | 0,91 | 19,7 |
| Oy | toplam | 66 | 69,76 | 4,60 | 100,0 |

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
| İzin ispatı (en küçük–en büyük) | 118,8–122,2 kB |
| Oy ispatı (en küçük–en büyük) | 116,9–123,0 kB |
| Son ispat (final.bin) | 362,4 kB |
| Zincirdeki paket | 366,0 kB |

## Oyların kapladığı alan

| Ölçüm | Boyut |
|---|---:|
| Gönderilen bütün oylar (67 oy, reddedilenler dahil) | 8,1 MB |
| Sayılan oylar (63 oy) | 7,6 MB |
| Arweave'e yüklenen toplam (70 öğe, bütün türler) | 9,2 MB |

## Ethereum harcaması, kaleme göre

| Kalem | İşlem | Gas | Ücret (SepoliaETH) | USD | Dahil edilme (ort.) |
|---|---:|---:|---:|---:|---:|
| Sonuç paketi (SSTORE2) | 15 | 569.210.356 | 0,00001721 | 0,02634 | 12,2 s |
| Kayıt (ProofRegistry) | 1 | 2.173.125 | 0,000000000089 | 0,0000001363 | 13,9 s |
| N_e listesi (NullifierRegistry) | 2 | 476.758 | 0,000000000020 | 0,00000002991 | 10,5 s |
| Toplam | 18 | 571.860.239 | 0,00001721 | 0,02634 |  |

## Ethereum işlemleri

| # | Tür | Gas | Gas fiyatı (gwei) | Ücret (SepoliaETH) | USD |
|---:|---|---:|---:|---:|---:|
| 1 | sstore2_write | 38.205.061 | 0,0002000 | 0,000007642 | 0,01169 |
| 2 | sstore2_write | 38.149.669 | 0,0001000 | 0,000003816 | 0,005840 |
| 3 | sstore2_write | 38.214.877 | 0,00005003 | 0,000001912 | 0,002926 |
| 4 | sstore2_write | 38.215.345 | 0,00007503 | 0,000002867 | 0,004388 |
| 5 | sstore2_write | 38.223.469 | 0,00002503 | 0,0000009569 | 0,001464 |
| 6 | sstore2_write | 38.224.105 | 0,00000003500 | 0,000000001338 | 0,000002047 |
| 7 | sstore2_write | 38.216.569 | 0,00000003500 | 0,000000001338 | 0,000002047 |
| 8 | sstore2_write | 38.224.465 | 0,00000003700 | 0,000000001414 | 0,000002164 |
| 9 | sstore2_write | 38.222.425 | 0,00000003700 | 0,000000001414 | 0,000002164 |
| 10 | sstore2_write | 38.223.481 | 0,00000003900 | 0,000000001491 | 0,000002281 |
| 11 | sstore2_write | 38.226.565 | 0,00000003900 | 0,000000001491 | 0,000002281 |
| 12 | sstore2_write | 38.226.721 | 0,00000003900 | 0,000000001491 | 0,000002281 |
| 13 | sstore2_write | 38.226.649 | 0,00000004000 | 0,000000001529 | 0,000002340 |
| 14 | sstore2_write | 38.226.481 | 0,00000004000 | 0,000000001529 | 0,000002340 |
| 15 | sstore2_write | 34.184.474 | 0,00000004100 | 0,000000001402 | 0,000002145 |
| 16 | register | 2.173.125 | 0,00000004100 | 0,000000000089 | 0,0000001363 |
| 17 | nullifiers_record | 443.673 | 0,00000004100 | 0,000000000018 | 0,00000002784 |
| 18 | nullifiers_close | 33.085 | 0,00000004100 | 0,000000000001 | 0,000000002076 |
| | **toplam (18 işlem)** | **571.860.239** | | **0,00001721** | **0,02634** |

## Arweave yüklemeleri

| Öğe türü | Öğe | Yüklenen | Maliyeti kayıtsız | Boyut | Kredi | USD |
|---|---:|---:|---:|---:|---:|---:|
| aggregate-proof | 1 | 1 | 0 | 368,8 kB | 0 | 0 |
| ballot-list | 1 | 1 | 0 | 3,3 kB | 0 | 0 |
| ballot-proof | 63 | 63 | 0 | 7,7 MB | 0 | 0 |
| eligibility-tree | 1 | 1 | 0 | 6,6 kB | 0 | 0 |
| layer-proof | 2 | 2 | 0 | 870,7 kB | 0 | 0 |
| manifest | 1 | 1 | 0 | 10,6 kB | 0 | 0 |
| voting-tree | 1 | 1 | 0 | 220,0 kB | 0 | 0 |

## Maliyet (test ağı: gerçek para değil; USD ana ağ kuruyla, tahmin)

| | SepoliaETH | Turbo kredisi | USD (ETH) | USD (kredi) | USD |
|---|---:|---:|---:|---:|---:|
| Toplam | 0,00001721 | 0 | 0,02634 | 0 | 0,02634 |
| Sayılan oy başına (63 oy) | 0,0000002732 | 0 | 0,0004180 | 0 | 0,0004180 |

Kurlar: 1 ETH = 1.530,33 USD, canlı; 1 Turbo kredisi (10¹² winc) = 3,12 USD, canlı; canlı kur 2026-12-22T21:15:27Z UTC'de okundu.

## Ana ağdaki karşılığı (tahmin)

| Ölçüm | Değer |
|---|---|
| Ethereum: bu koşunun gas'ı, ana ağın gas fiyatıyla | 571.860.239 gas × 0,491 gwei = 0,2807 ETH ≈ 429,5 USD; gas fiyatı canlı |
| Turbo kredisinin SOL karşılığı | 0 kredi = 0 SOL ≈ 0 USD; 1 SOL = 19,16 kredi, canlı; 1 SOL = 60,16 USD, canlı |

Sepolia test ağıdır, harcanan ETH gerçek para değildir: USD karşılığı ana ağ kuruyla hesaplanmış bir tahmindir. Sepolia'nın gas fiyatı ana ağınkinden farklıdır; ana ağdaki karşılık ayrıca, koşu günündeki ana ağ gas fiyatıyla tahmin edilir. Sepolia Amsterdam kurallarındadır: ana ağ bu kurallara geçene kadar aynı paket orada yaklaşık 7 kat az gas tüketir. turbo-dev'in kredisi Solana devnet SOL'uyla alınan test kredisidir, gerçek para değildir: SOL ve USD karşılıkları ana ağ fiyatlarıyla hesaplanmış tahminlerdir.

## Bağımsız doğrulayıcı

`verifier-cli`, bütün servisler durduktan sonra yalnızca Ethereum ve Arweave'den okuyarak, bütün katmanlar ve tam yeniden sayımla: **VALID (22.6 s)**. Çıktının tamamı `verifier.txt`'de.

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
