# İlerleme

Kararlar: [`docs/decisions.md`](docs/decisions.md). **[ekip]** etiketli görevler ekip arkadaşlarına
verilebilecek, kolay ayrılan işlerdir.

## Kilometre taşları

| Taş | İçerik | Fazlar | Durum |
|---|---|---|---|
| M1 | Yerel uçtan uca: CLI ile tam oylama, Anvil + ArLocal, doğrulama | 0–8 | bitti (PR #16) |
| M2 | Arayüzler: seçmen, admin, doğrulama, sonuç, kurulum | 9–11, 13 | bitti (PR #46) |
| M3 | Gerçek ağ ölçümleri: Sepolia + turbo-dev, 64/256/1.024 oy | 12, 14 | bitti (PR #54): 64 oy gerçek ağda, 256 ve 1.024 tahmin |
| M4 | Teslim: belgeler, raporlar, CI, sürüm | 15 | bitti (PR #64) |
| M5 | Ana ağ denemesi (yalnızca proje sahibi çalıştırır) | runbook | kılavuz hazır (PR #56); uçtan uca deneme, kılavuzdaki eksikler kapanınca |

## Fazlar

| Faz | Konu | Durum |
|---|---|---|
| 0 | Sorular, repo iskeleti, güvenlik | bitti (PR #1) |
| 1 | Ortak çekirdek (core, pq-crypto, api, ayar yükleyici) | bitti (PR #5, #6, #7) |
| 2 | Devreler (izin ispatı, oy ispatı, birleştirme, WASM) | bitti (PR #8) |
| 3 | Veritabanı ve iş kuyruğu | bitti (PR #9) |
| 4 | e-Devlet mock | bitti (PR #10) |
| 5 | Oylama sunucusu ve doğrulama işçisi | bitti (PR #13) |
| 6 | Aktarıcı (OHTTP) | bitti (PR #14) |
| 7 | Zincir: sözleşmeler ve yazıcı | bitti (PR #15) |
| 8 | Arweave yazıcı + devtool | bitti (PR #16) |
| 9 | Seçmen uygulaması | bitti (PR #17, #18) |
| 10 | Admin API ve paneli | bitti (PR #19, #20, #21, #22, #23) |
| 11 | Doğrulayıcı (web + CLI) ve anket | bitti (PR #24, #25, #28, #29) |
| 11b | BabyBear⁸ ispat profili (birleştirmesiz) | bitti (PR #30, #31, #32, #33, #34, #35, #36, #37, #38) |
| 12 | Metrikler ve raporlama | bitti (PR #39, #40, #41, #42, #43) |
| 13 | Kurulum arayüzü | bitti (PR #44, #45, #46) |
| 14 | Gerçek ağ denemeleri | bitti (PR #47–#56) |
| 15 | Uçtan uca testler, belgeler, sürüm | bitti (PR #57–#64) |

## Açık işler

Plandaki fazlar bitti. Kalanların tek listesi budur; hiçbiri için faz ya da tarih ayrılmadı. Bilinen sınırların tamamı:
[`docs/SECURITY.md`](docs/SECURITY.md#5-bilinen-sınırlar).

| İş | Durum | Ayrıntı |
|---|---|---|
| **26 Ocak 2027: ana ağın gas kuralları değişiyor** | Kod değişmezse o tarihten sonra BabyBear⁴ paketi ana ağa yazılamaz ve `chain preview` düşük maliyet gösterir. Sepolia etkilenmez | [`mainnet-runbook.md`](docs/mainnet-runbook.md#26-ocak-2027-gas-kuralları-değişiyor) |
| **Ethereum ana ağında uçtan uca seçim: beş eksik** | Kapatılıp kapatılmayacağı ve ne zaman, proje sahibinin kararı | [`mainnet-runbook.md`](docs/mainnet-runbook.md#uçtan-uca-seçim-için-eksikler), L28 |
| **Arweave ana ağı koşusu** | Kod hazır (PR #60), koşu yapılmadı. Proje sahibi çalıştırır; sonra ölçümler belgelere işlenir | [`mainnet-runbook.md`](docs/mainnet-runbook.md#arweave-ana-ağı-koşusu) |
| **`make demo` ile turbo-dev'de tamamlanmış bir koşu** | Sepolia koşusu tamamlandı (2026-12-24, BabyBear⁸). turbo-dev koşusu 2026-12-24'te iptal edildi: yüklemeler duruyor, bazı parçalar kayboluyordu. Yazıcı düzeltildi (PR #67), koşu yinelenmedi. Proje sahibi yapar | [`USER_GUIDE.md`](docs/USER_GUIDE.md#64-gerçek-ağlar) |
| **Plonky3-recursion PR #484** | Upstream'de açık (2026-12-23'te bakıldı). Birleşince sürüm, proje sahibinin onayıyla yükseltilir ve birleştirme yeniden ölçülür | [`proof-profiles.md`](docs/proof-profiles.md), L17 |
| **Oylama sürerken canlı N_e denetimi** | Gelecek çalışma: sözleşme arayüzünü ve protokolü değiştirir, önce sorulur | Karar kaydı, "Oylama sırasında N_e denetimi"; L13 |
| **Doğrulayıcının e-Devlet anahtarını göstermesi** (bulgu 8) | Sonraya bırakıldı: parmak izi raporda, isteğe bağlı `--edevlet-key` | Karar kaydı, "Bulgu 8"; L14 |
| **Yaması olmayan beş Dependabot uyarısı** | GitHub'da açık duruyor; yama çıkınca güncellenir | Karar kaydı, "ArLocal uyarıları ve Turbo SDK zinciri"; L24 |
| Düşük güçlü cihazda ispat süresi | Ölçülmedi (Faz 9'dan Faz 12'ye bırakılmıştı, yapılmadı) | [`METRICS.md`](docs/METRICS.md) |
| Doğrulayıcının denetim ayrıntıları | Türkçe sayfada da İngilizce ("5 eligible voters") | `crates/verify`, `apps/verifier-web` |
| Kullanılmayan iki ad | `ADMIN_WEB_PORT` ayarı ve `results.aggregate_proof` sütunu | [`api.md`](docs/api.md), [`database.md`](docs/database.md) |

## Faz 0 — Sorular, repo iskeleti, güvenlik

- [x] S0.1–S0.5 soruldu, cevaplar karar kaydında
- [x] `.gitignore`, lisanslar, ilk yayın
- [x] `CLAUDE.md`, `.claude/settings.json`, git kancaları
- [x] `.env.example`, `.env.ci`, README, CITATION, CONTRIBUTING, karar kaydı
- [x] Cargo ve npm workspace iskeleti
- [x] `keys-dev`, `docker-compose.yml`, `make dev`, Makefile
- [x] `doctor`, `check-workflows`, `.gitignore` ve ortam dosyası testleri
- [x] `ci.yml`, `guard.yml`, `dependabot.yml`
- [x] `make ci-local` yeşil; `make dev` kabul denemesi (Postgres, Anvil, ArLocal, Ctrl+C, rol yalıtımı)
- [x] GitHub'da `ci.yml` ve `guard.yml` yeşil (PR #1, 6/6 iş)
- [x] [ekip] issue'ları: #2 (admin CLI), #3 (anket), #4 (Raporlar sayfası)

## Faz 1 — Ortak çekirdek (bitti; PR #5, #6, #7)

- [x] `crates/pq-crypto`: ML-DSA-65 (aws-lc-rs imza, libcrux doğrulama), çapraz testler, ACVP + Wycheproof
      vektörleri; Argon2id (OWASP alt sınırı), AES-256-GCM, SHA-256/SHA3-256.
- [x] `crates/core`: değerler ve türetmeler, Poseidon2 düzenleri, Merkle ağacı, kanonik postcard, bildirge,
      imzalı iletiler; wasm32'ye derleniyor.
- [x] `crates/circuits/src/security.rs`: profil güvenlik hesabı (test). Bulgu: mevcut oy ispatı 101,5 bit tahmini.
- [x] `crates/api`, `crates/config` (Node ile ortak fikstürler), `crates/wasm` bağlantısı.
- [x] README güvenlik düzeyleri bölümü; `make deny`, `make licenses`, `make ci-local` yeşil.
- [x] B6 ölçümleri ve rapor (dal `faz-1-stark-profilleri`, ayrı PR): `reports/2026-12-11-stark-profilleri.md`.
      Bulgu: birleştirme yalnızca BabyBear⁴ ile çalışıyor (recursion 5./8. derece hiding desteklemiyor).
- [x] Varsayılan profil: hedef standart-128, yedek mevcut (karar kaydı, "Varsayılan profil").
- [x] Faz 2 "önce sor" soruları (S2.1–S2.4) ve Faz 10 admin imzası cevaplandı (karar kaydı, "Kapanış soruları");
      imzalı fiş ve oylama derinliği sınırı (10) `core`/`api`'de.
- Faz 2 kabulüne ek: `security.rs` `StarkSecurityParams::from_air` kullanır.
- Faz 2 kabulüne ek: BabyBear⁵ hiding oy ispatlarını birleştirme denemesi (2 gün; yalnızca kütüphane
  bileşenleri, olumsuz testler); sonuç (standart-128 ya da mevcut profile dönüş) karar kaydına yazılır.

## Faz 2 — Devreler (bitti; PR #8)

- [x] Kaynak devreler `crates/circuits`'e taşındı (`plonky3-test-with-wasm@90ee868`): satır programı, hiding
      FRI (blowup 8, 38 sorgu, 16 bit grinding) değişmedi.
- [x] İzin ispatı (1. ispat): uygunluk ağacında üyelik + `C_e`; açık değerler `[kök, oylama_id, C_e]`.
- [x] Oy ispatı (2. ispat): oylama ağacında `C_e` + `N_e` + seçenek sınırı (2–256).
- [x] Birleştirme: `N_e` sırası, grup sınırları, fiş birikimi; açık çıktı oylama kökü, oylama_id, fiş
      taahhüdü, sayım, adet. Grupları birleştirme ağacı (`merge.rs`), seçim düzeyi plan (`election.rs`).
- [x] Zorunlu olumsuz testler: yanlış kök, yanlış oylama_id, başka s'nin `C_e`'si, yanlış `N_e`, seçenek
      dışı oy, birleştiricide aynı `N_e` iki kez (grup içi ve gruplar arası), değiştirilmiş açık girdi.
- [x] WASM: iki ispat Web Worker üzerinden (işleyici + istemci), imzalı kök denetimi, Node testleri.
- [x] `apps/verifier-cli`: `verify-election` mantığı yerel sonuç klasörü üzerinde; bozulmuş klasör testleri.
- [x] `security.rs` `StarkSecurityParams::from_air` ile iki AIR'den okur (oy 327/380, izin 334/409).
- [x] BabyBear⁵ denemesi: tanık düzeyinde çalışıyor, dış ispat sabitlenmiş recursion'da kurulamıyor →
      mevcut profil, 101,5 bit bilinen sınır README ve rapora yazıldı (karar kaydı).
- [x] `docs/METRICS.md`: ispat süresi ve boyutu, WASM paket boyutu, birleştirme ölçümleri.
- [x] Birleştirme ispatının tam güvenlik hesabı: 32'lik grup 90,2 bit tahmini, 74,0 kanıtlanabilir (yalnızca
      birleşik ispatı doğrulayan için); Arweave'deki oy ispatlarından tam yeniden sayım 101,5 bite dayanır.
- [x] CI: `wasm` işi, ağır testler için `e2e.yml`; `cargo-deny` git kaynağı izni.
- Sonraki fazlara devredilenler:
  - Gerçek tarayıcıda Worker denemesi → Faz 9 (seçmen uygulaması).
  - `verifier-cli` ağdan okuma, oy ispatlarını da Arweave'den okuyabilecek biçimde → Faz 11.
  - Tam yeniden sayım (`verifier-cli`: her oy ispatı, `N_e` tekliği, sayım, fiş kökleri) → Faz 11 (2026-12-16'da
    Faz 12'den öne alındı); 1.024 oyla ölçümü Faz 12'de (`make bench-heavy`), gerçek ağ verisiyle Faz 14'te.

## Faz 3 — Veritabanı ve iş kuyruğu (bitti; PR #9)

- [x] `crates/db`: sqlx 0.9.1, çalışma zamanı sorguları (`query!` ailesi `.env` açtığı için `clippy.toml`
      ile yasak), göçler `sqlx::migrate!` ile gömülü; her veritabanının göçünü kendi sahibi rol çalıştırır.
- [x] `voting` şeması: `elections`, `candidates`, `commitments`, `ballots`, `jobs`, `groups`, `results`,
      `poll_responses`, `admin_sessions`, `audit_log`, `wallets`. Zaman damgası yalnızca son üçünde; IP
      sütunu yok (testle).
- [x] `edevlet` şeması: `credentials` (yalnızca `TEST-`, Argon2id), `registrations` (tek etkin K),
      `eligibility_trees`, `approvals` (yalnızca oylama_id, C_e ve imzalı izin), `sessions`.
- [x] Erişim ayrımı: `voting` ↔ `edevlet` bağlantısı reddediliyor (42501); rollerin yönetici yetkisi yok.
- [x] İş kuyruğu: `SKIP LOCKED` ile alma, tamamlanınca silme, deneme sayacı ve `failed`, `LISTEN/NOTIFY`
      ile uyanma (yoklama yedekli), işin yazımlarıyla atomik.
- [x] Tekillik: kabul edilen (oylama_id, C_e) ve sayılan (oylama_id, N_e) için kısmi benzersiz indeksler.
- [x] Kabul testleri: eşzamanlı 8 işçi × 200 iş (her iş tam bir kez), gerçek süreç `SIGKILL` ile
      öldürülünce iş kaybolmuyor, erişim ayrımı.
- [x] `make test-db`, `make ci-local`'de; CI'da `db` işi.

## Faz 4 — e-Devlet mock (bitti; PR #10)

- [x] Tehdit modeli tartışması; kararlar karar kaydında ("Faz 4": oturumsuz kayıt, ayrı kimliksiz dinleyici,
      Origin + JSON, TLS ortak modülü, bayt testleri).
- [x] Göç `0002`: `sessions` kaldırıldı, `elections` eklendi (imzalı bildirge, kesim, sayılar).
- [x] `crates/net`: rustls + aws-lc-rs, yalnızca TLS 1.3, X25519MLKEM768 öncelikli; loopback dışında TLS
      zorunlu; kendi kabul döngüsü (el sıkışma ve başlık süre sınırı, isteğe bağlı keep-alive). Testler:
      el sıkışma X25519MLKEM768, TLS 1.2 reddi, oturum devamının kapatılması.
- [x] `crates/api`: oturumsuz istek türleri (`deny_unknown_fields`), küçük harfli hex, istemci denetimleri
      `verify_registration_ack` ve `verify_permit`.
- [x] `edevlet-mock`: iki dinleyici (kimlikli 8081, kimliksiz 8084). Kayıt ve durum (Argon2id, adres ve
      kimlik hız sınırı, artan bekleme), uygunluk talebi (admin imzası), kesimde ağaç ve imzalı kök, izin
      ucu (1. ispat, aynı C_e'ye aynı izin), sayılar (küçük hücreler gizli, izinler yalnızca toplam).
- [x] Testler (`make test-db`, 11 test): TEST dışı kimlik, tek etkin K ve K'nin bir daha kullanılamaması,
      hız sınırı, CSRF (Origin/JSON, CORS'ta credentials yok), sıkı ayrıştırma, anonim uçta
      Cookie/Authorization reddi, bit çevirme (kayıt ve izin), kesim ve izin akışı.
- [x] Duman testi: gerçek ikili, curl ile (404, 400 çerez, 401, 403 Origin'siz, `connection: close`).
- Sonraki fazlara devredilenler:
  - Uygunluk ağacını voting-server'ın çekip Arweave kuyruğuna koyması → Faz 5.
  - Kimliksiz uçların yalnızca OHTTP ağ geçidinden kabul edilmesi (geliştirme dışı profiller) → Faz 6.
  - İstemci kuralları (`credentials: 'omit'`, en az başlık, rastgele gecikme), e-Devlet anahtarının
    uygulamaya gömülmesi → Faz 9.
  - Sayaçların metrik olarak dışa açılması → Faz 12.

## Faz 5 — Oylama sunucusu ve doğrulama işçisi (bitti; PR #13)

- [x] Faz başı soruları ve kararlar karar kaydında ("Faz 5": reddedilen ispatlar kapanışta silinir;
      katılım canlı, aday sayımı kapanışta; admin geçidi imzalı HTTP uçları; oylama ağacı izinlerle; durum
      sorgusu POST gövdesinde; anket Faz 11'e; ortak HTTP kodu `crates/net`'e).
- [x] `crates/net`: e-Devlet'ten taşınan istek kapısı, hata gövdesi, sıkı ayrıştırma, adres kovası; küçük
      GET istemcisi (düz HTTP yalnızca loopback, TLS'te güven çapası). `decode_canonical` (ispat baytları).
- [x] `crates/api`: oylama istek türleri, fiş denetimi `verify_receipt`, oylama ağacı denetimi
      `check_voting_tree` / `verify_voting_tree`, uygunluk ağacı denetimi `verify_eligibility_tree`.
- [x] Göç `0002`: takvim, uygunluk yaprakları, `voting_trees`, `proof_valid`, karar bildirimi; paylaşılan
      sorgular `turnout` ve `unofficial_tally` (kapanıştan önce `None`).
- [x] `voting-server`: tek kimliksiz dinleyici; bildirge yayını ve imzalı oylama kökü (admin imzası yetki);
      taahhüt ve oy uçları (ucuz ön kontroller, önce kaydet sonra doğrula, ≤1 s karar bekleme), durum
      uçları; zamanlayıcı: **uygunluk ağacını e-Devlet'ten çekip doğrular ve Arweave kuyruğuna koyar (Faz 4
      devri)**, oylama ağacını dondurur, oylamayı açar, kapanışta reddedilen ispatları siler ve sayılan
      oyları Arweave kuyruğuna koyar.
- [x] `verifier-worker`: izin, 1. ve 2. ispat doğrulaması; sıralı karar zinciri; sunucu imzalı fiş.
- [x] Testler (`make test-db`): kabul ölçütleri (önce geçersiz sonra geçerli → geçerli sayılır; iki geçerli
      → küçük sıra numarası, büyük önce doğrulansa da; `SIGKILL` sonrası bütün bekleyenler karara bağlanır;
      loglarda N_e/C_e yok), bit çevirme, uygunluk ağacı bozulmaları, oylama ağacı ve kapanış.
- Sonraki fazlara devredilenler:
  - `verified → stored` (Arweave'e yüklenince) ve yükleme işlerinin yürütülmesi → Faz 8.
  - Grup ve birleştirme işleri (`prove_group`, `merge_groups`), `counting → final` → birleştirici fazı.
  - Kimliksiz uçların yalnızca aktarıcıdan kabul edilmesi, hız sınırı değerlerinin gözden geçirilmesi →
    Faz 6.
  - Admin panelinde katılım ve resmî olmayan sayım, başarısız işlerin yeniden kuyruğa alınması, admin
    CLI'ın bildirge ve kök uçlarını çağırması → Faz 10 (yapıldı).
  - Anket → Faz 11 (issue #3). Sayaçların metrik olarak dışa açılması → Faz 12.

## Faz 6 — Aktarıcı (OHTTP) (bitti; PR #14)

- [x] S6.1 ve faz başı soruları karar kaydında ("Faz 6": `hpke-rs` + libcrux; X-Wing varsayılan, ML-KEM-768
      ayarla; ayrı ağ geçidi süreci + adres listesi; ayrı imzalı anahtar yapılandırması; 320 KiB / 16 KiB
      dolgu; aktarıcıda IP başına 20/60; istemcide rastgele bekleme). Hibrit KEM istisnası `CLAUDE.md`'de.
- [x] `crates/ohttp`: RFC 9458 çerçevesi, anahtar yapılandırması, sabit boyutlu ikili HTTP dolgusu, bekleme;
      RFC 9458 Ek A vektörü, `ohttp` 0.8.0 ile çapraz test (X-Wing'in iki uygulaması), bit çevirme; wasm32.
- [x] `core::statement::OhttpKeys` (admin imzalı) ve cihaz denetimi `zkv_api::ohttp::verify_ohttp_keys`.
- [x] `crates/net`: `POST` istemcisi, `Listener::Oblivious`, ağ geçidi adres kuralı ve iki sınır
      (`VoterAccess`).
- [x] `services/relay-mock`: `relay-mock` (aktarıcı) ve `ohttp-gateway` (ağ geçidi, `print-key-config`).
- [x] **Faz 4–5 devri:** dev dışında seçmen uçları (oylama sunucusunun dört ucu, e-Devlet izni) yalnızca ağ
      geçidinden; hız sınırları gözden geçirildi (ağ geçidi 600/6.000, doğrudan 20/60; e-Devlet iznine adres
      sınırı eklendi).
- [x] Testler: aktarıcı (başlık/IP, içerik görmeme, boyut, hedef listesi, KEM değişimi, adres kuralları, hız
      sınırı, 64 seçmenli tek makine mock oylaması), `make test-db` (ağ geçidi kuralı; gerçek ispatlarla
      aktarıcı üzerinden taahhüt ve oy, fiş doğrulanır).
- [x] Tek makinede yük ölçümü (`relay_load` örneği): sonuçlar [`docs/METRICS.md`](docs/METRICS.md).
- Sonraki fazlara devredilenler:
  - Gerçek ispatlarla aktarıcı üzerinden mock oylama (izin dahil), eşzamanlılığın RAM ve çekirdeğe göre
    sınırlanması, sınırların yeniden gözden geçirilmesi → Faz 8 (devtool).
  - Seçmen uygulamasında OHTTP istemcisi (WASM), gömülü admin anahtarıyla yapılandırma denetimi, rastgele
    bekleme (0–10 s), 400'de yapılandırmayı yeniden çekme → Faz 9.
  - Anahtar yapılandırmasını imzalayan admin aracı, panelde parmak izi → Faz 10 (yapıldı).
  - Aktarıcı üzerinden tek oy ispatı çekme (büyük yanıt sınıfı) → Faz 11.
  - Aktarıcı ve ağ geçidi sayaçlarının metrik olarak dışa açılması → Faz 12.

## Faz 7 — Zincir: sözleşmeler ve yazıcı (bitti; PR #15)

- [x] Sorular karar kaydında ("Faz 7": S7.1 herkese açık Sepolia RPC; S7.2 toplu kök + olay; Foundry
      1.10.1 + solc 0.8.39; Anvil Osaka kurallarıyla, Amsterdam da ölçülür; yazarın kendi alanı; postcard +
      SHA-256 + bytes28 paket; olaylar; `.env` tavanları + ana ağ onayı; ana ağ imzası Foundry `cast` ile;
      RUSTSEC-2026-0387 gerekçeli istisna).
- [x] `contracts/`: `SSTORE2Store`, `ProofRegistry`, iki modlu `NullifierRegistry`; Foundry testleri (birim +
      fuzz); `make deploy-contracts` (bütçe, fiyat tavanı, ana ağ koruması, sırlar argv'de değil).
- [x] `core::ChainPacket`; bildirgede sözleşme adları sabit.
- [x] `crates/chain` (alloy 2.8): plan, yazım, kaldığı yerden sürdürme, geri okuma; bütçe ve tavan koruması;
      ana ağ korumaları ve `cast` imzası; RPC hatalarında sır silme; `anvil-fork` önizlemesi; Etherscan
      fiyatı.
- [x] `aggregator chain write|read|preview`: sonuç klasörünün tutarlılık denetimi (imzalar, zincir, sözleşme
      ve kurum adresi), yazım, geri okuma.
- [x] Testler: `make forge-test`, `make test-chain` (Osaka ve Amsterdam'da bayt bayt geri okuma, kesilen
      yazım, yazar ayrımı, bütçe, `--chain-id 1` ile ana ağ korumaları, fork önizlemesi, CLI); CI'da
      `foundry` işi.
- [x] Disk önlemleri (derleme çıktısı diski doldurdu): küçük hata ayıklama bilgisi, `make disk-check`,
      `make clean-debug` (önce sor).
- [x] Gas ölçümü (64 ve 1.024 N_e, iki kural seti) ve Ethereum'un fiyatlandırma değişikliği:
      [`docs/METRICS.md`](docs/METRICS.md).
- Sonraki fazlara devredilenler:
  - Birleştiricinin `chain_write` kuyruk döngüsü (aynı kod), sonuç klasörüne `result.bin` ve
    `nullifiers.bin` yazılması, devtool ile uçtan uca mock oylama, 1.024 oyluk birleşik ispatın boyutu →
    Faz 8.
  - Doğrulayıcının sonucu zincirden okuması (`reader`) → Faz 11.
  - Sepolia'ya dağıtım, gerçek ücret ölçümü, Sepolia bütçe varsayılanının ayarı → Faz 14 (her işlem
    ayrıca sorulur).
  - Ana ağ runbook'u (komut ve tahmini maliyet; yalnızca proje sahibi çalıştırır) → Faz 15.

## Faz 8 — Arweave yazıcı + devtool (bitti; PR #16)

- [x] Sorular karar kaydında ("Faz 8": etiketler ve Kind değerleri, parça + index biçimi (zstd yok),
      kanonik (N_e, oy) listesi, tek `aggregate` işi, indirilebilir rapor, `.env.e2e` katmanı, turbo-dev
      denemelerini yalnızca proje sahibi çalıştırır, Turbo SDK 2.2.0 lisans kararı).
- [x] Ayar: `ZKV_CONFIG=e2e` katmanı (`.env.e2e`, yalnızca açık değerler, `.env` açılmaz) ve veritabanı
      başına şema (`VOTING_DB_SCHEMA`, `EDEVLET_DB_SCHEMA`; `zkv-db reset-schema` `public`'e dokunmaz).
- [x] `crates/api` yayın öğeleri (bildirge, iki ağaç, oy ispatı, (N_e, oy) listesi, birleşik paket),
      etiketler ve index biçimi; Node ile ortak fikstür.
- [x] Göç `0003`: `arweave_items`, `aggregate` iş türü, `results.chain_done`.
- [x] Oylama sunucusu: öğeler Rust'ta hazırlanıp kuyruğa girer, oy ispatları **N_e sırasıyla**; birleştirme
      kuyruğa konur; sonuç taslağı ve admin imzası uçları; `final` aşaması.
- [x] `services/arweave-writer` (Node, Turbo SDK 2.2.0): ≤100.000 baytlık parçalar + index, yayıncının
      Solana anahtarıyla imza (belirlenimci kimlikler, tekrar yükleme yok), ArLocal ve Turbo taşıyıcıları,
      ana ağ koruması; `make test-arweave`.
- [x] Birleştiricinin kuyruk döngüsü (`aggregator run`): `aggregate` (bellek bütçesi, grup boyutu, sonuç
      klasörü, `nullifiers.bin`) ve `chain_write` (yalnızca anvil; `result.bin`, yazım ve geri okuma,
      `aggregate-proof` öğesi); `make test-aggregator`.
- [x] `apps/devtool`: sahte seçmenlerle bütün bir oylama (`scenario full`), aktarıcı üzerinden gerçek
      ispatlarla; enjeksiyonlar (başka oy için ispat, yanlış kök, ikinci oy, aynı anda iki oy, imzasız
      taahhüt); son denetimler
      (sayım, zincirden geri okuma, ArLocal öğeleri bayt bayt, fiş taahhüdü, her seçmenin oyu, açık dosyalarda
      seçmen değeri yok); `report.html` (grafikler, histogramlar, tablolar). Ana ağ profili yok; tek makine
      kolaylıkları yalnızca `APP_ENV=dev`. Eşzamanlılık çekirdek ve boş belleğe göre.
- [x] `make e2e` (`scripts/e2e`): Postgres, Anvil, ArLocal ve bütün servisler, 8 sahte seçmen; e2e.yml'de
      yeni `e2e` işi (birleştirici döngüsü, yazıcı, `make e2e`; test özetleri, rapor artifact'ı).
      `make e2e-turbo-dev` yalnızca proje sahibi içindir.
- [x] Tek makinede hız sınırları (karar kaydı, 2026-12-14): e-Devlet kaydına da yalnızca dev'de geçerli adres
      muafiyeti (`EDEVLET_RATE_EXEMPT_ADDRS`); aktarıcı muafiyetiyle 1.024 sahte seçmen aktarıcı üzerinden.
      Aynı N_e'li oylar: önce varan geçerli oy sayılır; 409 yalnızca ispatı doğrulanmış bir oy sayıldıysa.
- [x] Çok iş parçacıklı ispat (Plonky3 `parallel`, yalnızca yerel derlemeler): 1.024 oyun birleştirmesi
      38,5 → 14,3 dk ([`docs/METRICS.md`](docs/METRICS.md)).
- [x] **M1:** yerel uçtan uca tam oylama (Anvil + ArLocal, doğrulama): yerelde ve CI'da `make e2e`.
- [x] 1.024 sahte seçmenli uçtan uca koşu (2026-12-16): 49,7 dk, 1.014 oy sayıldı (10 seçmenin taahhüdü bilerek
      imzasız), bütün hatalı denemeler reddedildi, 10/10 son denetim geçti
      ([rapor](reports/2026-12-16-devtool-1024-oy/report.html)).
- [x] Seçmen ispatlarının çok iş parçacıklı ölçümü: oy ispatı 67 → 38 ms ([`docs/METRICS.md`](docs/METRICS.md)).
- [x] Push öncesi yerel denetimler (2026-12-14 ve 16): `make test`, `test-db`, `test-chain`, `test-aggregator`,
      `test-arweave`, `wasm-test`, `test-heavy` (AVX2), `e2e`, `deny`, `licenses`, `check-workflows` geçti.
- [x] Kullanım belgeleri: [`apps/devtool`](apps/devtool/README.md),
      [`services/aggregator`](services/aggregator/README.md),
      [`services/arweave-writer`](services/arweave-writer/README.md).
- Sonraki fazlara devredilenler:
  - Sıfır oylu bir oylamanın sonucu (bugün `no_ballots` ile bekler) → Faz 10 (yapıldı).
  - turbo-dev'den ar.io ağ geçidiyle geri okuma (TLS) ve 1.024 oyluk oylamanın 100 MiB ücretsiz katmanı
    aşması → Faz 14.
  - Bilinen sınırlar karar kaydında ("Birleştirici döngüsü", "devtool ve `make e2e`"): birleştirme işi
    ispat boyunca işlemini (transaction) açık tutar; ArLocal paketteki öğe imzalarını doğrulamaz.
  - **Bilinen sınır:** N_e listesi zincire oylama sonunda toplu yazılır; oylama sürerken sunucudan bağımsız,
    değişmez bir kayıt yoktur (karar kaydı, "Oylama sırasında N_e denetimi").
  - **Gelecek hedefi:** oylama sürerken canlı akıllı sözleşme denetimi; veritabanı sonucu `pending` / onaylandı /
    çift olarak kaydeder → Faz 14'ün Sepolia ölçümlerinden sonra ayrı bir faz (önce sorulur).
  - Seçmen uygulaması fişi saklatır ve liste yayımlanınca denetlemesini hatırlatır → Faz 9.
  - Zincirdeki N_e listesinin ispatla karşılaştırılması ve fişin listede denetlenmesi → Faz 11.
  - **standart-128 profili** (BabyBear⁵, geniş hash'ler, tam yeniden sayım): yapılıp yapılmayacağına Faz 11'in
    sonunda karar verilir; evet ise Faz 12'den önce ayrı faz (karar kaydı, "standart-128 profili ne zaman").
    → Karar: BabyBear⁸ profili, Faz 11b.
  - Faz 9–11 kuralı: arayüzler özetleri, N_e'yi ve ispatları opak bayt dizisi sayar; uzunluklarını (ör. 32 bayt)
    koda yazmaz.
  - AVX-512 ile derleme → Faz 12'nin ağır birleştirmelerinden önce yeniden bakılır.

## Faz 9 — Seçmen uygulaması (bitti)

**1. PR: güvenlik çekirdeği** (bitti; PR #17)

- [x] Sorular karar kaydında ("Faz 9": kurtarma ifadesi BIP-39 İngilizce 24 kelime, PIN kuralları, `use-intl`,
      Playwright, üç okuma ucu, Next.js'in iki lisans istisnası).
- [x] Aynı N_e, iki cihaz: kural ve bilinen sınır karar kaydında; aktarıcı üzerinden iki test (ilk varan geçerli oy
      sayılır; ilk varanın ispatı geçersizse ikinci sayılır).
- [x] Oylama sunucusuna üç okuma ucu: oylama listesi, imzalı sonuç, yayın bilgisi (N_e vermez).
- [x] `crates/wasm`: cihaz nesnesi (`Voter`). s'yi alan ya da döndüren işlev yok; gömülü admin ve e-Devlet
      anahtarlarıyla bildirge, ağ geçidi yapılandırması, ağaçlar, fiş ve sonuç denetimi; OHTTP istemcisi; kurtarma
      ifadesi; PIN → Argon2id → AES-256-GCM (WebCrypto, Rust'tan çağrılır).
- [x] İstemci katmanı (`apps/voter-web/src/core`): Web Worker, tek şifreli IndexedDB kaydı, önce kaydet sonra gönder,
      taahhüt ve oy yalnızca aktarıcıdan, 0–10 s bekleme, yanlış PIN'de artan bekleme, boşta kilitlenme, tek sekme.
- [x] `devtool voter-config` (gömülü açık ayarlar) ve sınama sunucusu (`examples/voter_fixture.rs`: çözülmüş istekleri
      kaydeder, sahte yanıtlar üretir).
- [x] Gerçek tarayıcı testleri (`make browser-test`; Chromium ve Firefox'ta geçti, CI'da Chromium): s hiçbir istekte ve
      depoda yok, K yalnızca kayıtta, yanlış PIN açmıyor, sahte bildirge, anahtar, fiş ve sonuç reddediliyor.
- [x] Tarayıcı ölçümü (`make browser-measure`): ispat başına ~0,6–0,75 s, Argon2id ~0,25 s; `simd128` yavaşlattığı
      için kapalı ([`docs/METRICS.md`](docs/METRICS.md)).

**2. PR: ekranlar** (bitti; PR #18)

- [x] Next.js statik uygulaması (Türkçe + İngilizce): kurulum ve 24 kelime, PIN, e-Devlet mock kaydı ve parmak izi onayı,
      oylama listesi, hazırlık, oy, fiş, sonuç, doğrulama bağlantısı, ayarlar; "denetlenmemiş araştırma kodu" ve "bu N_e ile
      başka bir oy sayıldı" uyarıları.
- [x] Güvenlik başlıkları (CSP) ve yerel statik sunucu; iki lisans istisnası (`scripts/licenses.mjs`, CLAUDE.md).
- [x] Ekranların tarayıcı testi (`make browser-test`, sınama servisleriyle).
- [x] `make e2e` sisteminde baştan sona tarayıcı testi (`make e2e-web`, `devtool scenario full --guest S`): misafir seçmen
      kayıttan imzalı sonuca kadar gidiyor, indirdiği fiş yayımlanan listeyle aynı. `ARGS=--manual` ile tarayıcıyı bir kişi
      kullanır. README'ler.
- Sonraya bırakılanlar:
  - Aday resmi: SHA-256 özeti imzalı bildirgede, resim oylama sunucusundan → Faz 10'un başı (yapıldı).
  - Doğrulama bağlantısının açtığı sayfa → Faz 11. Düşük güçlü cihazda süre ölçümü → Faz 12 (yapılmadı; "Açık işler").
  - Arayüzlerin görsel incelemesi → son fazda ya da sonrasında.

## Faz 10 — Yönetim API'si, admin CLI ve panel (bitti)

**1. PR: aday resmi** (bitti; PR #19)

- [x] Sorular karar kaydında ("Faz 10").
- [x] Bildirge biçimi sürüm 2: adayın isteğe bağlı resminin SHA-256 özeti imzanın altında; başka sürüm reddedilir.
- [x] Resimler (JPEG, PNG; en çok 100.000 bayt, toplam 2.000.000) bildirgeyle birlikte yayımlanır, oylama sunucusundan topluca
      verilir (`GET /v1/elections/{id}/images`), Arweave'e gitmez. Göç 0004.
- [x] Seçmen cihazı yalnızca özeti tutan resmi gösterir; resim yoksa nötr yer tutucu, değiştirilmişse uyarı. Oy verme durmaz.

**2. PR: yönetim çekirdeği** (bitti; PR #20)

- [x] Admin CLI (`apps/admin-cli`): şifreli anahtar dosyası, panel için tek kullanımlık giriş bağlantısı; bildirge, hazırlığın erken
      bitişi, oylama kökü, sonuç ve OHTTP anahtar yapılandırması imzaları. Her imzadan önce denetler, gösterir ve onay ister.
- [x] `admin-api`: oturum, taslaklar, geçitler ve canlı durum, kapanıştan önce 403 dönen sayım, sonuç klasörü, başarısız işler,
      cüzdanlar, parmak izleri, denetim kaydı. Özel anahtar tutmaz. Göç 0006.
- [x] Hiç oy kullanılmamış oylama, yönetimin imzaladığı ispatsız sıfır sonuçla `final` olur.
- [x] Hazırlık imzalı iletiyle erken bitirilebilir (e-Devlet ve oylama sunucusu). Göç 0005 (`voting`), 0003 (`edevlet`).
- [x] Testte gönderilen her bayt kaydedildi: anahtar, parola ve anahtar dosyası hiçbirinde yok.

**3. PR: panel ekranları ve butonla imza** (bitti; PR #21)

- [x] `admin-cli panel`: yönetimin bilgisayarında yalnızca yerel adreste çalışır, paneli sunar, imzayı kendi sürecinde atar. Önce
      denetleyip gösterir, sonra tek kullanımlık onayla yalnızca gösterileni imzalar. Terminal komutları aynı kodu kullanır.
- [x] `apps/admin-web` (Türkçe, İngilizce): oylama listesi, yeni oylama sihirbazı, imzalar, erken bitirme, canlı katılım, sonuç,
      cüzdanlar, anahtar parmak izleri, başarısız işler.
- [x] Seçmen uygulamasının listesi üç başlıkta; hazırlık başlamadan "Şimdi hazırlanın" yazmıyor.
- [x] Paneli elle deneme (8 sahte seçmen, gerçek servisler).

**4. PR: kolay kurulum ve sahte oylama** (bitti; PR #22)

- [x] Takvim başlangıç ve sürelerden hesaplanıyor; oylama ekranı sıradaki adımı butonuyla en üstte söylüyor.
- [x] `make demo`: tek sayfadan sahte oylama; aynı oylamada yönetici ve seçmen olunabiliyor.
- [x] `make e2e-admin`: bu akış gerçek servislerle, tarayıcıda, baştan sona.

**5. PR: panelin ek özellikleri** (bitti; PR #23)

- [x] Aynı N_e'li oylar sırayla kaydedilir: sonraki oy, kaydı süren öncekini geçemez.
- [x] Ana sayfa: uyarılar, imza bekleyenler, sıradaki tarihler. Oylamalarda arama ve filtre.
- [x] Denetim kaydı ekranı (oylamaya ve eyleme göre) ve her oylamanın zaman çizelgesi.
- [x] Oylama kopyalama (tarihler boş gelir); imzalı sonucu CSV ve JSON olarak indirme.

## Bakım (fazlar arası)

- [x] Güvenlik: pre-push gitleaks taraması (PR #11).
- [x] CI test özeti (dal `ci-test-ozeti`): her test işinin özet sayfasında dosyaya göre test tablosu,
      [`docs/TESTS.md`](docs/TESTS.md) kataloğu (eksik girdi CI'ı kırar), `db` işinin adı düzeltildi.
      Dependabot kararı karar kaydında: `tools/arlocal` uyarıları Faz 15'e, ürün kodu uyarıları kendi fazında.

## Faz 11 — Doğrulayıcı (web + CLI) ve anket (bitti)

**1. PR: doğrulama çekirdeği ve CLI** (bitti; PR #24)

- [x] Sorular karar kaydında ("Faz 11"); panelde cüzdan girişi için kısmi karar (açık noktalar Faz 13 planında sorulur).
- [x] Son ispatın altındaki bütün ispatlar Arweave'e yükleniyor (`layer-proof`, göç 0007); sayıları panelde ve seçmen uygulamasında.
- [x] `crates/verify`: oylamayı yalnızca açık kayıtlardan denetler (bildirge, ağaçlar, oy listesi, Ethereum kayıtları, birleşik ispat,
      tam yeniden sayım, fiş). Ağ kodu içermez, wasm32'ye derlenir; devtool da Arweave'i onunla okur.
- [x] `verifier-cli election` ([`apps/verifier-cli`](apps/verifier-cli/README.md)).
- [x] `make e2e` sonunda bütün servisler kapalıyken doğrulama.
- Sonraki fazlara devredilenler: 1.024 oyluk yeniden sayımın ölçümü → Faz 12; gerçek ağdan okuma (Sepolia, ar.io) → Faz 14.

**2. PR: web doğrulayıcısı** (bitti; PR #25, test zamanlaması düzeltmesi PR #28)

- [x] `crates/verify-wasm`: doğrulayıcının tarayıcı paketi, seçmenin paketinden ayrı.
- [x] `apps/verifier-web` ([README](apps/verifier-web/README.md)): Türkçe + İngilizce; `/verify#e=…&n=…` bağlantısı okunur okunmaz adresten
      siliniyor; kendi oyun indirilen listede aranıyor; fiş dosyası sayfada okunuyor, listede olmayan imzalı fiş itiraz kanıtı olarak gösteriliyor;
      küçük oylamada tam yeniden sayım kendiliğinden.
- [x] Tarayıcı testleri (Chromium ve Firefox): servis yokken doğrulama, sahte yayıncı, değiştirilmiş liste, bozuk ispat, hiçbir istekte N_e yok.
- [x] `make e2e-web` sonunda servisler kapalıyken sayfa tarayıcıda doğruluyor; `make demo`'da "Doğrulayıcı" düğmesi ve seçmen uygulamasından bağlantı.

**3. PR: anket** (bitti; PR #29, issue #3)

- [x] Anket ispatı: oy devresi, Fiat–Shamir başlangıcına "anket" etiketi ve yanıt eklenerek; başkasının N_e'siyle yanıt verilemiyor,
      yanıt değiştirilemiyor, yayımlanmış oy ispatı anket yanıtı olarak geçmiyor.
- [x] Oylama sunucusu: `POST /v1/survey` (aktarıcıdan), `GET /v1/elections/{id}/survey` (yalnızca toplamlar); ilk geçerli yanıt kesin;
      yalnızca (oylama, N_e, yanıt) saklanıyor.
- [x] Seçmen uygulamasının sonuç ekranında anket; panelde toplamlar; devtool'da sahte yanıtlar ve hile denemeleri.
- [x] Ek ispat profili kararı (karar kaydı, "Ek ispat profili"; [`docs/proof-profiles.md`](docs/proof-profiles.md)).
- Sonraki fazlara devredilenler:
  - BabyBear⁸ profili (geniş hash'ler, birleştirmesiz) → Faz 11b.
  - Plonky3-recursion'daki açık düzeltme (PR #484, hiding doğrulayıcıda eksik kısıt): birleşik ispata tek başına dayanan denetimi
    etkiler, tam yeniden sayım etkilenmez. Bilinen sınır ve imza öncesi yeniden sayım → Faz 11b; sürüm yükseltmesi upstream
    birleştirince (proje sahibinin onayıyla), birleştirmenin yeniden ölçümü Faz 12'de.
  - Dependabot'un Arweave yükleyicisi güncellemeleri (#26, #27, büyük sürüm) → Faz 14'te yapıldı (PR #48).

## Faz 11b — BabyBear⁸ ispat profili (bitti)

Kararlar karar kaydında ("Faz 11b"); gerekçe ve sınırlar [`docs/proof-profiles.md`](docs/proof-profiles.md).

**1. PR: kararlar ve belgeler** (bitti; PR #30)

- [x] Faz başı denetimleri: main'in CI'ı yeşil; Plonky3-recursion PR #484 açık, sabit `3a69ba6` upstream'in son commit'i.
- [x] Kararlar: ad ve başlık değeri, FRI (76 sorgu, kanıtlanabilir 129,8), 15 elemanlı özet ve Merkle etiketi, tuz 5, iç katmanın
      ölçülmesi, iki K, bildirge sürüm 3, zincire SHA-256(N_e) ve ispatsız imzalı sonuç, PR #484, Faz 11'in açık işlerinin yeri.
- [x] PR #484 bilinen sınır olarak yazıldı; `verifier-cli --recount` önerilen yol, CLI yeniden sayım yapılmadığında bunu söylüyor.
- [x] README'de kuantum değerlerinin ifadesi düzeltildi; iki araştırma raporu tarihli adlarla repoda, kaynakları denetlendi.

**2. PR: çekirdek ve devreler** (bitti; PR #31)

- [x] `crates/core`: hash takımları (`suite`: dar genişlik 16, geniş genişlik 32), 60 baytlık geniş özet, genişlik-32 Poseidon2
      (Plonky3'ün bilinen cevabıyla), etiketli Merkle düğümü, geniş K, C_e, N_e ve fiş yaprağı (aynı s'den, sabitlenmiş değerlerle).
- [x] `crates/circuits`: satır programı ve iki AIR hash takımına göre genel; varsayılan profilin AIR'leri ve testleri değişmedi.
      Geniş takımın serbest girdi hücreleri kısıtlı (olumsuz testle).
- [x] `stark_bb8`: BabyBear⁸, 76 sorgu, tuz 5, 8 rastgele kod sözcüğü; izin, oy ve anket ispatı. Güvenlik hesabı (kanıtlanabilir 129,8)
      yapılandırmaya testle bağlı.
- [x] İç katman ölçüldü (Poseidon2-32, SHA-256, BLAKE3; native, AVX2, WASM) ve **SHA-256** seçildi
      ([rapor](reports/2026-12-18-babybear8-ic-katman.md)): tarayıcıda oy ispatı 242 ms, ~400 KB.

**3a. PR: biçimler** (bitti; PR #32)

- [x] Bildirge sürüm 3: `proof_profile` (`BabyBear4 { group_size }` ya da `BabyBear8`); sürüm 2 reddediliyor.
- [x] BabyBear⁸'in imzalı iletileri kendi alan etiketleriyle; zincir paketi sürüm 2 (ispatsız imzalı sonuç).

**3b. PR: servisler** (bitti; PR #33)

- [x] Kayıt iki K taşıyor; e-Devlet ikisini saklıyor, iki onay dönüyor, uygunluk ağacını ve izni oylamanın profiline göre kuruyor.
- [x] Göçler (32 ya da 60 baytlık özetler); API'de BabyBear⁸ gövdeleri, öteki profilin gövdesi her uçta reddediliyor.
- [x] Oylama sunucusu ve doğrulama işçisi: geniş taahhüt, oy, fiş, ağaçlar, sonuç, anket ve Arweave öğeleri (60 baytlık N_e).
- [x] OHTTP: BabyBear⁸ oylamasının her isteği 2 kova (640 KiB).
- [x] Birleştirici: BabyBear⁸ oylaması her oy ispatı tek tek doğrulanarak sayılıyor; zincire ispatsız paket ve SHA-256(N_e)
      kaydı (Anvil'de sınandı); zincir okuyucusu iki paketi de çözüyor.

**4a. PR: doğrulayıcılar ve imza** (bitti; PR #34. PR 4 ikiye bölündü, karar kaydında)

- [x] Birleştirici: sonuç klasörü (iki profilde) yayımlanan oy listesini ve her oyun yayımlanan öğesini taşıyor; sayımda BabyBear⁸
      ispatları bütün çekirdeklerde doğrulanıyor.
- [x] `crates/verify`: BabyBear⁸ yolu (ispatsız sonuç paketi, SHA-256(N_e) kaydı, geniş fiş ve N_e); yeniden sayım zorunlu, yapılmadan
      hüküm "tam denetlenemedi".
- [x] verifier-cli: `election` BabyBear⁸'de her zaman yeniden sayıyor; `verify` (imza öncesi denetim) iki profilde tam yeniden sayım
      yapıyor ve BabyBear⁸ klasörünü okuyor.
- [x] admin-cli: oy içeren sonuç yalnızca yeniden sayımdan sonra imzalanıyor; BabyBear⁸'in geniş kökü ve sonucu imzalanıyor.
- [x] verifier-web: profil adı ve açıklaması; BabyBear⁸ yeniden sayımdan önce "doğrulandı" görünmüyor; profile göre indirme tahmini.
- [x] "NIST uyumlu" kuralı ve koddan doğrulanmış standart listesi (README "Uyulan standartlar").
- [x] Ayrı ispatların boyutu ölçüldü ve belgelendi ([`proof-profiles.md`](docs/proof-profiles.md), "Ayrı ispatların boyutu").

**4b-i. PR: cihaz ve uçtan uca** (bitti; PR #35. PR 4b ikiye bölündü, karar kaydında)

- [x] Seçmen cihazı (`crates/wasm`): durum makinesi bir kez yazıldı, oylamanın imzalı profiline göre çalışıyor
      (`zkv_api::profile`, `zkv_circuits::voter`). BabyBear⁸'de geniş C_e ve N_e, BabyBear⁸ ispatları, geniş fiş denetimi; her istek
      2 kovaya dolgulanıyor; fişteki N_e 120 hex.
- [x] Yerel kayıt sürüm 3: izin ve fiş profil etiketli, bildirgeyle uyuşmayan kayıt reddediliyor; eski kayıt kendi hatasıyla
      (`old_record`, "24 kelimeyle geri yükleyin").
- [x] admin-api: taslakta `proof_profile` (verilmezse BabyBear⁴); panel cevapları BabyBear⁸ seçiminin uygunluk kökünü ve imzalı
      sonucunu okuyor.
- [x] admin-cli: gerçek servislerle BabyBear⁸ ağ testi (geniş kök, sayımın klasörü, geniş sonuç).
- [x] devtool: cihaz, anket, misafir ve senaryo profile göre genel; `scenario full --profile babybear8`; imza öncesi denetim
      `AnyResult::Wide` ile; raporda profil adı.
- [x] `make e2e PROFILE=babybear8`; `e2e.yml`'de BabyBear⁸ seçimi aynı işte ikinci adım olarak.
- [x] README'de CI ve lisans rozetleri.

**Ara PR: CI süresi** (bitti; PR #36. Karar kaydında "CI süresi")

- [x] `e2e.yml`'de üç uçtan uca seçim (sahte seçmenler, tarayıcıdaki seçmen, panel) ayrı koşucularda aynı anda; tek
      paylaşılan Rust önbelleği.
- [x] Panel testinin takvimi test koşusu için kısaltıldı (kayıt 2–3 dk sonra, hazırlık 3, ara 1, oylama 2 dk); test pencere
      payını raporuna yazıyor; kabul ölçütü yerelde 1 ve CI'da 3 koşu, her pencerede ~60 s pay.

**4b-ii. PR: ekranlar** (bitti; PR #37. Karar kaydında "Ekranlar — teknik")

- [x] Seçmen uygulaması: oylamanın ispat profili adıyla ve tek cümlelik anlamıyla (TR + EN); BabyBear⁸ ispatları sürerken not;
      sonuç sayfası doğrulamanın yeniden sayımla olduğunu söylüyor. Tarayıcı testi BabyBear⁸ oylamasında 2 kovayı ve 120 hex N_e'yi
      görüyor.
- [x] Panel: sihirbazda BabyBear⁴ / BabyBear⁸ seçimi (açıklamalı, BabyBear⁴ önceden seçili); içerikte "İspat profili" ve "Sayımın
      ispatı"; BabyBear⁸'in Arweave öğesi "imzalı sonuç (ispatsız)", imzalı sonucun notu yeniden sayım; kopya profili getiriyor.
- [x] `make e2e-web PROFILE=babybear8`; CI'da `e2e-web` iki profilde aynı anda.
- [x] Sahte oylama sayfası (`make demo`): sahte seçmenlerin ispat profili seçiliyor; devtool'un reddettiği oylamanın nedeni sayfada.

**5. PR: ölçüm ve kapanış** (bitti; PR #38. Karar kaydında "1.024 oyluk ölçümün kapsamı")

- [x] Faz sonu denetimleri: #37 birleştirildi; Plonky3-recursion PR #484 hâlâ açık, sabit `3a69ba6` upstream'in son commit'i.
- [x] [`docs/METRICS.md`](docs/METRICS.md), "Faz 11b ölçümleri": iki profilin izin ve oy ispatı native (genel, AVX2, AVX-512; 1 ve 8
      iş parçacığı, tepe bellek), WASM (Node) ve tarayıcıda (Chromium, Firefox; `simd128` kapalı ve açık); ispat ve paket boyutları;
      1.024 oyluk BabyBear⁸ oylaması ve bağımsız yeniden sayımı (yerelde, AVX-512). Ham sonuçlar ve araçlar
      [`reports/2026-12-20-faz-11b-olcumler/`](reports/2026-12-20-faz-11b-olcumler/).
- [x] README: güvenlik tablosunda BabyBear⁸ sütunu (var olan değerler aynı), İngilizce özette not;
      [`docs/proof-profiles.md`](docs/proof-profiles.md) son hâli.

**Faz sonu özeti.** BabyBear⁸ profili uçtan uca çalışıyor: kanıtlanabilir 129,8 bit (genel düzey 128, iç katmanın SHA-256'sı),
birleştirme yok, sayım ve bağımsız doğrulama her oy ispatını tek tek doğrular. Ölçümlerde ispat ~403 KB (BabyBear⁴ ~121 KB) ama
daha hızlı (tarayıcıda oy ispatı ~270 ms, BabyBear⁴'te ~540 ms); 1.024 oyun yerel bağımsız yeniden sayımı 7,5 s. Bulgular:
`simd128` BabyBear⁸'i hızlandırıyor, BabyBear⁴'ü yavaşlatıyor (uygulama `simd128`'siz kalır); BabyBear⁸'de sunucunun taahhüt ve oy
kararları yavaş (Faz 12'ye); ArLocal'a yükleme yerel koşuların darboğazı.

**Faz 12'ye devredilen:** oylama başına harcamalar (işlem başına ETH ücreti ve Turbo kredisi, toplamlarıyla) veritabanına
kaydedilir ve oylama raporunda gösterilir (karar kaydı, "Oylama başına harcamaların kaydı"). BabyBear⁴'ün 1.024 oyluk koşusu ve yeniden sayımı,
güncel metriklerle (karar kaydı, "1.024 oyluk ölçümün kapsamı"). BabyBear⁸'de taahhüt ve oy kararlarının
yavaşlığının nedeni (1.024 oyda p50 5,1 ve 7,7 s; [`METRICS.md`](docs/METRICS.md), "Faz 11b ölçümleri").

## Faz 12 — Metrikler ve raporlama (bitti)

Kararlar karar kaydında ("Faz 12"); metriklerin tanımları [`docs/METRICS.md`](docs/METRICS.md), "Canlı metrikler".

**1. PR: canlı metrikler** (bitti; PR #39)

- [x] Faz başı denetimleri: #38 birleştirildi; Plonky3-recursion PR #484 hâlâ açık.
- [x] S12.1 (Prometheus + Grafana; grafikler ayrı SVG), açık oylama raporu (Arweave'e değil, panelde ve dışa aktarımda), USD
      (canlı kur, okunamazsa 2026-12-20'nin yerel değeri) karar kaydında.
- [x] `crates/metrics`: Prometheus metin biçimi elle; etiket değerleri sabit, gizlilik denetimi (`check_private`).
- [x] Her serviste ayrı portta, yalnızca loopback'te `/metrics`: HTTP istekleri (yol şablonuyla), e-Devlet, oylama sunucusu,
      aktarıcı ve ağ geçidi sayaçları; işçinin kararları, doğrulama ve iş süreleri, kuyruk derinliği ve en eski işin yaşı;
      birleştirme süreleri ve belleği, BabyBear⁸ sayımının doğrulama süresi; Ethereum işlemlerinin gas'ı, ücreti, dahil edilme
      süresi; Arweave yüklemelerinin baytı, süresi, kredisi.
- [x] Uçtan uca testte yeni son denetim: metriklerde seçmen değeri ve adres yok.

**2. PR: Prometheus ve Grafana** (bitti; PR #40. Karar kaydında "Prometheus ve Grafana")

- [x] `metrics` profilinde Prometheus ve Grafana (sürüm ve digest'le sabit imajlar), yalnızca 127.0.0.1'de; `make metrics-up` /
      `make metrics-down`. Docker Engine'de host ağı; Docker Desktop'ta kendi ağı ve `host.docker.internal`.
- [x] Hedef listesi ayardan (`scripts/metrics-targets.mjs`); dört pano ("Oylama canlı", "Birleştirme ve sayım", "Zincir ve Arweave
      maliyeti", "Servis sağlığı"); Grafana parolası `make keys-dev`'in ürettiği dosyada (`GRAFANA_ADMIN_PASSWORD_FILE`).
- [x] Testler: hedefler yalnızca loopback'te; panolar geçerli ve yalnızca `docs/METRICS.md`'deki metrikleri okuyor.
- [x] Canlı servislerle deneme (`make e2e`): çalışan yedi servisin hedefi `up`, 48 sorgunun 38'i veri verdi (boşların nedeni karar kaydında).

**3. PR: oylama başına harcamalar ve "Raporlar"** (bitti; PR #41. Karar kaydında "Harcamaların kaydı", "Harcamalar ve
"Raporlar"")

- [x] Migration 0009: `chain_transactions` (işlem başına gas, etkin gas fiyatı, ücret wei) ve `arweave_items`'ta yüklenen bayt ve
      Turbo kredisi. Zaman ve adres sütunu yok.
- [x] Toplayıcının `chain_write` işi ve elle `aggregator chain write` her kazılan işlemi kaydediyor (yarıda kalan yazımınkiler
      dahil); Arweave yazıcısı her yüklemenin baytını ve kredisini.
- [x] Yönetim API'sinde oylama raporu; USD kuru canlı (Coinbase, Turbo), okunamazsa 2026-12-20'nin yerel değeri ("tahmin").
- [x] Panelde "Raporlar": sayılar, işlemler, yüklemeler, ETH, kredi ve USD; JSON ve CSV dışa aktarım.
- [x] `wallet_balance` metriği ve maliyet panosunda bakiyeler; `.env.example`'daki kredi notu tahmin olarak düzeltildi.
- [x] Uçtan uca testte yeni son denetim: harcamalar veritabanına kaydedildi.

**4. PR: deney raporları** (bitti; PR #42. Karar kaydında "Deney raporları")

- [x] Faz başı denetimi: #41 birleştirildi; Plonky3-recursion PR #484 hâlâ açık.
- [x] Koşu klasöründe `run.json` (commit, işlemci, bellek, AVX2/AVX-512 işlemcide ve derlemede, konteyner dışı, profiller, derinlik,
      grup, seçmen, seed yok ve nedeni, makinenin bellek kullanımı) ve `spending.json` (PR 3'ün harcama kaydı ve kullanılan kur).
- [x] `devtool report`: `reports/<gün>-<eth>-<arweave>-<N>oy-<bb4|bb8>/` altında `summary.md`, CSV'ler (aşamalar, yüzdelikler p95
      dahil, sayım, ret, işlemler, yüklemeler, oy başına maliyet, kurlar), ayrı SVG grafikler, `report.html`; aynı girdi aynı bayt.
- [x] `make report`, `make report-paper` (deneyler yan yana Markdown tablolar), `make bench` (64 seçmen), `make bench-heavy`
      (1.024 seçmen, AVX-512), makinede, Docker dışında; bağımsız doğrulayıcının çıktısı rapora giriyor.
- [x] `heavy.yml`: 64 ve 256 seçmen, iki profil, elle ve haftalık, yalnızca `main`; raporlar artifact.

**5. PR: 1.024 oyluk koşular ve kararların yavaşlığı** (bitti; PR #43. Karar kaydında "1.024 oyluk koşular ve BabyBear⁸
kararlarının yavaşlığı")

- [x] Faz sonu denetimleri: `heavy.yml`'in ilk çalıştırması dört işte geçti, 256 seçmen 16 GB'a sığdı (en çok 11,5 GB);
      Plonky3-recursion PR #484 hâlâ açık.
- [x] [`docs/METRICS.md`](docs/METRICS.md), "Faz 12 ölçümleri": `heavy.yml`'in 64 ve 256 seçmeni (GitHub, AVX2); yerelde 1.024
      seçmen, iki profil (`make bench-heavy`, AVX-512) ve bağımsız yeniden sayımları. Raporlar
      [`reports/2026-12-21-anvil-arlocal-1024oy-bb4/`](reports/2026-12-21-anvil-arlocal-1024oy-bb4/) ve `-bb8/`.
- [x] BabyBear⁸ kararlarının yavaşlığının nedeni ölçüldü: işçinin kuyruğu ve devtool'un istek sınırı; doğrulama değil. Oylama
      sunucusunda `submission_record_seconds` ve `decision_wait_seconds`; örnekleyici ve çözümleyici
      [`reports/2026-12-21-faz-12-olcumler/`](reports/2026-12-21-faz-12-olcumler/).
- [x] devtool `run.json`'ın commit'ini koşunun başında okuyor; `make report-paper` yalnızca deney klasörlerini alıyor.

**Faz sonu özeti.** Servislerin canlı metrikleri, Prometheus ve Grafana panoları, oylama başına harcamalar ve panelde "Raporlar",
devtool'un deney raporları (`make bench`, `make bench-heavy`, `make report-paper`, `heavy.yml`) hazır. 1.024 seçmende iki profil
de 1.014 oyu doğru saydı; bağımsız doğrulayıcı ArLocal'dan BabyBear⁴'ü 14,8 s'de (bütün katmanlar ve yeniden sayım) doğruladı.
BabyBear⁸'in yavaş kararları bu makinede işçinin kuyruğundan ve ölçüm düzeneğinin istek sınırından geliyor; 256 seçmende kararlar
iki profilde ~40–50 ms. Yerel koşuların darboğazı ArLocal'a yükleme.

Sonraki fazlara devredilenler:
- 1.024 oyluk koşuların turbo-dev'e yüklenmesi → Faz 14'ün ilk PR'ı: turbo-dev'de açıkça istenen ücretli yükleme ve `--bench` ile
  `--turbo-dev` birlikte (karar kaydı, "turbo-dev'de 1.024 oy"). Koşuları proje sahibi çalıştırır.
- Deney raporları → Faz 13 (karar kaydı, "Raporlarda cihaz bilgisi ve okunaklılık"): koşulan cihazın bilgisi (model, işlemci, RAM,
  işletim sistemi); boyutlar kB / MB / GB ile ve oyların kapladığı toplam alan; test ağlarında da harcanan ETH, SOL ve kredi, ana ağ
  kuruyla USD karşılığı (tahmin); rapor ekranlarının okunaklılığı.
- Gerçek kurulumda işçinin eşzamanlılığı ve Postgres'in ayarı (BabyBear⁸'in karar süresi buna bağlı) → Faz 14, gerçek ağ ölçümleriyle.

## Faz 13 — Kurulum arayüzü ve deney raporları (bitti)

Kararlar karar kaydında ("Faz 13"). Efor: ilk iki PR `xhigh` (sırları işliyor), raporlar `high`.

**1. PR: cüzdan anahtarları kendi dosyalarında, `.env`'e yazım** (bitti; PR #44. Karar kaydında "Cüzdan anahtarlarının yeri",
"Cüzdan dosyaları ve `.env`'e yazım")

- [x] Faz başı denetimleri: Faz 12 birleştirildi (`main` `dedee43`); Plonky3-recursion PR #484 hâlâ açık.
- [x] S13.1 (Node), Faz 10'un açık cüzdan soruları (anahtar kendi 0600 dosyasında; yalnızca kurulum arayüzünden, TLS gerekmez), rapor
      ekleri (Postgres'in yeri, ana ağ gas tahmini) karar kaydında.
- [x] `SEPOLIA_PRIVATE_KEY_FILE`, `SOLANA_PRIVATE_KEY_FILE`, `ARWEAVE_JWK_FILE` (`secrets/wallets/`, 0600); okuyucular: `crates/chain`,
      Arweave yazıcısı, `deploy-contracts`, `make doctor`. `.env`'de kalan eski satır reddediliyor.
- [x] `make wallets-migrate`: eski satırları 0600 dosyalara taşır, değer basmaz, hiçbir şeyin üzerine yazmaz.
- [x] `scripts/lib/envfile.mjs`'e yazım (`updateEnvFile`): yalnızca değişen satırlar, yorumlar korunur, geçici dosya + yeniden
      adlandırma, mod 0600.

**2. PR: kurulum arayüzü** (bitti; PR #45. Karar kaydında "Kurulum arayüzü — teknik")

- [x] `make setup-ui`: yalnızca 127.0.0.1; terminalde tek kullanımlık bağlantı; `Host`, `Origin`, `Sec-Fetch-Site` denetimi ve CSRF belirteci.
- [x] Gruplar: Ethereum, Ana ağ (yalnızca keystore yolu / Ledger ve bütçe), Solana devnet, Arweave (JWK içe aktarma), ML-DSA, OHTTP,
      Grafana, Veritabanı ("Eksikleri üret").
- [x] Kaydedilen sır geri gösterilmez: yalnızca "ayarlı", adres ve bakiyeler (Sepolia ETH, devnet SOL, Turbo test kredisi).
- [x] Testler: hiçbir yanıtta sır yok (gerçek tarayıcıda ağ trafiği kaydedilerek), 0600, yorumlar korunuyor, yalnızca yerel, CSRF.

**3. PR: deney raporları** (bitti; PR #46. Karar kaydında "Deney raporları — teknik (PR 3)", "Cihaz modeli ve makinenin adı")

- [x] `run.json`'da cihaz modeli (üretici + model; CI'da runner türü), işletim sistemi ve Postgres'in yeri (Docker Engine ya da Docker
      Desktop'ın sanal makinesi, çekirdek ve bellek); raporun "Koşu ve cihaz" tablosunda ve `make report-paper`'da.
- [x] Gizlilik: koşunun son denetimi ve bir test, `run.json` ve raporun bütün dosyalarında makinenin adını, kullanıcı adını ve ev
      dizinini arar (makinenin adı yalnızca cihaz modelinin bir kelimesiyse modelin içinde kalabilir).
- [x] Boyutlar kB / MB / GB ile (ondalık), tam bayt CSV'de; oyların kapladığı alan: gönderilen bütün oylar ve sayılan oylar, Arweave
      toplamının yanında.
- [x] Test ağlarının harcaması "gerçek para değil; ana ağ kuruyla tahmin" diye; turbo-dev kredisinin SOL karşılığı; koşunun gas'ının
      ana ağ gas fiyatıyla karşılığı (herkese açık RPC; CI'da ve `PRICE_FEED=off`'ta istek yok, yerel değer).
- [x] `report.html` ve `summary.md`'nin okunaklılığı: tablo düzeni, birimler, başlıklar, toplam satırları, süreler.

**Faz sonu özeti.** Cüzdan anahtarları kendi 0600 dosyalarında ve yalnızca kurulum arayüzünden (`make setup-ui`, 127.0.0.1) giriliyor;
hiçbir yanıt sır taşımıyor. Deney raporları cihazın modelini, işlemcisini, RAM'ini, işletim sistemini ve Postgres'in yerini söylüyor,
makinenin adını ve kullanıcıyı söylemiyor (testli); boyutlar okunaklı birimlerle, oyların kapladığı alan ayrı; test ağlarının harcaması
ana ağ kuruyla ve ana ağ gas fiyatıyla tahmin ediliyor.

Sonraki fazlara devredilenler (Faz 12'den kalanlar aynen): turbo-dev'de 1.024 oy ve `--bench` ile `--turbo-dev` (Faz 14'ün ilk PR'ı;
koşuları proje sahibi çalıştırır); gerçek kurulumda işçinin eşzamanlılığı ve Postgres'in ayarı (Faz 14).

## Faz 14 — Gerçek ağ denemeleri (bitti; PR #47–#56)

Kararlar karar kaydında ("Faz 14"). Sepolia ve turbo-dev koşularını proje sahibi çalıştırır. Efor: para harcayan yollar ve ana ağ
kılavuzu `xhigh`, koşular ve raporlar `high`.

- [x] Faz başı denetimleri: Faz 13 birleştirildi (`main` `b4ecda4`); Plonky3-recursion PR #484 hâlâ açık.
- [x] S14.1 (ana Sepolia cüzdanı, her denemeden önce tahmin ve onay), S7.2'nin Sepolia ölçümü (64 oyda iki koşu), PR planı.

**1. PR: turbo-dev'de ücretli yükleme ve `--bench` ile `--turbo-dev`** (bitti; PR #47)

- [x] Yazıcı: `estimate` (tahmini bayt, kredi, devnet SOL), `run --allow-paid --max-winc N` (sınırda çıkış kodu 4), `topup --sol X`
  (yalnızca turbo-dev, devnet doğrulanır, en çok 1 SOL, terminalde onay; `make turbo-dev-topup`).
- [x] `make e2e-turbo-dev VOTERS=N PAID=1 PROFILE=…`: ölçüm, deney raporu, turbo-dev ağ geçidinden bağımsız doğrulama; tahmin onay
  sorusundan önce, sınırda "devam?" sorusu.
- [x] Sahte servislerle testler (`funding.test.mjs`); `make e2e` geçti. Gerçek turbo-dev koşusu proje sahibinin.

**Ara PR: yazıcının iki bağımlılığı** (bitti; PR #48)

- [x] `bs58` 6.0.0 ve `arweave` 3.1.0 (Dependabot #26, #27); issue #2 ve #4 kısa notla kapatıldı.

**2. PR: devtool'da Sepolia profili, `anvil-fork` tahmini ve onay** (bitti; PR #49)

- [x] `make estimate-sepolia`: yazımın kaleme göre gas'ı, SepoliaETH, USD ve ana ağ karşılığı; Sepolia'nın yerel kopyasında, salt okunur.
- [x] `make e2e-sepolia VOTERS=64 NULLIFIERS=batch|slots`: tahmin, cüzdan, "sepolia" sözcüğü; sonuç Sepolia'dan bağımsız doğrulanır.
- [x] Oylama başına harcama sınırı (göç `0010`): sınırda durur; terminalden ya da panelden bir adım daha izin verilir.
- [x] Bütçe denetimleri taban ücret + bahşişle; eski olayları silen düğümde de süren yazım.
- [x] Rapor: SepoliaETH, kaleme göre harcama ve dahil edilme süresi. Yerel zincirde uçtan uca prova.
- Gerçek Sepolia koşuları proje sahibinindir (önce cüzdan `make setup-ui`, sonra `make deploy-contracts ARGS="--network sepolia"`).

**3. PR: gerçek ağ koşularının raporları ve S7.2** (bitti; PR #54)

- [x] Sözleşmeler Sepolia'da; 64 seçmenle iki koşu (`batch`, `slots`; öğeler turbo-dev'de): 11/11 denetim, bağımsız doğrulayıcı VALID.
- [x] S7.2: `batch` kalır (listenin gas'ı 476.758'e karşı 7.414.029); mimari değişmez.
- [x] Harcama raporda: 0,0000172 ve 0,00000384 SepoliaETH, 0 Turbo kredisi. 256 ve 1.024 seçmen için `anvil-fork` tahmini (2. PR).
- [x] 4. PR'ın değerleri gerçek ağ koşularında da geçerli.

**4. PR: işçinin eşzamanlılığı ve Postgres'in ayarı** (bitti; PR #50. 3. PR'dan önce yapıldı)

- [x] İşçinin süresi altı adıma bölündü (`job_phase_seconds`); devtool'un karar saati istek gönderilirken başlar; `--voting-only`.
- [x] `VERIFIER_CONCURRENCY` 4 → 8: 4, 8, 16, 32 ölçüldü (256 seçmen), 4, 8, 16 iki profilde 1.024 seçmenle.
- [x] Postgres: `max_connections=150`; üç bellek/WAL ayarı fark yaratmadı; dayanıklılık ayarları testle açık tutulur.
- [x] Gerçek kurulum için öneri ([`METRICS.md`](docs/METRICS.md), "Faz 14 ölçümleri").
- Gerçek ağ koşularıyla 3. PR'da karşılaştırıldı; değişmedi.

**Ara PR: kurulum sayfası daha anlaşılır** (bitti; PR #51)

- [x] Yapıştırılanı tanıma (kurtarma kelimeleri, adres, eksik anahtar), `0x`'siz anahtar, adım adım kılavuz, deneme ağları düğmesi, üç sekme.

**Ara PR: ilk gerçek ağ koşusu yeni şemada takılıyordu** (bitti; PR #52)

- [x] Yazıcının koşudan önceki bakışı tabloları henüz olmayan şemada da çalışır; `scripts/e2e` ondan önce Postgres'i başlatır.

**Ara PR: koşunun soruları fazladan bir tuşla iptal olmaz** (bitti; PR #53)

- [x] Sorudan önce basılan tuşlar atılır, yanlış cevap yeniden sorulur; ikinci bir koşu ilkinin verisini silmeden durur.

**Ara PR: ham ölçüm dosyaları arşivde** (bitti; PR #55)

- [x] `reports/`'taki 216 ham dosya klasör başına bir `raw.tar.gz`'de; açık hâlleri git dışında (`make reports-pack`, `make reports-unpack`).

**5. PR: ana ağ kılavuzu** (bitti; PR #56)

- [x] [`docs/mainnet-runbook.md`](docs/mainnet-runbook.md): bugün çalışan adımlar, iki ispat profili ve iki kural seti için maliyet, durma
  noktaları, hata durumları, bağımsız doğrulama, N_e listesinin kopyaları.
- [x] Ana ağ komutları zincir kimliği 1 olan yerel bir zincirde denendi; gerçek ana ağda hiçbir şey çalıştırılmadı.
- Uçtan uca bir ana ağ seçimi için beş eksik kaldı (yukarıda, "Açık işler").

## Faz 15 — Uçtan uca testler, belgeler, sürüm (bitti; PR #57–#64)

Kararlar karar kaydında ("Faz 15").

- [x] Faz başı denetimleri: Faz 14 birleştirildi (`main` `7ba9e48`); Plonky3-recursion PR #484 hâlâ açık.
- [x] PR planı, ana ağ, arayüzün görünümü ve canlı N_e denetimi soruldu.

**Güvenlik incelemesinin düzeltmeleri** (bitti; PR #57)

- [x] Doğrulayıcılar yalnızca 2⁸ satırlık izlerin ispatını kabul eder: tek bir seçmen artık birleştirmeyi durduramaz.
- [x] Dinleyici başına bağlantı, gövde süresi ve bağlantı ömrü sınırı; aktarıcı ve ağ geçidi adresi gövdeden önce denetler.
- [x] Oylama sunucusu yalnızca açık anahtar dosyasını okur.

**Güvenlik belgesi** (bitti; PR #58)

- [x] İnceleme tamamlandı: doğrulayıcının Ethereum ve son ispat kısımları, Arweave yükleme kuyruğu, taslak uçları, imza paneli.
- [x] [`docs/SECURITY.md`](docs/SECURITY.md): korunan değerler, kimin neyi gördüğü, tehditler ve dayanakları, 30 bilinen sınır, kurulum koşulları.
- [x] Ana ağ kılavuzunun Arweave ücreti ve `docs/METRICS.md`'nin zamanlama ifadeleri düzeltildi.

**ArLocal uyarıları ve Turbo SDK zinciri** (bitti; PR #59)

- [x] ArLocal'ın bağımlılıkları yamalı sürümlere zorlandı: 62 uyarıdan 3'ü kaldı, yüksek ya da kritik olan yok.
- [x] npm kurulum betikleri kökte de adıyla reddedildi: `bigint-buffer`'ın açık içeren C kodu artık npm 11'de de derlenmiyor.
- [x] Turbo SDK zinciri incelendi: yaması olmayan iki uyarı (`bigint-buffer`, `elliptic`) yazıcının kullandığı yolda değil.

**Arweave ana ağı koşusunun kodu** (bitti; PR #60)

- [x] `make e2e-arweave-mainnet`: 64 sahte seçmenli tek BabyBear⁴ seçimi; öğeler Arweave ana ağına, sonuç Sepolia'ya.
- [x] Yüklemeden önce boyut denetimi, gönderimden önce duran bayt sınırı, kredili cüzdanın reddi, yazılı onay.
- Koşunun kendisi yapılmadı (yukarıda, "Açık işler").

**API ve veritabanı belgeleri** (bitti; PR #61)

- [x] **Hata düzeltildi:** panelin rapor sayfası açılmıyordu (404). Panelin yerel sunucusu `/report` yolunu yönetim API'sine iletmiyordu.
- [x] [`docs/api.md`](docs/api.md): genel kurallar, bütün uç noktalar, hata kodları, sınırlar, kim neyi çağırır, portlar.
- [x] [`docs/database.md`](docs/database.md): eksik göçler, tablolar ve 60 baytlık özetler eklendi; iki ER diyagramı.
- [x] `scripts/test/api-docs.test.mjs`: belgeler koddan saparsa ve panelin sayfası karşılıksız bir yol isterse CI kalır.
- Doğrulayıcının e-Devlet anahtarının parmak izini göstermesi (bulgu 8, L14) sonraya bırakıldı.

**Arayüzün görünümü** (bitti; PR #62)

- [x] Beş sayfanın eski ekranları proje sahibine tek tek gösterildi, öneriler ve yeni görünüm onaylandı.
- [x] Seçmen uygulaması, panel, doğrulayıcı, demo ve kurulum sayfası aynı mor renkleri ve işaretleri kullanıyor; koyu tema beşinde de var.
- [x] Panelin geniş tabloları telefonda sayfayı taşırmıyor, kendi kutusunda kayıyor. Akış, metinler ve güvenlik davranışı değişmedi.
- [x] `scripts/test/ui-colors.test.mjs`: renk blokları ayrışırsa, karşıtlık yetmezse ya da stil dosyası bir şey yüklerse CI kalır.
- Doğrulayıcının İngilizce denetim ayrıntıları sonraya bırakıldı.

**Mimari, kılavuz ve README** (bitti; PR #63)

- [x] [`docs/architecture.md`](docs/architecture.md): bileşenler, aktörler, güven sınırları, veriler, aşamalar, yedi akış, iki profil, işler, kod
      haritası; 13 Mermaid diyagramı, hepsi çizilerek denetlendi.
- [x] [`docs/USER_GUIDE.md`](docs/USER_GUIDE.md): seçmen, yönetici, doğrulayan ve kuran kişi için adım adım kullanım.
- [x] [`docs/screens`](docs/screens/README.md): 16 görüntü yeni görünümle yenilendi; anket, panel, doğrulayıcı, demo ve kurulumdan 10 yeni ekran.
- [x] README baştan yazıldı; güvenlik düzeyi ve standart tabloları [`docs/security-levels.md`](docs/security-levels.md)'ye taşındı.
- [x] Bulgu 7 (L20) ve bulgu 9 (L5) bilinen sınır olarak bırakıldı (proje sahibinin kararı).

**CHANGELOG ve sürüm** (bitti; PR #64)

- [x] [`CHANGELOG.md`](CHANGELOG.md): 0.1.0, ön sürüm. Etiket ve GitHub sürümü, birleştirmeden sonra proje sahibinin onayıyla.
- [x] Sürüm numarası bütün Rust ve npm paketlerinde, kilit dosyalarında ve `CITATION.cff`'de aynı.
- [x] Belgelerdeki eskimiş ifadeler düzeltildi; açık işler tek listede (yukarıda).

## Sürümden sonra

**Sahte oylama sayfasında deneme ağları** (bitti; PR #65)

- [x] `make demo`'da kayıtlar istenirse turbo-dev'e ve Sepolia'ya yazılıyor; iki ispat profili de seçilebiliyor. Ana ağ seçilemiyor (Arweave için PR #71 ile değişti).
- [x] Sayfa cüzdanların adresini, bakiyesini ve kalan ücretsiz yüklemeyi gösteriyor; göndermeden önce maliyeti yazıp onay istiyor.
- [x] Ücretsiz yükleme bitince sayfa soruyor; 10 dakika cevap gelmezse oylama duruyor.

**İlk canlı koşulardan sonraki düzeltmeler** (bitti; PR #66)

- [x] İlk Sepolia koşusu (2026-12-24): BabyBear⁸, 44 oy, kayıtlar ArLocal'da; `verifier-cli --recount` `VALID` verdi.
- [x] Canlı koşularda bulunanlar düzeltildi: cevapsız yükleme, yükleme sayacı, imza uyarısı, deneme anahtarının kilidi, aday adları, "Hızlı deneme"
      takvimi, doğrulayıcıda fişin cevabı.
- [x] BabyBear⁴'ün Sepolia koşusu `make demo` ile (2026-12-24): 40 oy, kayıtlar ArLocal'da, 14 son denetimin hepsi geçti; 19 işlem, 0,596 SepoliaETH.
- [ ] turbo-dev'de tamamlanmış bir koşu: proje sahibi yapacak.

**turbo-dev'in cevapsız yüklemeleri** (bitti; PR #67)

- [x] Neden ölçüldü: Turbo sessiz bir aradan sonraki ilk yüklemelere çoğu zaman cevap vermiyor; aynı kimlik yeniden gönderilince makbuz verip saklamayabiliyor.
- [x] Yazıcı aynı içeriği 8 s sonra yeni bir kimlikle gönderiyor ve bir parçayı ancak Turbo gösterince yüklenmiş sayıyor. Ana ağda davranış değişmedi.

**turbo-dev'in kesintisi** (bitti; PR #70)

- [x] turbo-dev'li koşu derlemeden önce yükleme servisini, bayt fiyatını ve geçidi yokluyor; çalışmıyorsa sayfa bunu tek cümleyle yazıyor.
- [x] Fiyat, bakiye ve durum soruları 8 s'de kesilip yeniden soruluyor.

**Arweave ana ağı sahte oylama sayfasında, anket oylama sayfasında** (bitti; PR #71)

- [x] `make demo`'da kayıtlar istenirse Arweave ana ağına kalıcı olarak yazılıyor: yalnızca ücretsiz hakla, sonuç Sepolia'da, ayrı bir onayla.
- [x] Sayfa kalan hakkı ve sığan seçmen sayısını gösteriyor; yer yoksa ya da cüzdanda Turbo kredisi varsa başlatmıyor.
- [x] Anket, sonuç ekranının yanında oylamanın kendi sayfasında da.
- [ ] İlk ana ağ koşusu: proje sahibi yapacak.

**Panelde canlı izleme** (bitti; PR #68)

- [x] Oylamanın sayfası kayıttan ilana kadar her adımın durumunu, ilerlemesini, geçen ve tahmini kalan süresini gösteriyor; altında saatli olay akışı.
- [x] Birleştirici ve Arweave yazıcısı nerede olduklarını not ediyor (`progress` tablosu, göç 0011): yalnızca sabit sözcükler ve toplamlar.
- [x] İmza penceresi, arkasındaki sayfa yenilenince kendiliğinden kapanmıyor (PR #69 ile).

**Seçmen sayfasında adımlar** (bitti; PR #69)

- [x] Oylamanın sayfası kayıttan sonuca kadar beş adımı, saatlerini ve cihazın durumunu gösteriyor; süren işlemin bölümleri saniyeleriyle görünüyor.
- [x] Sayım tıklamadan izleniyor. Sayfanın ne zaman soracağını yalnızca aşama ve takvim belirliyor; oylama sürerken hiçbir şey sorulmuyor.
