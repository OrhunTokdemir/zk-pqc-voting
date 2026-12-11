# İlerleme

Kararlar: [`docs/decisions.md`](docs/decisions.md). **[ekip]** etiketli görevler ekip arkadaşlarına
verilebilecek, kolay ayrılan işlerdir.

## Kilometre taşları

| Taş | İçerik | Fazlar | Durum |
|---|---|---|---|
| M1 | Yerel uçtan uca: CLI ile tam oylama, Anvil + ArLocal, doğrulama | 0–8 | sürüyor |
| M2 | Arayüzler: seçmen, admin, doğrulama, sonuç, kurulum | 9–11, 13 | — |
| M3 | Gerçek ağ ölçümleri: Sepolia + turbo-dev, 64/256/1.024 oy | 12, 14 | — |
| M4 | Teslim: belgeler, raporlar, CI, sürüm | 15 | — |
| M5 | Ana ağ denemesi (yalnızca proje sahibi çalıştırır) | runbook | — |

## Fazlar

| Faz | Konu | Durum |
|---|---|---|
| 0 | Sorular, repo iskeleti, güvenlik | bitti (PR #1) |
| 1 | Ortak çekirdek (core, pq-crypto, api, ayar yükleyici) | inceleme (`faz-1-cekirdek`) |
| 2 | Devreler (izin ispatı, oy ispatı, birleştirme, WASM) | — |
| 3 | Veritabanı ve iş kuyruğu | — |
| 4 | e-Devlet mock | — |
| 5 | Oylama sunucusu ve doğrulama işçisi | — |
| 6 | Aktarıcı (OHTTP) | — |
| 7 | Zincir: sözleşmeler ve yazıcı | — |
| 8 | Arweave yazıcı + devtool | — |
| 9 | Seçmen uygulaması | — |
| 10 | Admin API ve paneli | — |
| 11 | Doğrulayıcı (web + CLI) ve anket | — |
| 12 | Metrikler ve raporlama | — |
| 13 | Kurulum arayüzü | — |
| 14 | Gerçek ağ denemeleri | — |
| 15 | Uçtan uca testler, belgeler, sürüm | — |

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

## Faz 1 — Ortak çekirdek (dal `faz-1-cekirdek`, sürüyor)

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
