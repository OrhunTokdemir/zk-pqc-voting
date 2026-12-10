# Karar kaydı

Her soru cevabı ve önemli teknik seçim buraya yazılır: tarih, soru, seçenekler, karar, gerekçe.
**Tür:** `önceden alınmış` (proje başında kararlaştırıldı, yeniden sorulmaz) · `soru` (kullanıcıya soruldu) ·
`teknik` (ucuz, geri alınabilir; en sade seçenek seçildi) · `varsayılan` (soru cevapsız kaldı, önerilen seçildi).

---

## Önceden alınmış kararlar

| Konu | Karar |
|---|---|
| Lisans | `MIT OR Apache-2.0` |
| Repo | Herkese açık GitHub reposu |
| CI | GitHub'ın standart sunucuları; 1.024 oylu ağır testler proje sahibinin makinesinde |
| Self-hosted runner | Kullanılmaz (açık repoda yabancı PR'lar runner makinesinde kod çalıştırabilir) |
| GitHub sırları | Yok; yalnızca `GITHUB_TOKEN` |
| Ethereum gerçek ağ | Sepolia; kurumun ayrı işlem cüzdanı |
| Arweave gerçek ağ | `turbo-dev`, Solana devnet cüzdanı |
| Kriptografi kütüphaneleri | STARK: Plonky3 (`p3-*` `=0.9.0-rc.2`, recursion rev `3a69ba61f713c8400b14eb3d8f0e52caa13512c7`), hiding FRI zorunlu. İmza: ML-DSA-65 — sunucuda `aws-lc-rs`, tarayıcı/WASM'da `libcrux-ml-dsa` (CI'da çapraz test zorunlu). Argon2id (`argon2`), AES-256-GCM, SHA-2/3, rustls + X25519MLKEM768. **RustCrypto `ml-dsa` kullanılmaz** (bağımsız denetim yok; 2026'da doğrulama hataları, CVE-2026-24850) |
| JWT / Passkey | Kullanılmaz |
| Oy işleme | Önce kaydet, sonra doğrula; sıra numarası var, zaman damgası yok |
| Uygunluk ispatları | Kamuya açılmaz; sunucu ve denetim kurumu doğrular |
| Admin girişi | ML-DSA meydan okuma ve yanıt |
| Sırların girişi | Elle `.env` ya da kurulum arayüzü (`apps/setup-ui`) |
| Admin paneli | Kurum cüzdanlarının bakiyelerini ve açık bilgilerini gösterir |
| Yazarlık | Yapay zekâ araçları hiçbir yerde yazar ya da ortak yazar değildir |
| Docker | Yalnızca PostgreSQL; isteğe bağlı `metrics` profilinde Prometheus ve Grafana. Rust servisleri, `arweave-writer`, web uygulamaları, Anvil ve ArLocal doğrudan makinede çalışır. Gerekçe: ölçümler sanal makine etkisi olmadan alınır, derleme hızlı kalır, cüzdan sırları hiçbir konteynere girmez |

---

## Faz 0 — 2026-12-11

### S0.1 Repo adı — soru
- **Seçenekler:** `zk-pqc-voting` · `pq-sandik` · `starkoy` · `zk-pqc-electronic-voting-system` · başka.
- **Karar:** `zk-pqc-voting`. Crate, npm ve Docker adlarında önek.
- **Gerekçe:** Mevcut `zk-pqc-voting-frontend` deneme reposuyla tutarlı, uluslararası okuyucu için açıklayıcı.
- **Repo açıklaması:** "Blok Zincir Tabanlı Kuantum Sonrası Sıfır Bilgi İspatlı Elektronik Oylama Sistemi —
  araştırma ve bitirme projesi (denetlenmemiş araştırma kodu)".

### S0.1 Push yetkisi — soru
- **Seçenekler:** Claude her seferinde sorarak · repo kullanıcıda, push Claude'da · ikisi de kullanıcıda.
- **Karar:** Repoyu ve push'u Claude yapar, **her seferinde sorarak**. Önce `.gitignore` ve lisanslar
  hazırlanıp commit edildi, sonra ilk yayın yapıldı. Repo ayarlarını (secret scanning, dal koruması vb.)
  proje sahibi yapar.

### Commit politikası — soru
- **Bağlam:** Plan "yerel commit serbest" diyor; proje sahibinin genel kuralı "her commit için izin" diyor.
- **Karar:** Faz dallarında (`faz-N-kisa-ad`) küçük yerel commit'ler serbest. `main`'e merge, push,
  force-push, dal silme, repo/issue/PR/sürüm oluşturma her seferinde sorulur.

### Yerel plan dosyası — soru
- **Karar:** İnşa planı `task.md` yayımlanmaz; `.gitignore`'dadır. İlk commit, yayından önce bu dosya
  çıkarılarak yeniden yazıldı (push edilmemişti). `CLAUDE.md` ona yerel dosya olarak başvurur.

### Yazarlık ve tanıtım — soru
- **Karar:** Tek yazar Doğan Orhun Tokdemir (ORCID 0009-0003-2541-0794); `CITATION.cff` ve `LICENSE-MIT`
  telif satırı gerçek adla. README'de araştırma ve test aşamalarına katkı (Muhammed Emin Özkan, Eray Tuna)
  ve danışman (Dr. Öğr. Üyesi Derya Alsancak Arda) ayrıca belirtilir. Proje "araştırma ve bitirme projesi"
  olarak tanıtılır; kişisel veriler (öğrenci numaraları) hiçbir yere yazılmaz.
- **Telif satırı seçenekleri:** gerçek ad · gerçek ad + GitHub kullanıcı adı · yalnızca kullanıcı adı.
  Gerçek ad seçildi: CITATION ve ORCID ile tutarlı; hesap bağlantısı repo adresinden zaten görünüyor.
- **Başlık:** "Blok Zincir Tabanlı Kuantum Sonrası Sıfır Bilgi İspatlı Elektronik Oylama Sistemi".

### S0.2 Mevcut kod — soru
- **Seçenekler:** dosyaları kopyala + kaynak commit'i kaydet · git subtree ile geçmişi koru · başka commit.
- **Karar:** İlgili fazda kopyala ve uyarla. Kaynaklar (2026-12-11 itibarıyla son commit'ler):

  | Repo | Commit | Kullanıldığı faz |
  |---|---|---|
  | `OrhunTokdemir/plonky3-test-with-wasm` | `90ee868` | 1–2 (hash, Merkle, devreler, birleştirme, WASM), 11 (`verify-election`) |
  | `OrhunTokdemir/eth-data-storage-cost` | `5755c00` | 7 (`SSTORE2Store`, `ProofRegistry`, `proof-store` crate'i) |
  | `OrhunTokdemir/arweave-proof-storage-test` | `7aa3249` | 0 (lisans denetimi mantığı), 8, 13 (`common.mjs`, `batch.mjs`, `envfile.mjs`, `licenses.mjs`) |
  | `OrhunTokdemir/zk-pqc-voting-frontend` | `2ecafe2` | 4, 9 (e-Devlet mock ve ön yüz denemesi) |

### S0.3 Makine — varsayılan (tespit edildi)
- Ubuntu 26.04.1, Intel i7-1165G7 (4 çekirdek / 8 iş parçacığı, AVX2 + AVX-512), 30 GiB RAM, 231 GB boş disk,
  Docker 29.10 + Compose v5.8, Rust 1.100, Node 24.21, Foundry 1.8.6.
- 1.024 seçmenli birleştirme bu makinede koşar. Bellek bütçesi 24 GB kalır: birleştirici iş başında bütçeyi
  `MemAvailable`'a kendisi düşürür; önceki ölçüm aynı makinede ≈19 GB tepe. CI'da (16 GB) `.env.ci` 12 GB kullanır.

### S0.4 Arayüz dili — soru
- **Seçenekler:** yalnızca Türkçe (önerilen) · Türkçe + İngilizce.
- **Karar:** **Türkçe + İngilizce.** Faz 9'dan itibaren bütün web uygulamalarında i18n; kütüphane o fazda,
  lisans izin listesine uygun seçilir.

### S0.5 [ekip] görevleri — soru
- **Karar:** GitHub issue olarak, kişiye atanmadan açılır (admin CLI, anket, Raporlar sayfası). Açmadan önce sorulur.

### Araç kurulumu — soru
- **Karar:** gitleaks 8.30.1, actionlint 1.7.12, zizmor 1.33.1; GitHub sürüm ikilileri, SHA-256 doğrulamalı,
  `~/.local/bin` (sudo yok). Sürümler ve özetler tek yerde: `scripts/tool-versions`; kurulum `make install-tools`.
  CI aynı betik ve sürümleri kullanır.
- **process-compose kullanılmaz:** `make dev` için `trap`'li bash betiği yeterli, ek araç gerektirmiyor.

### Teknik kararlar
- **Ortak yazar ayarı:** Claude Code'un `includeCoAuthoredBy` ayarı v2.0.62'den beri kullanımdan kalkmış
  (belgeden doğrulandı). `.claude/settings.json`'da `attribution: {commit: "", pr: ""}`; eski sürümler için
  `includeCoAuthoredBy: false` da duruyor. Asıl güvence `scripts/git-hooks/commit-msg` kancası.
- **İzin kuralları:** Deny kuralları her zaman allow'dan önce gelir. `Read(./.env.*)` yazılsaydı `.env.example`
  da kilitlenirdi; desenler tek tek yazıldı.
- **Crate adları:** `crates/core` paketi Rust'ın yerleşik `core` crate'iyle çakışırdı. Bütün paketler
  `zk-pqc-voting-<dizin>` adını taşır; dizinler plandaki gibi kalır. İç bağımlılıklar `workspace.dependencies`'te
  kısa takma adlarla (`zkv-core`, `zkv-pq-crypto`, …) tanımlıdır; kodda `zkv_core::…` olarak kullanılır.
  Servislerin ikili adları sade kalır (`voting-server`, `aggregator`, …).
- **`.gitignore` sapması:** Plandaki `out*/` deseni `out/` ve `out-*/` olarak daraltıldı; `out*/`,
  `outputs/` gibi kaynak dizinlerini sessizce yok sayardı. `*keystore*` deseni zorunlu olduğu için kaldı:
  kaynak dosyalara adında "keystore" geçen ad verilmez (ör. `signer.rs`). Desenler
  `scripts/test/gitignore.test.mjs` ile sınanır.
- **Araç sürüm dosyası:** `*.env` sonekli dosyalar hem `.gitignore`'a hem okuma yasağına takıldığı için sürümler
  uzantısız `scripts/tool-versions` dosyasında. Foundry sürümü de burada (`FOUNDRY_VERSION`); ayrı bir
  `.foundry-version` dosyası yok.
- **PostgreSQL:** `postgres:18.7-alpine3.25`, özet (digest) ile sabit. 19.0 henüz ilk sürüm; 18 olgun ve
  yamalı. Parolalar Compose `secrets:` ile dosyadan; başlatma betiği parolaları psql'in `\set … \`cat …\``
  özelliğiyle okur (komut satırına girmez).
- **ArLocal:** npm `arlocal` paketi, `services/arweave-writer`'ın geliştirme bağımlılığı olarak sabit sürüm.
  Paket 2024'ten beri güncellenmiyor; bağımlılık zincirinde GPL paket varsa izin verilen tek yer orası.
- **`keys-dev`:** ML-DSA seed'leri ve OHTTP anahtarı 32 bayt rastgele değer (ML-DSA ξ ve X25519/X-Wing
  seed'i 32 bayt). Admin açık anahtarının (`admin-mldsa.pub`) türetimi ML-DSA kütüphanesi geldiğinde, Faz 1'de.
- **Betik dili:** Depo betikleri Node (`.mjs`, `node:test`); kabuk betikleri yalnızca süreç yönetimi ve git
  kancaları için. Ek test çerçevesi yok.
