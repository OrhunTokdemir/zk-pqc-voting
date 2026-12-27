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
- **Karar:** gitleaks 8.30.1, actionlint 1.7.12, zizmor 1.33.1 (sonradan cargo-deny 0.22.3 de eklendi, aşağıda);
  GitHub sürüm ikilileri, SHA-256 doğrulamalı,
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
  `zk-pqc-voting-<dizin>` adını taşır; dizinler plandaki gibi kalır. İç bağımlılıklar `workspace.dependencies`'e
  kısa takma adlarla (`zkv-core = { package = "zk-pqc-voting-core", path = "crates/core" }`) **ilk
  kullanıldıkları fazda** eklenir; Cargo 1.100 kullanılmayan girdiler için uyarı verdiğinden iskelette boş.
  Kodda `zkv_core::…` olarak kullanılır. Servislerin ikili adları sade kalır (`voting-server`, `aggregator`, …).
- **`.gitignore` sapması:** Plandaki `out*/` deseni `out/` ve `out-*/` olarak daraltıldı; `out*/`,
  `outputs/` gibi kaynak dizinlerini sessizce yok sayardı. `*keystore*` deseni zorunlu olduğu için kaldı:
  kaynak dosyalara adında "keystore" geçen ad verilmez (ör. `signer.rs`). Desenler
  `scripts/test/gitignore.test.mjs` ile sınanır.
- **Araç sürüm dosyası:** `*.env` sonekli dosyalar hem `.gitignore`'a hem okuma yasağına takıldığı için sürümler
  uzantısız `scripts/tool-versions` dosyasında. Foundry sürümü de burada (`FOUNDRY_VERSION`); ayrı bir
  `.foundry-version` dosyası yok.
- **PostgreSQL:** `postgres:18.7-alpine3.25`, özet (digest) ile sabit. 19.0 henüz ilk sürüm; 18 olgun ve
  yamalı. Parolalar Compose `secrets:` ile dosyadan; başlatma betiği parolaları psql'in `\set … \`cat …\``
  özelliğiyle okur (komut satırına girmez), oturumda `log_statement` kapalıdır. Compose, sır dosyalarını
  sahibi ve 600 izniyle bağladığı için `postgres` kullanıcısı onları okuyamaz: root olarak çalışan küçük bir
  giriş betiği (`deploy/postgres/entrypoint.sh`) yalnızca ilk başlatmada iki rol parolasını tmpfs'e
  `postgres`'e ait 400 izinle kopyalar; başlatma betiği kullandıktan sonra siler. Süper kullanıcı parolasını
  imajın kendi giriş betiği root iken okur. Port yalnızca `127.0.0.1`; hacim `zk-pqc-voting-pgdata`.
  `voting` ve `edevlet` rolleri birbirinin veritabanına bağlanamaz (`REVOKE ALL … FROM PUBLIC`).
- **ArLocal — soru:** `arlocal@1.1.66` bir git bağımlılığı (`avsc`, Irys çatalı) içeriyor; npm 12 git
  bağımlılıklarını varsayılan olarak reddediyor (`allow-git=none`).
  - **Seçenekler:** yalıtılmış npm klasörü (önerilen) · arweave-writer workspace'inde `allow-git` · Docker.
  - **Karar:** **Yalıtılmış klasör `tools/arlocal/`**, npm workspace'inin dışında, kendi kilit dosyasıyla.
    `--allow-git=all` yalnızca burada: `npm --prefix tools/arlocal ci --allow-git=all`; git bağımlılığı kilit
    dosyasında commit ile sabit. Kurulum betiklerinden yalnızca `sqlite3@5.1.7` onaylı (`allowScripts`),
    diğerleri açıkça reddedildi. ArLocal `data/arlocal/` içinden çalıştırılır (çalışma dizinine `logs` yazar;
    veritabanı `data/arlocal/db`, durunca silinir). ArLocal'ın bağlanma adresi seçeneği yok ve bütün
    arayüzleri dinliyor; `tools/arlocal/bind-localhost.cjs` (`node --require`) adres verilmeyen `listen()`
    çağrılarını `127.0.0.1`'e bağlar. CI duman testi de bunu denetler.
- **ArLocal lisansları — soru:** ArLocal'ın 555 paketlik zinciri izin listesi dışında lisanslar içerebilir.
  - **Karar:** **Dağıtılmayan araç kuralı.** `tools/arlocal` yalnızca yerel ve CI'da test aracı; hiçbir
    çıktıya, imaja ya da pakete girmez. `scripts/licenses.mjs` onu yalnızca envanter olarak raporlar, ana
    workspace'i ise izin listesine göre denetler.
- **BlueOak-1.0.0 — soru:** ESLint zinciri (ör. `minimatch` ailesi) BlueOak-1.0.0 lisanslı paketler getiriyor.
  - **Karar:** **İzin listesine eklendi.** OSI onaylı, MIT'ye benzer izin veren bir lisans. Hem
    `scripts/licenses.mjs` hem `deny.toml` listesinde.
- **`keys-dev`:** ML-DSA seed'leri ve OHTTP anahtarı 32 bayt rastgele değer (ML-DSA ξ ve X25519/X-Wing
  seed'i 32 bayt). Admin açık anahtarının (`admin-mldsa.pub`) türetimi ML-DSA kütüphanesi geldiğinde, Faz 1'de.
- **Betik dili:** Depo betikleri Node (`.mjs`, `node:test`); kabuk betikleri yalnızca süreç yönetimi ve git
  kancaları için. Ek test çerçevesi yok.
- **Geliştirme admin seed'i:** `.env.example`'a `DEV_ADMIN_MLDSA_SEED_FILE` (`[SIR]`, yalnızca geliştirme)
  eklendi: devtool ve testler admin adına imzalayabilsin diye `make keys-dev` üretir. Gerçek admin anahtarı
  admin'in bilgisayarında, parolayla şifreli kalır.
- **Geliştirici araçlarının çıktısı İngilizce:** `doctor`, `keys-dev`, `check-workflows`, `scripts/dev`
  çıktıları ve hata iletileri İngilizce (kod dili); yalnızca `doctor`'ın AYARLI/BOŞ durum sözcükleri plandaki
  gibi Türkçe. Arayüz metinleri (Faz 9+) Türkçe + İngilizce.
- **Kabuğa ayar aktarımı:** `scripts/dev` ayarları `scripts/config-shell.mjs` ile alır: yalnızca izin
  listesindeki açık anahtarlar (portlar, profiller, veritabanı adları, sır dosyalarının mutlak **yolları**),
  her değer sıkı bir desene göre doğrulanır ve tek tırnakla kaçışlanır. `.env` hiçbir zaman `source` edilmez.
- **`make dev`:** Anvil `--hardfork prague --enable-tx-gas-limit` (EIP-7825 işlem başı gas sınırı,
  `eth-data-storage-cost` ile aynı; Faz 7'de `--hardfork osaka --gas-limit 60000000` oldu), yalnızca
  `127.0.0.1`. Anvil ve ArLocal `setsid` ile kendi süreç
  gruplarında; Ctrl+C ya da biri beklenmedik biterse hepsi kapatılır, Postgres konteyneri durdurulur (hacim
  kalır). Günlükler `data/dev/*.log`.
- **cargo-deny:** 0.22.3, diğer araçlar gibi `scripts/install-tools` ile SHA-256 doğrulamalı kurulur; CI'da
  `cargo-deny-action` yerine aynı betik kullanılır (bir eylem ve bir Docker imajı daha az). `deny.toml`:
  lisans izin listesi, RustSec tavsiyeleri hata, `wildcards = deny`, yalnızca crates.io (git kaynakları Faz
  2'de Plonky3-recursion için rev ile eklenir) ve RustCrypto `ml-dsa` crate'i yasaklı (`bans.deny`).
- **CI:** `ci.yml` (Rust: fmt, clippy `-D warnings`, test, wasm32; cargo-deny; Node: eslint, testler, lisans;
  ArLocal kurulum + duman testi) ve `guard.yml` (iş akışı kuralları, actionlint, zizmor `--offline`, bütün
  geçmişte gitleaks). Kullanılan eylemler: `actions/checkout@v7.0.1`, `actions/setup-node@v7.2.0`,
  `Swatinem/rust-cache@v2.9.3`, hepsi commit SHA'sıyla. Dependabot haftalık, yeni sürümler için 7 gün
  bekleme (`cooldown`), hiçbir PR kendiliğinden birleşmez.
- **ESLint:** yalnızca repo betikleri (`scripts/`, kök yapılandırmalar); web uygulamaları kendi
  yapılandırmalarını kendi fazlarında ekler.

---

## Faz 1 — 2026-12-11

### Kriptografik parametre incelemesi — soru (karar kullanıcıda)
Kural: hiçbir parametre doğrulanmadan değişmez; bulgular buraya ve kullanıcıya rapor edilir.
- **Güvenlik hedefi (NIST kategorileri):** ana hedef her bileşen ≥ 128 bit klasik (kat. 1+); isteğe bağlı
  yüksek profil: ispat sağlamlık terimleri > 100 bit kuantum (sezgisel; ~200 bit klasik).
- **Hash çakışması:** 8 BabyBear elemanı ≈ 247,3 bit özet → çakışma **~123,6 bit** (doğum günü / NIST görüşü;
  256 bit hash çakışması = kat. 2). Nominal 128'in ~4 bit altında. BHT ~82,4 bit yalnızca kuramsal alt sınır
  (~2^82 kuantum erişimli bellek ister), hesaba katılmaz. Ön görüntü ~247 bit klasik / ~124 Grover.
- **İspat güvenliği Plonky3 hesaplayıcısıyla** (`p3-security` `=0.9.0-rc.2`; `crates/circuits/src/security.rs`,
  test olarak; tablo: `cargo run -p zk-pqc-voting-circuits --example security_table`). AIR biçimi kaynak
  `VoterAir` (derinlik 10) üzerinde `StarkSecurityParams::from_air` ile alındı.

| Profil | Oy ispatı | Tahmini (conjectured) | Bağlayan terim | Kanıtlanabilir (proven) | Kuantum (sezgisel) |
|---|---|---|---|---|---|
| mevcut | BabyBear⁴, blowup 8, 38 sorgu, 16 bit grinding | **101,5** | batch-combination | 72,9 | 50,7 |
| standart-128 | BabyBear⁵, aynı FRI | 128,4 | ldt-query-phase | 72,9 | 64,2 |
| yüksek | BabyBear⁸, 62 sorgu | 200,4 | ldt-query-phase | 108,8 | 100,2 |

  Hepsinde genel düzey hash terimiyle ~123,6'da sınırlanır. Kaynaktaki "~130 bit" yalnızca eski (legacy)
  sorgu terimidir; bütün terimlerle mevcut profil 101,5 bittir (4. derece uzantıda batch, DEEP ve katlama
  terimleri 128'in altında; sorgu artırmak yetmez). Birleştirme ispatı (BabyBear⁴, 40 sorgu, arity 2):
  sorgu terimi 134,0 tahmini; bütün terimler için batch-stark tablo biçimleri gerekir (Faz 2, `from_air` ile).
- **Uzantı desteği:** `p3-baby-bear 0.9.0-rc.2`'de 4., 5. ve 8. derece var → BabyBear'da kalınır; KoalaBear
  yalnızca yedek (geçiş Poseidon2'yi ve bütün özetleri değiştirir). Recursion desteği B6'da ölçüldü (aşağıda).
- **Varsayılan profil:** karar aşağıda ("Varsayılan profil — soru"); B6 sonuçları aşağıda.

### B6 ölçümleri — bulgu (karar kullanıcıda)
Rapor: `reports/2026-12-11-stark-profilleri.md` (ham veri `run.json`, kaynak `90ee868`'e karşı yamalar).
i7-1165G7, AVX-512 (`target-cpu=native`); WASM tek iş parçacığı, Node, derinlik 10.

| Profil | Oy ispatı native | WASM (simd128 kapalı, ısınmış) | Boyut | 8 oyun birleştirilmesi |
|---|---|---|---|---|
| mevcut | 40,6 ms | 435 ms | 118,6 KiB | 10,9 s, 2,25 GiB |
| standart-128 | 46,5 ms | 397 ms | 127,8 KiB | yok |
| yüksek | 51,5 ms | 540 ms | 231,9 KiB | yok |

- **Birleştirme yalnızca 4. derecede çalışıyor.** `Plonky3-recursion@3a69ba6` (upstream'in son commit'i)
  FRI doğrulama devresini 2., 4. ve 5. derece için sunuyor. 5. derece yalnızca hiding olmayan KoalaBear
  beşinci derece için var. Hiding FRI devresi yalnızca 4. derecede (ve Goldilocks 2. derecede) var. Oy
  ispatları hiding olduğundan BabyBear⁵ ve ⁸ oy ispatları birleştirilemiyor. BabyBear⁵ uyarlama
  denemesi Merkle boyut denetiminde durdu; upstream'de sınanmamış bir yol olduğu için sürdürülmedi.
- **Oy ispatında maliyet küçük:** standart-128 için %12–15 süre ve %8 boyut; yüksek için 2 kat boyut.
  WASM doğrusal bellek tepesi en çok 13,1 MiB (4 GiB sınırının %0,3'ü).
- **Önceki 106–150 s ölçümü genel x86-64 derlemesine ait:** 8 oy uçtan uca genel derlemede 103,5 s, AVX2'de
  19,1 s, AVX-512'de 13,5 s; tepe bellek her derlemede 2,24 GiB. Birleştirme sunucusu kendi işlemcisi
  için derlenmeli (dağıtım fazında karar; repoya `target-cpu` yazılmaz kararı geçerli).
- **WASM ispatçı simd128'siz derlenir** (ucuz karar, geri alınabilir): ölçümde simd128 ispatı ~1,9 kat
  yavaşlatıyor (814 ms ve 435 ms). Kaynak repo simd128'i açıyordu. Tarayıcılarda web fazında yeniden ölçülür.
- **Ölçüm düzeneği** (proje sahibi): `reports/2026-12-11-stark-profilleri/tools/` altında **yalnızca ölçüm
  amacıyla** saklanır; ürün kodu ve workspace üyesi değildir. Özel `getrandom` arka ucu (`custom`) yalnızca
  bu düzenekte bulunur, ürün kodunda yoktur (ürün WASM'ı `wasm_js` kullanır).

### Varsayılan profil — soru (2026-12-11)
- **Seçenekler:** (1) BabyBear⁵ denemesi, yedek mevcut; (2) mevcut kalsın (101,5 bit bilinen sınır);
  (3) izin ispatı standart-128, oy ispatı mevcut.
- **Karar: (1).** Hedef **standart-128** (BabyBear⁵, 128,4 bit tahmini). Faz 2'de BabyBear⁵ hiding oy
  ispatlarının birleştirilmesi için **2 günlük zaman kutulu deneme**: yalnızca kütüphane bileşenleri
  (`FriRecursionBackendD5`, recursion'ın salted/random-codeword MMCS'leri); yeni kısıt yazmak gerekirse
  durulur; olumsuz testler zorunlu (bozuk ispat, yanlış açık girdi, tekrar N_e). Tutmazsa **mevcut**
  (BabyBear⁴) kalır, 101,5 bit README'de ve raporlarda bilinen sınır olarak yazılır. Sonuç bu kayda eklenir.
- **Gerekçe:** oy ispatında maliyet küçük (%12–15 süre, %8 boyut); engel yalnızca birleştirme ve birleşik
  ispat tasarımın merkezinde (Ethereum, Arweave). Plonky3-recursion `3a69ba6` sabit kalır.

### Kesinleşen kararlar — soru
- K, C_e, N_e, Merkle düğümleri 8 elemanlık özet. Girdi düzeni: `[0..8]` birincil, `[8..15]` oylama_id /
  oy / 0, `[15]` etiket (KAYIT=1, UYGUNLUK=2, TAAHHÜT=3, İPTAL=4, FİŞ=5). N_e s'den türetilir, K'den değil.
- **oylama_id:** doğrudan 7 rastgele BabyBear elemanı (~217 bit); kanonik 28 B (7 × u32 LE, < p), metinde
  56 hex. Gizli değildir; gereken özellik farklılıktır. Tasarımdaki "32 bayt" bu kararla değişti.
- **s:** 32 bayt tohum → RFC 9380 hash_to_field (`expand_message_xof`, SHAKE256, DST
  `ZK-PQC-VOTING-V1-SECRET`, L = 20 bayt/eleman, OS2IP mod p). RFC 9380 K.6 vektörleri ve Python ile
  bağımsız hesap testte.
- **Merkle düğümünde etiket yok:** sabit derinlik ve yaprağın devre içinde etiketli hash olarak türetilmesi
  nedeniyle iç düğüm yaprak gibi sunulamaz.
- **Birleştirme ispatı hiding değildir:** yalnızca açık (N_e, oy) oy ispatlarını toplar; izin ispatları girmez.
- **ML-DSA rolleri:** imza yalnızca `aws-lc-rs`; WASM/libcrux yalnızca doğrular (wasm32 ağacında aws-lc yok).
  libcrux imzası yalnızca testte (ret örneklemesinde taze rastgelelikle yeniden deneme; rnd = 0 yalnızca
  ACVP/Wycheproof testinde). Alan ayrımı `u8 uzunluk ‖ "zk-pqc-voting/v1/<amaç>" ‖ mesaj`, bağlam boş.
  **Faz 10 çatışması:** task.md 3.6 admin imzasını tarayıcıda ister; bu kuralla çelişir → karar aşağıda
  ("Kapanış soruları": admin CLI imzalar).
- **Kararlılık:** yalnızca stable Rust; Plonky3 `=0.9.0-rc.2`, `libcrux-ml-dsa 0.0.13` sabit, yükseltme
  yalnızca proje sahibinin onayıyla. Repodaki `.cargo/config.toml`'a `target-cpu` yazılmaz.
- **Tarayıcıda ispat:** tek iş parçacıklı WASM, Web Worker'da; rayon/SharedArrayBuffer/COOP-COEP yok;
  `+simd128` değerlendirilir; masaüstü tarayıcı hedeflenir, telefon yok (Faz 15 bilinen sınırlar).
- **Faz 2 kabulüne ek:** `security.rs` `StarkSecurityParams::from_air` kullanır, sabit AIR sayıları kalkar.
- **SHAKE256:** `sha3 0.12` SHAKE'i `shake 0.1.0` crate'ine taşıdı → `shake 0.1.0` (soru).
- **Push (yalnızca bu oturum):** önemli olmayan faz dalı push'ları sorulmadan yapılabilir; main'e merge,
  PR ve diğer önemli işlemler sorulur.

### Kapanış soruları — soru (2026-12-11)
Faz 2'nin "önce sor" soruları (S2.1–S2.4) ve Faz 10 imza çatışması Faz 1 kapanışında soruldu; hepsinde
önerilen seçenek seçildi.
- **S2.1 Fiş imzası** (evet · hayır) → **evet**: sunucu fişi ML-DSA ile imzalar; fiş itiraz kanıtıdır.
  Bildirgede `keys.server` zorunlu ve öteki anahtarlardan ayrı; API yanıtında fiş her zaman imzalı.
- **S2.2 Oy değiştirme** (ilk geçerli oy · son geçerli oy) → **ilk geçerli oy**: Bölüm 3.5'teki sıralı karar
  kuralı aynen kalır; devre ve birleştirici değişmez.
- **S2.3 Boş oy** (evet · hayır) → **evet**: bildirgedeki `blank_vote` alanı oylama başına seçilir (sihirbazda
  varsayılan açık, Faz 10); açıksa `Vote(aday sayısı)` boş oydur.
- **S2.4 Derinlik üst sınırı** (10 · 12 · 16) → **10** (1.024 seçmen): oy ispatı derinlikten neredeyse
  bağımsız, asıl sınır birleştirme (1.024 oy ≈ 19 GB, 25–30 dk AVX2, kaynağın ölçümü). Bildirge en çok 10
  kabul eder (`MAX_ELECTION_DEPTH`); ağaç türü 16'ya kadar yalnızca deney için.
- **Faz 10 admin imzası** (admin CLI · tarayıcıda libcrux · yerel imza yardımcısı) → **admin CLI**: imza
  yerel CLI'da `aws-lc-rs` ile; şifreli anahtar dosyası tarayıcıya girmez. CLI imzalanacak içeriği API'den
  alır, gösterir, imzalar ve gönderir; giriş için tek kullanımlık panel bağlantısı verir. Panel durumu
  gösterir, sunucu doğrular. task.md'deki "imzalar tarayıcıda" maddesi bu kararla değişir. Gerekçe: WASM
  tarafı yalnızca doğrular kuralı (libcrux 0.1 altı ön sürüm) korunur.

### Teknik kararlar
- `postcard 1.2.0`; kanonik çözme = çöz + yeniden kodla + bayt eşitliği, artık bayt yok. Özet ağda 32 B,
  JSON'da hex; anahtar, imza, ispat base64.
- Bildirge: zamanlar Unix saniyesi (UTC); yaş kayıt kesim tarihinde değerlendirilir; il kodları 1–81;
  sözleşmeler ada göre sıralı liste (adlar Faz 7'de); Ethereum adresi EIP-55 denetimli (Keccak, `sha3`);
  Solana adresi base58 (`bs58 0.5.1`, MIT/Apache-2.0); `blank_vote` (S2.3) ve zorunlu `keys.server` (S2.1).
- İmzalı protokol iletileri (`core::statement`): kayıt onayı, uygunluk kökü, izin, oylama kökü, fiş, sonuç.
- `crates/config`: `envfile.mjs` kurallarının Rust eşi; ortak fikstür `scripts/test/fixtures/envfile/cases.json`.
- gitleaks: `Cargo.lock`'taki açık crate adı `libcrux-sha3` tam değer olarak izin listesinde.

## Faz 2 — 2026-12-11

### BabyBear⁵ birleştirme denemesi — sonuç (2026-12-12)
"Varsayılan profil" kararının (1) zaman kutulu denemesi. Yalnızca kütüphane bileşenleri kullanıldı:
`FriRecursionBackend::new_d5`, `Poseidon2Config::BABY_BEAR_D1_W16`, recursion'ın hiding MMCS hedefleri
(`RecValHidingMmcs`, `HidingFriProofTargets`); yazılan kod yalnızca yapılandırma yapıştırıcısı ve upstream'deki
`LiftPermToQuintic`'in ikiterimli eşi. Test: `crates/circuits/tests/bb5_trial.rs` (`make test-heavy`).
- **Tanık düzeyinde çalışıyor:** dürüst BabyBear⁵ hiding oy ispatı devre içi doğrulayıcıyı sağlıyor; yanlış
  açık girdi (FRI sorgu yolları geri kurulamıyor) ve başka seçmenin ispatı reddediliyor. B6'daki
  `InvalidDimension` hatası bu kurulumda çıkmadı.
- **Dış ispat kurulamıyor, iki kütüphane sınırı:** (a) hiding yolda bir özel girdi hiçbir ALU işlemine
  girmiyor; batch ispatçı bunu reddediyor (`UnclaimedPrivateInput`). (b) Hiding olmayan BabyBear⁵ ispatında
  bile 5. derece için denetlenmiş Statement tablosu kurulmuyor; durum geçişli birleştirme bu tabloya dayanıyor.
  İkisini aşmak kütüphaneyi değiştirmeyi ya da devreye yeni işlem eklemeyi gerektiriyor → kararın durma koşulu.
  Olumsuz testlerden "tekrar N_e" dış ispat olmadan sınanamadı.
- **Sonuç: mevcut profil (BabyBear⁴) kalır.** Oy ve izin ispatının tahmini sağlamlığı **101,5 bit** (bağlayan
  terim batch-combination) bilinen sınır olarak README'ye ve rapora yazıldı. Bir kanarya testi iki sınırı
  doğruluyor: Plonky3-recursion yükseltilince (proje sahibinin onayıyla) test kırılırsa standart-128 yeniden
  denenir.

### Birleştirme ispatının güvenliği — bulgu (2026-12-12, karar kullanıcıda)
Plonky3 `0.9.0-rc.2`'de batch-stark (çok tablolu ispat) için hesaplayıcı yok. `security::batch_estimate`
aynı terimleri tablolar üzerinde birleşim sınırıyla (union bound) topluyor:
- AIR bileşimi bütün tabloların kısıtlarıyla hesaplanıyor.
- DEEP-ALI'de her tablonun hatası toplanıyor.
- Toplu açılış ve düşük derece testi en uzun tablonun alanı ve bütün açılışlarla
  (`p3_batch_stark::num_batched_openings`) hesaplanıyor.
- LogUp terimi `N·(W+2)/|EF|` ile hesaplanıyor.

Tablo biçimleri doğrulayıcının sabitlediği AIR'lerden okunuyor (`aggregate::table_shapes`). Bu biçimler
gerçek grup ve birleştirme ispatlarının açılışlarıyla birebir uyuşuyor (`aggregation_security` örneği).
Tek tablolu toplu hesap da oy ispatının tek tablo hesabını birebir veriyor (test).

| İspat (ağaç derinliği 10) | Tahmini | Bağlayan terim | Kanıtlanabilir | Kuantum (sezgisel) |
|---|---|---|---|---|
| Oy ispatı (karşılaştırma) | 101,5 | batch-combination | 72,9 | 50,7 |
| Grup, 2 oy | 94,2 | batch-combination | 75,0 | 47,1 |
| Grup, 32 oy | **90,2** | batch-combination | 74,0 | 45,1 |
| Birleştirme (iki 32'lik grup) | 93,2 | batch-combination | 74,8 | 46,6 |

- **Birleştirme zincirinin en zayıf halkası 32'lik grup ispatı.** Tahmini modelde oy ispatından ~11 bit
  (~2.500 kat) düşük. Kanıtlanabilir modelde fark yok (~73–75). Grubu yarıya indirmek yalnızca ~1 bit
  kazandırıyor. Sahtecilik yalnızca toplayıcının (sunucu) işine yarar: dışarıdan grup ispatı gönderilemez.
- **Parametre kaldıracı yok.** Sabitlenmiş recursion, özyinelemeli doğrulamada bağlayan terimin
  grinding'ini (`batch_proof_of_work_bits`, `UnsupportedBatchPow`) ve lookup/OOD grinding'ini reddediyor.
  Daha yüksek uzantı derecesi Faz 2 denemesinde kurulamadı.
- **Etki doğrulama yoluna bağlı (kullanıcı, 2026-12-12).** Tasarımda birleşik ispat Ethereum'a kalıcı veri
  olarak yazılıyor. Oy ispatları ise uçtan uca doğrulama için Arweave'e tek tek yazılıyor (Faz 8: `Kind`
  "oy ispatı", `Proof-Id` = `N_e`; ayrıca bütün (`N_e`, oy) listesi). Bu yüzden ayrı bir önlem gerekmiyor.
  - **Hafif yol:** yalnızca birleşik ispatı doğrulamak; sınır **90,2 bit**.
  - **Tam yeniden sayım:** Arweave'deki her oy ispatını doğrulamak, `N_e` tekliğini ve sayımı kendisi
    hesaplamak, birleşik ifadeyle karşılaştırmak. Birleştirme ispatına güvenmez; sınır oy ispatının
    **101,5 biti**.
  - **Ne zaman (kullanıcı, 2026-12-12: plandaki 1.024 oyluk deneme adımında):** tam yeniden sayım
    `verifier-cli`'a Faz 12'deki `make bench-heavy` (1.024 oy) adımında eklenir ve orada ölçülür
    (süre, indirme boyutu). Faz 11'de `verifier-cli`'ın ağdan okuması oy ispatlarını da Arweave'den
    okuyabilecek biçimde kurulur. Faz 14'teki 1.024 oylu Sepolia + turbo-dev senaryosunda da çalıştırılır.
- Recursion güncellenince (kanarya testi) yeniden değerlendirilir.
- Ölçülmeyen: 1. düzeyden yukarıdaki birleştirme devreleri (birleştirme ispatlarını doğrulayanlar).

### Teknik kararlar
- **Satır programı:** her satır bir Poseidon2 permütasyonu (Plonky3 `Poseidon2Air`, BabyBear genişlik 16);
  satır seçimi tek-sıcak kaydırma yazmacı, gizli s sabit sütun, Merkle seçici derece 3. İz yüksekliği 256
  (kaynakla aynı; hiding PCS için `2·(sorgu + 4·2) ≤ iz`). Oy devresi derinlik 10'da kaynağın `VoterAir`'i
  ile aynı biçimde (genişlik 327, 380 kısıt); izin devresi derinlik 16'da 334 / 409.
- **Açık değer sırası:** izin `[kök 8, oylama_id 7, C_e 8]`; oy `[kök 8, oylama_id 7, N_e 8, oy 1]`.
  Seçenek sayısı (2–256; boş oy dahil) AIR parametresidir: `Π_{c<seçenek}(oy − c) = 0`, açık değer olduğu
  için derece 1. Doğrulayıcı ayrıca `oy < seçenek` denetler (alan indirgemesine karşı).
- **Rastgelelik:** hiding tuzları `rand 0.10` `StdRng` (ChaCha12), tohum `getrandom` (WASM'da `wasm_js`);
  iz, FRI ve rastgele kod sözcükleri ayrı tohumlar. Doğrulayıcı yapılandırması sabit tohumlu (hiç çekilmez).
- **Birleştirme durumu:** `[anahtar 2, oylama kökü 8, oylama_id 7, sayım (seçenek), fiş birikimi 8]`, açık
  ifade `[başlangıç, son, adet]`; `COUNT_BITS = 11`. Sayım, Lagrange göstergeleriyle
  (`1[v=c] = w_c·Π_{j≠c}(v−j)`); fiş yaprağı `core`'daki düzen (`N_e ‖ oy ‖ 0⁵ ‖ FİŞ`). Grup en çok 32 oy.
- **Ağır testler** (`#[ignore]`): birleştirme ve deneme testleri `make test-heavy` ile release derlemede;
  CI'da ayrı `e2e.yml` işinde. `[profile.dev.package."*"] opt-level = 3` (bağımlılıklar debug'da da hızlı).
- **Kaynaktaki `registry.rs`** taşınmadı: kayıt ve imzalı kökler `core::statement`'ta.
- **WASM API:** `crates/wasm` iki ispatı üretir ve doğrular; ispattan önce imzalı kökü (e-Devlet ya da admin
  ML-DSA anahtarıyla) WASM içinde doğrular, imza geçersizse ispat üretmez. Tek iş parçacığı, `simd128` yok
  (tarayıcı uyumu); ML-DSA yalnızca doğrulama (libcrux). Web Worker iletisi `{id, op, args}` →
  `{id, ok, result | error}`; işleyici (`js/handler.mjs`) hiç fırlatmaz. Paketler `wasm-bindgen 0.2.130`
  (SHA-256 sabit) ile `nodejs` ve `web` hedeflerine; testler Node'da işleyici üzerinden. Gerçek tarayıcıda
  Worker denemesi Faz 9'da.
- **Sonuç klasörü (geçici):** `circuits::publish` toplayıcının çıktısını yerel bir klasöre yazar
  (`manifest.bin`, `voting-root.bin`, `election.json`, `groups/`, `merges/`, `final.bin|json`); `verifier-cli`
  bunu okur. Ethereum/Arweave'deki kesin yayın biçimi Faz 7, 8 ve 11'de belirlenir.
- **`verifier-cli verify <klasör> [--admin-key <dosya>]`:** grup doğrulayıcı anahtarını devreden kendisi
  türetir (toplayıcıya güvenmez), birleştirme anahtarlarını grup sayısından yeniden kurar. `--admin-key`
  verilmezse bildirgedeki anahtar kullanılır ve SHA-256 parmak izi karşılaştırma için yazılır. Çıkış kodu 0
  geçerli, 1 geçersiz, 2 kullanım/girdi hatası.
- **CI:** `wasm` işi (Node testleri) `ci.yml`'de; ağır testler `e2e.yml`'de, yalnızca o iş akışında
  `-C target-cpu=x86-64-v3` (AVX2; GitHub'ın x86 çalıştırıcılarında var, genel derlemeden ~4,5 kat hızlı).
  `deny.toml` yalnızca sabitlenmiş Plonky3-recursion git kaynağına izin verir.
- **Ölçümler:** `docs/METRICS.md` (tanım, birim, gizlilik notu, Faz 2 değerleri). Örnekler:
  `voter_metrics`, `aggregation_metrics`.

---

## Faz 3 — 2026-12-12

### sqlx sorgu biçimi — soru (2026-12-12)
- **Bağlam:** task.md derleme zamanında denetlenen sorgular (`query!`, `cargo sqlx prepare`) istiyordu.
  sqlx 0.9.1 kaynağında doğrulandı:
  - `query!` ailesi her derlemede crate dizininden workspace köküne kadar `.env`'i `dotenvy` ile açıp
    ayrıştırıyor; kapatma ayarı yok (`sqlx-macros-core/src/query/metadata.rs`). Yalnızca `DATABASE_URL` ve
    `SQLX_OFFLINE(_DIR)` alınıyor; derleme hatası satırı değil yalnızca yolu yazıyor. dotenvy'nin
    ayrıştıramadığı bir `.env` satırı derlemeyi kırar.
  - `sqlx-cli`, `--no-dotenv` verilmezse `.env`'in tamamını `cargo check`'in ortamına yüklüyor (her
    bağımlılığın derleme betiği sırları görebilir) ve hatada satırı yazıyor.
  - sqlx pgpass dosyasını (`PGPASSFILE`, 0600 denetimli) destekliyor.
  İlk soruda makrolar için "satırı yazar" denmişti; yanlıştı, ikinci soruda düzeltildi.
- **Seçenekler:** çalışma zamanı sorguları · `query!` + güvenli ayarlar (`SQLX_OFFLINE=true`, parolasız
  `DATABASE_URL` + geçici pgpass, hep `--no-dotenv`, voting/edevlet sorguları ayrı crate'lerde, CI'da
  sqlx-cli) · bunlara ek olarak sır dosyasının adını değiştirmek (kökte `.env` kalmaz).
- **Karar: çalışma zamanı sorguları** (`sqlx::query`, `query_as`, `query_scalar`). Derleme `.env`'e hiç
  dokunmaz; yeni araç, ayar ya da sır işleyen betik yok. `clippy.toml` `query!` ailesinin 12 makrosunu
  yasaklar. Kural, aynı yol biçiminde bir yer tutucu crate ile repo dışında denendi: makrolar yakalanıyor,
  `sqlx::query` fonksiyonu serbest. Clippy yapılandırmadaki yolların gerçek sqlx'te çözüldüğünü de doğruluyor.
  `sqlx::migrate!` serbest; yalnızca göç klasörünü okur. **task.md'den sapma:** `.sqlx/` ve sqlx-cli yok.
  Sorgular `make test-db` ile ve CI'daki `db` işinde gerçek PostgreSQL'e karşı sınanır.

### SCRAM bağımlılıkları — soru (2026-12-12)
- sqlx-postgres, PostgreSQL parola doğrulaması (SCRAM-SHA-256) için izin listesinde olmayan RustCrypto
  crate'lerini çekiyor: `hmac 0.13`, `hkdf 0.13`, `md-5 0.11` (yalnızca sunucu MD5 isterse çalışır),
  `stringprep`. Her Rust Postgres sürücüsü aynılarını çekiyor.
- **Seçenekler:** kabul et · kabul etme (sürücü seçiminde dur).
- **Karar: kabul.** Yalnızca veritabanı sürücüsünün geçişli bağımlılığı; protokolde ve proje kodunda
  kullanılmaz. `deny.toml` değişmedi.

### Compose — soru (2026-12-12)
- **Seçenekler:** mevcut `deploy/docker-compose.yml` · testler için ayrı geçici Postgres · voting ve
  edevlet için ayrı sunucular · kök dizinde compose dosyası.
- **Karar: mevcut dosya yeterli.** Tek Postgres 18.7 konteyneri, iki veritabanı ve iki rol. Yerel
  geliştirme, `make test-db` ve CI'daki `db` işi aynı dosyayı `scripts/dev db-up` ile kullanır. Compose
  dosyası ve başlatma betikleri değişmedi (hacim sıfırlaması gerekmedi).

### Teknik kararlar
- **Sürümler:** `sqlx 0.9.1` (`runtime-tokio`, `postgres`, `migrate`, `macros`, `json`; TLS özelliği yok),
  `tokio 1.54.2`. `Cargo.lock`'a yalnızca ekleme yapıldı (83 paket); mevcut sürümler değişmedi, devre
  bağımlılıkları etkilenmedi. sqlx 0.9, dinamik SQL dizesini `AssertSqlSafe` olmadan reddediyor. Bu yalnızca
  test şeması adlarında kullanılıyor; ad önce düz tanımlayıcı (`a-z0-9_`) olarak denetleniyor.
- **Bağlantı:** yalnızca `127.0.0.1`, TLS yok (`PgSslMode::Disable`), parola SCRAM-SHA-256 ile
  doğrulanıyor. Rol adları sabit (`voting`, `edevlet`; başlatma betiğiyle aynı). Parola
  `*_DB_PASSWORD_FILE` dosyasından `Config::read_secret_file` ile okunuyor (0600 denetimi).
  `new_without_pgpass` kullanıldığı için `~/.pgpass` okunmuyor. `PgConnectOptions`'ın `Debug` çıktısı
  parolayı içerdiği için bu tür dışa açılmıyor ve yazdırılmıyor.
- **Göçler:** `crates/db/migrations/{voting,edevlet}/`, ikiliye `sqlx::migrate!` ile gömülü. Her
  veritabanının göçünü sahibi olan rol çalıştırıyor (süper kullanıcı gerekmiyor). Servisler göçleri
  açılışta uyguluyor (Faz 4/5). Birleşmiş bir göç dosyası değiştirilmez (sqlx sağlama toplamı
  (checksum) tutar); değişiklik yeni numaralı dosyayla yapılır.
- **Şema:** durum ve neden alanları Postgres ENUM yerine `text + CHECK`. Node'da düz dize olarak okunuyor
  ve değer eklemek tek satırlık göç. Bir birim test, CHECK listelerini `crates/api` enum adlarıyla
  karşılaştırıyor.
  - Boyutlar: özetler 32 B, oylama_id 28 B; imzalı nesneler kanonik postcard `bytea`.
  - Tekillik kısmi benzersiz indekslerle sağlanıyor: `(oylama_id, C_e) WHERE state = 'accepted'` ve
    `(oylama_id, N_e) WHERE state NOT IN ('pending','rejected')`. Bekleyen ve reddedilen tekrarlar
    kaydedilebiliyor; geçersiz ispat `N_e`'yi tüketmiyor.
  - Zaman damgası yalnızca `audit_log`, `admin_sessions` ve `wallets`'ta; IP/MAC sütunu yok. İkisi de
    `information_schema` üzerinden testle denetleniyor.
  - edevlet:
    - `TEST-` dışı kimlik CHECK ile reddediliyor; parola alanı yalnızca Argon2id PHC dizesi kabul ediyor.
    - Tek etkin K kısmi indeksle sağlanıyor; bir K hiçbir zaman ikinci kez kaydedilemiyor.
    - `approvals` imzalı izni saklıyor: aynı C_e'ye aynı imza dönmeli, yeniden imzalamak bunu garanti
      etmez. Kimlik, IP ve zaman yok.
- **İş kuyruğu protokolü** (`crates/db/src/queue.rs`; Faz 8'de Node aynısını uygular):
  - Alma: işlem (transaction) içinde `FOR UPDATE SKIP LOCKED`, ardından `SAVEPOINT`. Kilit iş boyunca
    tutuluyor; işin yazımları aynı işlemde yapılıyor.
  - Tamamlama: iş siliniyor ve işlem işleniyor (commit); işin yazımlarıyla birlikte görünür oluyor.
  - Yeniden deneme (retry): savepoint'e geri dönülüyor, `attempts + 1`. `MAX_ATTEMPTS = 5` aşılınca iş
    `failed` olarak işaretleniyor; silinmiyor, panelde görünüyor. `last_error` yalnızca düz bir kelime
    (Rust ve CHECK ile denetleniyor).
  - Uyandırma: tetikleyici, ekleme ve retry'da `NOTIFY zkv_jobs_<şema>` gönderiyor. `Waiter` dinleyiciyi
    ayrı bir görevde çalıştırıp `tokio::sync::Notify` ile uyandırıyor (sqlx dinleyicisinin iptal
    güvenliği (cancel safety) belgelenmemiş). Kaçan bildirimlere karşı 5 s yoklama yapılıyor; havuz
    kapanınca görev bağlantıyı bırakıp duruyor.
  - **Bilinen sınır:** çökme iş kaybettirmez, ama `attempts`'a da sayılmaz. Her seferinde işçiyi çökerten
    bir iş sonsuza kadar yeniden denenir. Kira süresi (lease) için seçmen etkinliğini izleyen bir tabloya
    zaman damgası gerekirdi; bu da gizlilik kuralına aykırı. Uzun işler (grup ispatı) bir bağlantı ve
    açık bir işlem tutar; havuz buna göre boyutlandırılır.
- **Testler:**
  - Her test geliştirme veritabanında kendi `zkv_test_<pid>_<n>` şemasında çalışıyor (`search_path`) ve
    `public`'e dokunmuyor. Paniğe giren testlerin şemaları sonraki çalıştırmada temizleniyor (yalnızca
    süreci artık çalışmayanlarınki).
  - DB testleri `#[ignore]`; `make test` Docker'sız kalıyor, `make test-db` Postgres'i başlatıp
    çalıştırıyor ve `make ci-local` bunu da içeriyor.
  - Çökme testi, test ikilisini alt süreç olarak çalıştırıp işi tutarken `SIGKILL` ile öldürüyor.
  - CI: `ci.yml`'de yeni `db` işi. `keys-dev` o anda geçici parolalar üretiyor, ardından `make test-db`.

### Ağ saldırganı değerlendirmesi — soru (2026-12-12)
- **Soru:** Ortadaki adam (MITM) ya da paketleri dinleyen bir üçüncü taraf, istekleri çözüp ağaçlara sahte
  taahhüt (commitment) sokabilir mi? Bu, Faz 3'te mi ele alınmalı?
- **Karar:** Faz 3'te HTTP yok (veritabanı yalnızca `127.0.0.1`). Konu ilgili fazlarda ele alınır. Faz 4'ün
  başında bu maddelerle kısa bir tehdit modeli tartışması yapılır.
- **Tasarımın zaten engelledikleri:**
  - K'nin değiştirilmesi: `RegistrationAck` K'yi ML-DSA imzasıyla döner. Cihaz K'yi karşılaştırır.
  - C_e'nin değiştirilmesi ya da sahte C_e: 1. ispat s'yi gerektirir. Açık girdiler kök, oylama_id, C_e.
  - Oyun değiştirilmesi: oy, 2. ispatın açık girdisi.
  - Çalınan C_e ya da oyun önden gönderilmesi: tekillik indeksleri ve karar kuralı (geçersiz ispat
    N_e'yi tüketmez).
  - Sahte yaprak listesi: kökler imzalı. Sonuç yalnızca hizmet engelleme (DoS).
- **Açık kalanlar ve fazları:**
  1. Güven çapası (trust anchor): admin ML-DSA açık anahtarı seçmen uygulamasına gömülür ve bildirge
     bununla doğrulanır (Faz 9). Gömülmezse MITM sahte bildirge ve sahte anahtarlar sunabilir.
  2. Kayıt onayındaki K'nin otomatik denetimi (yalnızca gözle parmak izi değil); CSRF ve oturum testleri
     (Faz 4).
  3. Trafik analizi (zamanlama ve boyut ile IP ↔ C_e): dolgu (padding), rastgele bekleme, aktarıcı
     (Faz 6). Aktarıcı ile ağ geçidinin işbirliği bilinen sınır (Faz 15).
  4. Hizmet engelleme (DoS): aktarıcısız uçlarda hız sınırı, `pending` satır üst sınırı (Faz 5/6).
  5. TLS sertifikaları EC: anahtar değişimi X25519MLKEM768 ile "şimdi kaydet, sonra çöz" saldırısına
     dayanıklı, kimlik doğrulama klasik. İçerik ML-DSA imzalı. Bilinen sınır (Faz 15).
  6. Postgres bağlantısı TLS'siz: tek makinede sorun yok. Veritabanı ayrı makineye taşınırsa TLS gerekir
     (Faz 15'te sınır).
  7. Bayt değiştirilmiş isteklerin reddedildiğini gösteren testler (Faz 5 ve 9).

---

## Faz 4 — 2026-12-12

### Tehdit modeli: ağ saldırganı ve kimlik bağları — soru (2026-12-12)
Faz 3'teki "Ağ saldırganı değerlendirmesi" kaydının Faz 4 maddeleri faz başında tartışıldı. Kullanıcı ayrıca
çerezler ile taahhütler (C_e) arasında bağ kurulması riskini sordu: izin ucu e-Devlet'le aynı ana makinede
olduğundan tarayıcı oturum çerezini izin isteğine kendiliğinden ekler. Çerezler porta göre ayrılmaz.
Aynı bağlantının yeniden kullanılması (keep-alive) ve TLS oturum devamı (session resumption) da iki isteği
birbirine bağlayabilir.

- **Oturum** (oturum + K değişiminde parola tekrarı · yalnızca oturum · oturumsuz kayıt) → **oturumsuz
  kayıt.** Kayıt ve durum istekleri kimlik, parola ve K'yi tek seferde taşır; çerez yoktur.
  **task.md'den sapma** ("oturum (opak belirteç)"). Gerekçe: çerez ile C_e arasındaki bağ, CSRF ve oturum
  çalınması (bununla saldırgan kendi K'sini kaydedip seçmenin yerine oy kullanabilirdi) kökten kalkar.
  `edevlet.sessions` tablosu yeni bir göçle kaldırılır. Koşullar:
  - Argon2id doğrulaması kimlik başına ve IP başına hız sınırlıdır. Başarısız denemelerden sonra bekleme
    süresi artar. Aynı anda çalışan Argon2 doğrulamaları bir semaforla sınırlıdır, böylece bellek
    maliyetiyle hizmet engelleme (DoS) yapılamaz. Sayaçlar yalnızca bellektedir; IP saklanmaz ve loglanmaz.
  - Admin paneli bu karardan etkilenmez; orada ML-DSA girişli oturum kalır (Faz 10).
- **CSRF** (SameSite + Origin + JSON · ek olarak CSRF belirteci · yalnızca SameSite) → **Origin + JSON.**
  Çerez olmasa da katman kalır. `Origin` izin listesinde olmalıdır (yoksa ya da eşleşmezse 403). Yalnızca
  `Content-Type: application/json` kabul edilir.
- **Kimliksiz uçların ayrılması** (ayrı dinleyici + başlık reddi · aynı dinleyici + başlık reddi) → **ayrı
  dinleyici.**
  - İzin ucu ve uygunluk ağacı ayrı bir port ve yönlendiricidedir (router); bu tarafta kayıt kodu yoktur.
  - `Cookie` ya da `Authorization` başlığı taşıyan istek 400 alır.
  - Bu dinleyicide TLS oturum devamı kapalıdır.
  - Gerçek e-Devlet'in kendi oturumu olacağı için bu katman mock'ta da kalır. Ekler (kullanıcı):
  - IP, User-Agent ve istek zamanı loglanmaz; yalnızca toplu sayaçlar tutulur.
  - Uygunluk ağacı herkese aynı baytlarla, köküyle birlikte sunulur. Tek bir Merkle yolu istemek için uç
    yoktur; istemci bütün yaprakları indirir ve yolu kendisi hesaplar. Yalnızca kendi yolunu istemek
    yaprağın indeksini, dolayısıyla kimliği sızdırırdı.
  - Faz 6'dan sonra kimliksiz uçlara doğrudan erişim yalnızca geliştirme profilinde açık kalır; diğer
    profillerde yalnızca OHTTP ağ geçidinden gelen istekler kabul edilir.
  - İstemci kuralları (Faz 9): taahhüt ve oy OHTTP ile gönderilir; `credentials: 'omit'`; en az başlık;
    rastgele gecikme.
- **TLS** (Faz 4 ortak modül · Faz 4 her yerde zorunlu · Faz 15) → **Faz 4, ortak modül.** rustls +
  aws-lc-rs, yalnızca TLS 1.3, X25519MLKEM768 öncelikli. 127.0.0.1'de isteğe bağlıdır (yerel geliştirme
  düz HTTP). Loopback dışı bir adrese TLS'siz bağlanılırsa servis açılmaz. Test: el sıkışma
  X25519MLKEM768 ile kurulur, TLS 1.2 reddedilir, kimliksiz dinleyicide oturum devamı yoktur.
- **Bayt testleri ve istemci denetimleri** (e-Devlet uçları şimdi · yalnızca istemci denetimi) → **şimdi.**
  - İstekler sıkı ayrıştırılır: bilinmeyen alan reddedilir, gövde boyutu sınırlıdır, kodlama kanoniktir.
  - Kayıt ve izin isteklerinin her alanında bit çevirme testi yapılır: yanıt 4xx olmalı, veritabanı
    değişmemeli.
  - İstemci denetimleri `crates/api`'de ortak fonksiyonlardır: RegistrationAck için imza ve K eşitliği;
    Permit için imza, C_e ve oylama_id.
  - Faz 5 ve 9 kendi uçları için aynısını ekler.

### Teknik kararlar
- **RegistrationAck biçimi değişmez.** Her cihaz kendi K'sini taze ürettiği için K tek kullanımlık değer
  (nonce) işlevi görür. K'nin değiştirilip değiştirilmediğini görmek için parolalı bir durum ucu vardır;
  etkin K'nin parmak izini döner.
- **İstemcinin e-Devlet açık anahtarı:** Faz 4'te yapılandırmadan okunur. Faz 9'da seçmen uygulamasına
  gömülür ve bildirgedeki anahtarla karşılaştırılır.
- **Sayılar:** uygun yaprak sayısı il ve yaş bandına göre verilir; 5'ten küçük hücreler gizlenir.
  **Onaylanan C_e sayısı yalnızca toplam olarak verilir.** İl ve yaşa göre kırmak C_e'yi kimliğe bağlamayı
  gerektirir (task.md'den sapma).
- **Uygunluk ağacının Arweave'e yayını:** e-Devlet, voting veritabanına (dolayısıyla iş kuyruğuna)
  erişemez (Faz 3). Bu yüzden ağacı kimliksiz dinleyiciden yayımlar. Faz 5'te voting-server ağacı çeker,
  imzayı doğrular ve `arweave_upload` işini kuyruğa ekler.
- **Uygunluk talebi:** `POST /v1/elections`, gövdesi admin imzalı bildirgedir. Admin açık anahtarıyla
  doğrulanır; aynı istek tekrar gelirse sonuç değişmez (idempotent). Kesim tarihinde bir arka plan görevi
  ağacı kurar ve imzalar.
- **Test hesapları:** bir kütüphane fonksiyonu ve yalnızca geliştirme profilinde çalışan bir alt komut
  (`edevlet-mock create-test-accounts`). Faz 8'deki devtool aynı yolu kullanır.
- **HTTP ve TLS kütüphaneleri:** `axum 0.8.9`, `hyper 1.13`, `hyper-util 0.1.22`, `rustls 0.23.49`
  (yalnızca `aws_lc_rs` + `prefer-post-quantum` + `std`; `tls12` özelliği yok), `tokio-rustls 0.26.6`,
  `tower 0.5.3`. Hepsi MIT ya da MIT/Apache/ISC. rustls'in en yeni sürümü `0.24.0-dev` (ön sürüm)
  olduğu için kararlı 0.23 seçildi. TLS önyüz crate'i (`axum-server`) kullanılmadı: `rustls/tls12`'yi
  zorunlu açıyor. Yerine `crates/net`'te kendi kabul döngümüz var. Bu döngü TLS el sıkışmasına ve
  istek başlığına 10'ar saniye süre tanır, eş adresini yalnızca hız sınırı için `ConnectInfo` olarak
  iletir ve istenirse keep-alive'ı kapatır. `rcgen` yalnızca testte kullanılır (öz imzalı sertifika). Kilit
  dosyasında `ring` görünüyor ama hiçbir hedefte derlenmiyor (`cargo tree -i ring` boş).
- **Anahtar değişimi grupları:** yalnızca X25519MLKEM768 (önce) ve X25519. Klasik istemci X25519'a
  düşer. TLS 1.3 el sıkışması bütün konuşma dökümünü (transcript) imzaladığı için ortadaki adam istemciyi
  zorla klasik gruba düşüremez (downgrade).
- **Kimliksiz dinleyicide keep-alive kapalı:** her istek ayrı bağlantıda gelir. Bağlantının yeniden
  kullanılması iki kimliksiz isteği birbirine bağlayamaz.
- **Kanonik metin:** özetler (K, C_e, oylama_id) yalnızca küçük harfli hex kabul eder (`core::field`).
  Aynı değerin büyük harfli yazımı reddedilir. İspat baytları çözülüp yeniden kodlanır ve baytlar aynı
  olmalıdır (postcard sondaki fazla baytları sessizce yok sayıyordu).
- **Yapılandırma anahtarları:** `EDEVLET_ANON_PORT=8084`, `EDEVLET_BIND`, `EDEVLET_ALLOWED_ORIGINS`,
  `EDEVLET_TLS_CERT_PATH` (açık), `EDEVLET_TLS_KEY_FILE` (`[SIR]`, isteğe bağlı).
  - Sertifika `_PATH` ile bitiyor, çünkü `_FILE` ile biten anahtarlar şemada sır dosyası sayılıyor.
  - `doctor` TLS anahtarını isteğe bağlı sayıyor ve 32 bayt beklemiyor.
  - `.env.ci`'ye aynı anahtarlar eklendi.
- **Admin açık anahtarı (geliştirme):** `ADMIN_MLDSA_PUBLIC_KEY_FILE` henüz hiçbir araçla üretilmiyor.
  Dosya yoksa ve `APP_ENV=dev` ise servis anahtarı geliştirme admin seed'inden türetir ve bunu yazar.
  Gerçek kurulumda dosya zorunludur.
- **Aynı bildirge:** aynı oylama için tekrar gelen talepte imzalı baytlar değil, bildirge içeriği
  karşılaştırılır. ML-DSA imzası rastgeleleştirilmiştir (randomized): aynı bildirgenin iki imzası farklıdır.
- **Hız sınırı değerleri:** adres başına 20 deneme, dakikada 20 dolum (IPv6 /64 olarak). Kimlik başına 3
  ücretsiz hatalı parola; sonra 1, 2, 4, … saniye, en çok 15 dakika; doğru parola sayacı sıfırlar;
  24 saat sessizlik sayacı unutturur. Aynı anda 4 Argon2 doğrulaması ve 2 ispat doğrulaması; boş yer
  5 saniyede açılmazsa 503. Var olmayan kimlik sahte bir özetle doğrulanır, böylece yanıt süresi kimliğin
  var olup olmadığını ele vermez.
- **Bit çevirme testleri:**
  - Kayıt isteğinin her bitine dokunulur. Sonuç ya 4xx'tir (veritabanı değişmez) ya da çevrilen bit K'yi
    başka geçerli bir K'ye çevirmiştir. İkinci durumda istek o K için kabul edilir, ama cihazın ack
    denetimi bunu yakalar. Sunucu tarafında bu ikinci durumu ayırt etmenin yolu yoktur; bütünlük TLS'e ve
    cihaz denetimine dayanır.
  - İzin isteğinde ispat dışındaki her bit, ispatın içinden de dağıtılmış ~49 konumda 3 bit çevrilir.
    Toplam 1.000'in üzerinde istek gider; hepsi 4xx alır ve hiçbir izin saklanmaz.
- **Bilinen sınırlar:**
  - Kayıtlarda zaman damgası yok (gizlilik). Ağaç, kesimden en çok 5 saniye sonra o anda etkin olan
    kayıtlardan kurulur.
  - Gizlenen küçük hücreler, toplamdan çıkarma yoluyla tek gizli hücre kalırsa hesaplanabilir. Mock
    verisinde kabul edildi; gerçek kullanımda tamamlayıcı gizleme (complementary suppression) gerekir.
- **İzin tablosu:** `approvals` yalnızca oylama, C_e ve izni tutar; bir test sütunları denetler.

---

## Güvenlik bakımı — 2026-12-13

### pre-push sır taraması — soru (2026-12-13)
- **Soru:** gitleaks yalnızca commit'ten önce mi çalışıyor, push'tan önce de çalışmalı mı?
- **Durum:** `pre-commit` her commit'te eklenen değişiklikleri tarıyordu. Şunlar taranmıyordu:
  `git commit --no-verify` ile yapılan commit'ler, rebase ve cherry-pick ile yeniden yazılanlar, kancalar
  kurulmadan önce ya da başka makinede yapılanlar. Faz dallarına PR açılmadan push edildiği için CI'ın
  tam geçmiş taraması da ancak PR açılınca çalışıyordu. Repo herkese açık; push edilmiş bir sır geri
  alınamaz, yalnızca değiştirilebilir.
- **Seçenekler:** ekle · ekleme (CI ve pre-commit yeterli).
- **Karar: ekle** (kullanıcı, PR #10'dan sonra ayrı dalda). `scripts/git-hooks/pre-push`:
  - Git'in verdiği her ref için yalnızca gönderilecek commit'leri tarar: var olan dalda
    `uzak..yerel`, yeni dalda `yerel --not --remotes=<uzak>`. Silme işlemleri atlanır.
  - Bulguyu `--redact` ile gösterir, sırrın kendisini basmaz. gitleaks kurulu değilse push'u durdurur.
  - `make hooks` ile kurulur (`core.hooksPath`). Testler `scripts/test/hooks.test.mjs`'de: uzakta zaten
    olan eski bir sır yeniden taranmaz; gönderilecek sır hem yeni hem var olan dalda engellenir; silme
    geçer.
- **Sınır:** `git push --no-verify` kancayı atlar; kanca kazaya karşı bir ağdır, kasıta karşı değil. Son
  savunma GitHub tarafıdır: CI'daki tam geçmiş taraması ve repo ayarlarındaki secret scanning / push
  protection (bu ayarları proje sahibi yapar).

---

## CI bakımı — 2026-12-13

### CI test özeti — soru (2026-12-13)
- **Soru:** CI'da iş adları neyin denetlendiğini söylemiyor; proje sahibi bir fazı CI'dan okuyarak
  değerlendiriyor. Testler CI'da nasıl açıklanmalı?
- **Seçenekler:** (a) Faz 5'ten önce ayrı küçük dalda (`ci-test-ozeti`) otomatik özet + katalog ·
  (b) Faz 5 içinde · (c) yalnızca iş adlarını uzatmak.
- **Karar: (a).**
  - **Otomatik özet:** her test işinin (`rust`, `db`, `wasm`, `node`, e2e `heavy`) sonunda, testler
    kalsa da çalışan bir "Test summary" adımı `scripts/test-summary.mjs` ile işin özet sayfasına
    (`$GITHUB_STEP_SUMMARY`) dosyaya göre gruplanmış bir tablo yazar: okunur test adı (`_` → boşluk),
    ✅ / ❌ / ⏭️; kalan testi olan dosya açık gelir. Adlar testlerin kendisinden okunur, ayrı bir liste
    tutulmaz. `cargo test` çıktısı `tee` ile günlüğe yazılır (adımlar `shell: bash` ile pipefail'li);
    birim testlerin dosyası modül yolundan ve `cargo metadata`'dan bulunur. `node --test` dosya adı
    vermediği için `scripts/test-reporter.mjs` raporlayıcısı `spec`'in yanında JSON satırları yazar
    (yerelde geçici klasörde bir dosya, CI'da `NODE_TEST_REPORT`; Faz 5'te `/dev/null`'dan çevrildi,
    çünkü Node 24 hedefe `fsync` çağırıyor ve `/dev/null` bunu reddediyor).
  - **Katalog:** `docs/TESTS.md` her test dosyasının neyi neden denetlediğini Türkçe anlatır; her girdinin
    tek satırlık `**Özet:**`'i özet tablosunda dosyanın yanında görünür. `scripts/test/tests-catalog.test.mjs`
    katalogda olmayan test dosyasında, artık olmayan dosya girdisinde ve Özet'siz girdide kırılır.
  - **İş adı:** `db` işi e-Devlet mock testlerini de çalıştırdığından adı "PostgreSQL (migrations, job
    queue, uniqueness, role separation, e-Devlet mock)" oldu. Dal koruması zorunlu kontrol adı
    tanımlamadığı için (2026-12-13 itibarıyla korumasız) ad değişikliği bir şeyi bozmaz.
- **Gerekçe:** Açıklama testlerin adından ve katalogdan gelir; katalog testle zorlandığı için kodun gerisinde
  kalamaz. Faz 5'ten önce yapıldı ki yeni fazın testleri ilk günden kataloğa girsin.

### Dependabot uyarıları — soru (2026-12-13)
- **Durum:** Açık 62 uyarının (1 kritik, 36 yüksek, 22 orta, 3 düşük; tar, axios, ws, stream-json, glob,
  @graphql-tools) hepsi `tools/arlocal/package-lock.json`'daydı. Ürün kodunda (Rust crate'leri, ana npm
  çalışma alanı, servisler) uyarı yoktu.
- **Seçenekler:** geldikçe düzelt · proje sonunda (Faz 15) toplu ele al.
- **Karar:** **Yalnızca `tools/arlocal` uyarıları Faz 15'e (sürüm) ertelenir.**
  - Ürün kodundaki her uyarı, geldiği fazın içinde düzeltilir; ertelenmez.
  - Faz 15'te: ArLocal uyarıları giderilir (ArLocal'ın yeni sürümü olmayabilir; npm `overrides` denenir,
    ArLocal duman testiyle doğrulanır). Dağıtılan `services/arweave-writer`'ın Turbo SDK zinciri (Faz 8)
    de aynı adımda gözden geçirilir.
  - Dependabot güvenlik güncellemeleri açık kalır; `tools/arlocal` için açtığı PR'lar sorulmadan
    birleştirilmez (Faz 15'e kadar açık bırakılır ya da proje sahibinin kararıyla kapatılır).
- **Gerekçe:** ArLocal dağıtılmayan, yalnızca yerel/CI test aracıdır (Faz 0 kararı), 127.0.0.1'e bağlanır
  ve yalnızca kendi testlerimizin verisini işler. Rust bağımlılıkları CI'da `cargo-deny` (RustSec) ile
  sürekli denetlenir.

---

## Faz 5 — 2026-12-12

### Faz başı soruları — soru (2026-12-12)
Hepsinde önerilen seçenek seçildi.
- **S5.1 Reddedilen ispat gövdeleri** (kapanışta sil · denetim için sakla) → **kapanışta sil.** Oylama
  kapanınca reddedilen taahhüt ve oy ispatlarının baytları silinir (`proof = NULL`); ret nedeni kalır.
  Kabul edilen uygunluk ispatları (eligibility proofs) denetim kurumu için saklanır.
- **S5.2 Ara sonuç gizliliği** (PoC'de kabul · ML-KEM ile şifreleme) → **PoC'de kabul.** Sunucu oyları
  açık görür (oy, oy ispatının açık girdisi (public input)); bilinen sınır. Kullanıcı canlı sayım istedi;
  ikinci soruda (katılım canlı, sonuç kapanışta · aday sayımı da canlı, yalnızca admin · herkese açık
  canlı sayım) **katılım canlı, sonuç kapanışta** seçildi:
  - Oylama sürerken admin yalnızca katılımı görür (alınan, doğrulanan, ret nedenleri).
  - Aday başına sayım kapanış anında "resmî olmayan" olarak görünür; birleşik ispat (aggregate proof)
    bitince resmîleşir. Gerçek seçimlerdeki gibi sonuçlar sandık kapandıktan sonra akar.
  - Oy ispatları ve (N_e, oy) listesi Arweave kuyruğuna yalnızca kapanışta girer; oylama sürerken
    herkese açık bir sayım yapılamaz.
  - ML-KEM seçeneği reddedildi: oy, oy ispatının açık girdisi olduğu için canlı doğrulama ve fiş de
    kapanışa kayardı.
- **Admin geçidi, Faz 10'dan önce** (imza yetkidir: HTTP uçları · yalnızca CLI alt komutları · küçük
  admin-api şimdi) → **imza yetkidir: HTTP uçları.** voting-server'da `POST /v1/elections` (admin imzalı
  bildirge) ve `POST /v1/elections/{id}/voting-root` (admin imzalı oylama kökü). İkisi de
  `ADMIN_MLDSA_PUBLIC_KEY_FILE` ile doğrulanır; aynı istek tekrar gelirse sonuç değişmez (idempotent).
  e-Devlet'in uygunluk talebiyle aynı desen; Faz 10'daki admin CLI bunları çağırır.
- **Oylama ağacı yayını** (yapraklar + e-Devlet izinleri · yalnızca yapraklar) → **izinlerle.** Her
  yaprak (C_e) e-Devlet'in imzalı izniyle (permit) birlikte yayımlanır: admin kökü imzalamadan önce ve
  herkes sonradan her C_e'nin e-Devlet onaylı olduğunu doğrulayabilir; sunucu ağaca sahte C_e sokamaz
  (ballot stuffing). İzin yalnızca (oylama_id, C_e) üzerine ML-DSA imzasıdır, kimlik içermez. Maliyet:
  yaprak başına ~3,3 KB; 1.024 yaprakta ~3,4 MB Arweave verisi.
- **Durum sorgusu** (POST gövdesi · GET yolu) → **POST gövdesi.** `POST /v1/ballots/status` ve
  `POST /v1/commitments/status`; N_e ve C_e hiçbir URL'de görünmez (erişim logları, vekil sunucular,
  tarayıcı geçmişi, Referer). Faz 1'deki taslak yorum (`GET …/ballots/{nullifier}`) bu kararla değişti.
- **Anket** (Faz 11'e ertele · şimdi, yalnızca N_e ile) → **Faz 11'e ertelendi.** Sorun: sonuç
  yayımlanınca bütün N_e'ler Arweave'de herkese açık olur; yalnızca (oylama_id, N_e, cevap) isteyen bir
  uçta herkes başkası adına cevap verebilir. Anket doğrulayıcıyla birlikte (Faz 11, issue #3) tasarlanır;
  `poll_responses` tablosu kalır.
- **Ortak HTTP kodu** (`crates/net`'e taşı · kopyala ve uyarla) → **taşı.** e-Devlet mock'taki istek
  kapısı (gate), hata gövdesi, sıkı gövde ayrıştırma ve adres başına hız kovası (token bucket)
  `crates/net`'e taşınır; iki servis aynı kodu kullanır. Kimlik başına bekleme e-Devlet'te kalır.

### Teknik kararlar
- **Ortak HTTP kodu:** e-Devlet mock'taki istek kapısı (gate), hata gövdesi, sıkı gövde ayrıştırma ve adres
  kovası (token bucket) `crates/net/src/http/`'ye taşındı. Reddedilen istek, servisin kendi sayacını
  artıran bir geri çağırmayla (`OnRefused`) bildirilir. e-Devlet'in davranışı değişmedi (`make test-db`).
- **HTTP istemcisi:** `crates/net/src/client.rs`, hyper'ın istemcisi ve `http-body-util 0.1.5` ile küçük
  bir GET istemcisi: süre sınırı, gövde üst sınırı, her istekte yeni bağlantı. Düz HTTP yalnızca loopback
  adrese gider; ad çözülünce bütün adresler bağlanmadan önce denetlenir. `https://` için PEM güven çapası
  (trust anchor) dosyası verilir; rustls, yalnızca TLS 1.3, X25519MLKEM768 öncelikli.
  - **Düzeltme:** plan "yeni crate yok" diyordu. hyper'ın `client` özelliği kilit dosyasına iki küçük MIT
    crate ekledi: `want` ve `try-lock 0.2.5`. İkisi de izin listesinde; `cargo deny` denetler.
- **Kanonik ispat baytları:** `zkv_circuits::stark::decode_canonical`. postcard sondaki fazla baytları
  kabul ettiği için çözülen ispat yeniden kodlanır ve baytlar aynı olmalıdır; böylece bir ispatın tek
  yazılışı vardır. e-Devlet, oylama sunucusu ve işçi ispat baytlarını yalnızca bununla çözer. Devre ve
  AIR değişmedi.
- **Göç `0002_voting_server.sql`** (0001'e dokunulmadı):
  - `elections`'a bildirgenin açık takvimi (Unix saniye) ve e-Devlet'ten çekilen uygunluk yaprakları
    eklendi. Takvim her seçmen için aynıdır; bir seçmenin ne zaman bir şey yaptığını tutmaz. Zamanlayıcı
    süresi gelen seçimleri düz SQL ile bulur.
  - `voting_trees`: dondurulan oylama ağacının yaprakları (kabul edilen C_e, sıralı, dolgusuz) ve admin'in
    imzalayacağı imzasız kök (kanonik `VotingRoot` baytları). Bir kez yazılır.
  - `ballots.proof_valid`: doğrulama ile karar ayrıldı. CHECK: sayılan oyun ispatı geçerlidir ve fişi
    vardır; bekleyen ya da reddedilen oyun fişi yoktur. `proof_valid IS TRUE` yazıldı, çünkü SQL'de
    `NULL` sonuçlu bir CHECK geçer.
  - Satır `pending`'den çıkınca tetikleyici `NOTIFY zkv_decided_<şema>` gönderir; yük yalnızca iç satır
    numarasıdır ve sistem dışına çıkmaz. Bekleyen satır sayımı için kısmi indeksler.
- **Evreler:** `registration` → (kesimden sonra ağaç çekilip doğrulanınca) `preparation` → (imzalı kök
  geldiyse ve oylama başladıysa) `voting` → (oylama bitti ve bekleyen oy yoksa) `counting`. Kök geç
  gelirse oylama geç açılır, bitiş değişmez. Zamanlayıcı 2 saniyede bir çalışır; her adım seçim satırını
  `FOR UPDATE` ile kilitleyip koşulunu işlem içinde yeniden denetler, birden çok süreçte güvenlidir.
- **Kayıt ile dondurma ve kapanış yarışı:** taahhüt ya da oy kaydeden istek seçim satırına `FOR SHARE`
  alır ve evreyi işlem içinde yeniden denetler. Dondurma ve kapanış `FOR UPDATE` alır, bekleyen satır
  kalmadığını yeniden sayar. Böylece dondurulmuş ağaca sonradan taahhüt, kapanmış seçime sonradan oy
  giremez.
- **Karar zinciri (decision chain):** işçi ispatı kilit almadan önce doğrular (yavaş kısım, satıra
  dokunmaz). Sonra (oylama, N_e) danışma kilidi (advisory lock, `hashtextextended`) altında `proof_valid`'i
  yazar ve o N_e'nin bekleyen oylarını sıra numarasıyla karara bağlar:
  - geçersiz ispat hemen `invalid_proof` ile reddedilir; N_e'yi tüketmez;
  - geçerli ispat, kendinden küçük numaralı doğrulanmamış bir oy varsa bekler; yoksa ilk geçerli oy
    `verified` olur ve sunucu imzalı fişini alır, sonrakiler `duplicate` olur.
  Hangi doğrulama önce biterse bitsin küçük numaralı geçerli oy sayılır. Taahhütte de (oylama, C_e)
  kilidi vardır; aynı C_e'nin ikinci kabulü `duplicate` olur. Veritabanının benzersiz indeksleri (Faz 3)
  son savunmadır.
- **Cevap bekleme:** taahhüt ve oy cevabı işçinin kararını en çok 1 saniye bekler, sonra satırı bir kez
  okur. Tek bir arka plan görevi `zkv_decided_<şema>`'yı dinler; istek beklemeye işlemini commit
  etmeden önce kaydolur, böylece karar dinlenmeden gelemez. Bağlantı koparsa bütün bekleyenler uyandırılır.
- **Ucuz ön kontroller** (hiçbiri bir şey kaydetmez): sıkı gövde ve sürüm; seçim, evre ve zaman penceresi;
  taahhütte iznin bildirgedeki e-Devlet anahtarıyla imzası; oyda `vote < choice_count`; ispat baytları
  kanonik. Aynı C_e zaten kabul edildiyse yeni satır açılmadan `accepted` döner. Sayılmış bir N_e ile
  gelen oy 409 alır; cihaz fişini durum ucundan alır. Bekleyen üst sınırı: oylama başına 2.048, aynı C_e
  ya da N_e için 4; aşılırsa 503.
- **İşçi:** `VERIFIER_CONCURRENCY` görev (varsayılan 4), hepsi tek bir kuyruk bekleyicisini (Waiter)
  paylaşır; havuz görev sayısı + 2 bağlantı. İspat doğrulaması `spawn_blocking`'de. Hata türleri sabit
  kelimelerdir (`db_error`, `bad_row`, `bad_payload`, `wrong_server_key`). Bildirgedeki `keys.server`
  işçinin anahtarı değilse fiş imzalanmaz, iş yeniden denenir: cihazın doğrulayamayacağı bir fiş hiç
  fiş olmamasından kötüdür.
- **Sunucu anahtarı:** oylama sunucusu `SERVER_MLDSA_SEED_FILE`'dan yalnızca açık anahtarı türetir (Faz 15'te değişti: açık
  anahtar dosyasını okur); fişi işçi imzalar. Yayımlanan bildirgenin `keys.server`'ı bu anahtar olmalıdır (değilse 400).
- **Arweave iş yükü (payload):** yalnızca başvuru: `{"item": …, "election_id": "<hex>"[, "seq": n]}`.
  Öğeler: `manifest` (yayında), `eligibility_tree` (ağaç doğrulanınca), `voting_tree` (kök imzalanınca),
  `ballot_proof` (kapanışta, sayılan her oy için) ve `ballot_list` (kapanışta). Baytlar ve etiketler
  Faz 8'de yükleyicinin işidir.
- **Hız sınırı:** yalnızca POST'larda, adres başına; varsayılan anlık 600, dakikada 6.000 dolum. Aktarıcı
  (relay) arkasında bütün seçmenler aktarıcının adresinden geldiği için değerler yüksektir; Faz 6'da
  gözden geçirilir. GET'ler sınırsızdır; oylama ağacı imzalandıktan sonra değişmez önbellek başlığıyla
  sunulur.
- **Loglar:** servisler logu enjekte edilebilen bir yazıcıya (sink) basar. Satırlar sabit metin ve açık
  oylama_id'dir; tekrar eden bir sorun seçim başına bir kez yazılır. Testler logları ve işçinin stderr'ini
  N_e, C_e, uygunluk yaprağı ve ispat baytları için hex ve base64 olarak tarar.
- **Yapılandırma anahtarları:** `VOTING_SERVER_BIND`, `VOTING_ALLOWED_ORIGINS`,
  `VOTING_SERVER_TLS_CERT_PATH` + `VOTING_SERVER_TLS_KEY_FILE` ([SIR], isteğe bağlı; `make doctor`'da da
  isteğe bağlı), `VOTING_RATE_BURST`, `VOTING_RATE_PER_MINUTE`, `EDEVLET_ANON_URL`, `EDEVLET_ANON_CA_PATH`,
  `VERIFIER_CONCURRENCY`.
- **Testler:** bit çevirme testleri e-Devlet'teki desenle yazıldı: imza ve ispat dışındaki her bit,
  onların içinde yayılmış konumlar; her biri 1.000'in üzerinde istek. Hiçbir bozuk istek kabul edilmez ya
  da sayılmaz. Çökme testinde işçi gerçek bir alt süreçtir; ilk karardan hemen sonra `SIGKILL` ile
  öldürülür, ikinci süreç bütün işleri kurala göre bitirir.
- **Bilinen sınırlar:**
  - Sunucu oyları açık görür (S5.2, PoC sınırı).
  - Fiş zorlamaya (coercion) dayanıklı değildir: seçmen fişini başkasına gösterebilir.
  - Bir doğrulama işi veritabanı hatasıyla `MAX_ATTEMPTS` kez başarısız olursa `failed` olur ve satır
    `pending` kalır; kapanış onu bekler. Başarısız işleri gösterip yeniden kuyruğa almak admin panelinin
    işidir (Faz 10).
  - Bekleyen üst sınırının sayımı kayıtla aynı işlemde değildir; eşzamanlı isteklerle sınır biraz
    aşılabilir. Sınırın amacı kuyruğu kabaca bağlamaktır.
  - Admin kökü imzalamazsa seçim `preparation`'da kalır, oylama açılmaz.
  - Sayaçlar henüz dışa açılmıyor (Faz 12).

---

## Faz 6 — 2026-12-12

### S6.1 OHTTP kütüphanesi — soru (2026-12-12)
Araştırma (crates.io, crate kaynakları, RustSec, IETF datatracker; 2026-12-12):
- **Standartlar:** OHTTP RFC 9458. Kuantum sonrası HPKE `draft-ietf-hpke-pq-05` (2026-07-06): ML-KEM-768
  `0x0041`, MLKEM768-X25519 (X-Wing) `0x647a`. X-Wing `draft-connolly-cfrg-xwing-kem-11` (2026-09-23); -06'dan
  sonra algoritma değişmemiş (değişiklik günlüğü: ASN.1, açıklamalar). İkisi de taslak (draft).
- **Kütüphaneler:**
  - `ohttp` + `bhttp` 0.8.0 (RFC 9458'in yazarı, MIT/Apache): tam OHTTP; X-Wing var (rust-hpke 0.14), saf
    ML-KEM yok; X-Wing ile yalnızca AES-128-GCM / ChaCha20 (AES-256-GCM yok). Altındaki RustCrypto `ml-kem` ve
    `x-wing` "never independently audited".
  - `hpke` (rust-hpke) 0.15.2 (MIT/Apache): ML-KEM ve X-Wing; ücretli denetim yok.
  - `hpke-rs` + `hpke-rs-libcrux` 0.8.2 (Cryspen / CE Labs, MPL-2.0): yalnızca HPKE; ML-KEM-768, X-Wing,
    AES-256-GCM; taslağın test vektörleriyle doğrulanmış (değişiklik günlüğü). libcrux ML-KEM hax ile biçimsel
    doğrulanmış (formally verified); bağımsız denetim belirtilmemiş. RustSec: `hpke-rs` ≤0.5.0'da üç kayıt
    (nonce taşması dahil; 0.6.0'da düzeltildi), `libcrux-kem` ≤0.0.9'da iki panik (0.0.10'da düzeltildi).
  - `aws-lc-rs` 1.19: HPKE ve X-Wing'in Rust API'si yok; wasm32'ye derlenmiyor.
  - `ohttp-relay` (payjoin): MITNFA, izin listesinde değil; yalnızca aktarıcı.
- **Seçenekler:** hpke-rs + libcrux ve ince OHTTP katmanı (önerilen) · `ohttp` crate'i olduğu gibi · klasik
  OHTTP + hibrit TLS, sınır olarak yaz.
- **Karar: hpke-rs + libcrux** (`hpke-rs`, `hpke-rs-crypto`, `hpke-rs-libcrux` 0.8.x, özellik
  `draft-ietf-hpke-pq`). RFC 9458 çerçevesi (başlık, `info`, yanıt anahtarı) ince bir katman olarak yazılır;
  yalnızca kütüphanenin HPKE, HKDF ve AEAD çağrılarını kullanır, yeni ilkel (primitive) yok. İkili HTTP için
  `bhttp` 0.8.0 (kriptografi yok). Doğrulama: RFC 9458 Ek A test vektörü ve yalnızca testte kullanılan `ohttp`
  0.8.0 ile çapraz test (X-Wing'in iki bağımsız uygulaması: libcrux ve RustCrypto; ML-DSA'daki iki uygulama
  kuralının eşi).
- **Gerekçe:** projedeki `libcrux-ml-dsa` ile aynı aile; ML-KEM biçimsel doğrulanmış; AES-256-GCM ve saf ML-KEM
  var; saf Rust olduğu için seçmen uygulamasında (WASM) da çalışır.

### KEM — soru (2026-12-12)
- **Bağlam:** aktarıcıyı işleten taraf IP'yi ve şifreli içeriği görür; TLS'i kendisi sonlandırdığı için onunla
  içerik (C_e, N_e, oy) arasında tek kilit OHTTP'nin KEM'idir. "Şimdi kaydet, sonra çöz" (store now, decrypt
  later) saldırısı IP ↔ oy bağını, yani oy gizliliğini açar.
- **Kurumlar (birincil kaynak):** BSI TR-02102-1 (2026-01, 23.01.2026) kuantum sonrası anahtar değişiminin
  hibrit kullanılmasını önerir (yan kanal ve uygulama güvenliği henüz yeterince incelenmedi); ML-KEM-768 ve
  ML-KEM-1024. UK NCSC (son güncelleme 2026-04) hibriti geçici önlem sayar, ML-KEM-768 önerir. NSA CNSA 2.0 ve
  ANSSI'nin birincil belgelerine erişilemedi.
- **Seçenekler:** X-Wing, ML-KEM ayarla (önerilen) · saf ML-KEM-768, X-Wing ayarla · yalnızca saf ML-KEM.
- **Karar: varsayılan X-Wing (0x647a)**, KDF HKDF-SHA256, AEAD AES-256-GCM. `OHTTP_GATEWAY_KEM=mlkem768` ile
  saf ML-KEM-768 (0x0041). Yayımlanan yapılandırmada aynı anda tek KEM bulunur; "KEM değiştirilebilir" kabulü
  bu geçişle test edilir.
- **Kural istisnası:** X-Wing'in X25519 bileşeni hibrit KEM'in klasik parçasıdır; tek başına güvenilmez
  (X-Wing en az ML-KEM-768 kadar güvenlidir). Faz 4'teki TLS X25519MLKEM768 ile aynı ilke. `CLAUDE.md`'nin
  kriptografi istisnalarına eklendi.
- **ML-KEM-1024 seçilmedi:** sistemin en zayıf halkası STARK sağlamlığı (101,5 bit) ve hash çakışması
  (123,6 bit); ML-KEM-768 (kategori 3) bunların üstünde.

### Ağ geçidi ve kimliksiz uçlar — soru (2026-12-12)
- **Seçenekler:** ayrı süreç + adres listesi (önerilen) · ağ geçidi hedeflerin içinde (`POST /v1/ohttp`,
  e-Devlet'in kendi anahtarı) · ayrı süreç + hedeflerde iç dinleyici.
- **Karar: ayrı süreç + adres listesi.** `services/relay-mock` iki ikili sunar: aktarıcı (`relay-mock`) ve ağ
  geçidi (`ohttp-gateway`, tek anahtar, admin imzalı). Ağ geçidi yalnızca izin listesindeki hedef yolları
  iletir. Geliştirme dışı profillerde hedefler seçmen POST'larını (izin, taahhüt, oy, durum) yalnızca ağ
  geçidinin adresinden, ağ geçidi de yalnızca aktarıcının adresinden kabul eder. GET uçları ve admin uçları
  doğrudan erişime açık kalır.

### Ağ geçidi anahtar yapılandırması — soru (2026-12-12)
- **Seçenekler:** ayrı imzalı ileti (önerilen) · bildirgeye (manifest) ekle · ileti + bildirgede parmak izi.
- **Karar: ayrı imzalı ileti.** `core::statement::OhttpKeys` (RFC 9458 `application/ohttp-keys` baytları +
  geçerlilik bitişi), admin ML-DSA ile imzalı. Ağ geçidi ve aktarıcı `GET /v1/ohttp-keys` ile sunar; istemci
  admin anahtarıyla doğrular (Faz 9'da gömülü). Oylamalardan bağımsızdır; anahtar değişince yeni bildirge
  gerekmez. Parmak izi admin panelinde (Faz 10).

### Dolgu, hız sınırı, zamanlama — soru (2026-12-12)
- **Dolgu (padding):** kullanıcı seçenek yerine boyutları verdi: seçmen ispatları 200 KB'ın altında, özyinelemeli
  birleşik ispat 300 KB'ın üstünde. Plan (onaylandı):
  - İstekler tek sabit boyutta, **320 KiB** (200 KB ispat base64'te ~267 KB + izin ~4,6 KB ≈ 272 KB). Daha
    büyük istek bir sonraki 320 KiB katına dolgulanır.
  - API yanıtları tek boyutta, **16 KiB**. Faz 11'de aktarıcı üzerinden tek oy ispatı çekmek ayrı bir "büyük
    yanıt" sınıfı olur (320 KiB).
  - Birleşik ispat (361 KB) ve grup ispatları (429 KB) aktarıcıdan geçmez: herkes için aynı açık baytlardır.
  - Dolgu ikili HTTP mesajının sonunda sıfırlar olarak, şifrelemenin içindedir (RFC 9292 §3.8); aktarıcı
    yalnızca toplam boyutu görür ve geçerli boyut dışındaki istekleri reddeder.
- **Hız sınırı** (aktarıcıda IP başına (önerilen) · hedefler değişmesin · daha sıkı aktarıcı) → **aktarıcıda
  IP başına 20 anlık, dakikada 60.** Hedeflerde ağ geçidi adresi için toplam tavan 600/6.000, doğrudan
  adreslere 20/60; bekleyen satır sınırları (2.048, 4) değişmez. Kullanıcı ekledi: 1.024 gerçek seçmen
  bulunamaz; mock oylamalar tek makineden otomatik yapılır, sınırlar bununla gözden geçirilir → dev profilinde
  aktarıcı için yerel adres muafiyeti ve tek makinede yük ölçümü.
- **Zamanlama** (istemcide rastgele bekleme (önerilen) · ek olarak aktarıcıda gecikme) → **istemcide rastgele
  bekleme**, ayarlanabilir. Kullanıcı ekledi: makine güçlü değil ve mock oylama otomatik; bekleme CPU harcamaz,
  devtool ve testlerde düşük ya da sıfır tutulur. Aktarıcının girişini ve çıkışını birlikte izleyen küresel
  gözlemci ve aktarıcı ile ağ geçidinin işbirliği bilinen sınırdır.

### Teknik kararlar
- **`crates/ohttp` (`zkv-ohttp`):** RFC 9458 çerçevesi; her kriptografik işlem `hpke-rs` (+ libcrux)
  çağrısıdır. Modüller: anahtar yapılandırması (`config`), istemci (`client`), ağ geçidi (`gateway`), yanıt
  anahtarı (`response`: `Export("message/bhttp response", max(Nn, Nk))`, `salt = enc ‖ response_nonce`,
  HKDF Extract/Expand, AEAD), dolgu (`padding`), bekleme (`delay`). wasm32'ye derlenir (`make wasm`,
  `make wasm-test`).
  - Gerçek derlemede yalnızca X-Wing, ML-KEM-768, HKDF-SHA256 ve AES-256-GCM vardır. X25519 KEM'i,
    AES-128-GCM ve ChaCha20-Poly1305 yalnızca test derlemesindedir (`#[cfg(test)]`): RFC 9458 örneği bunları
    kullanır, `ohttp` crate'i X-Wing'i yalnızca AES-128-GCM ile eşler. Bu yüzden testler planlanan
    `crates/ohttp/tests/` yerine crate'in içinde (`src/tests/`).
  - **RFC 9458 Ek A:** ağ geçidi tarafı bayt bayt (isteğin çözülmesi, dışa aktarılan sır, yanıt anahtarı ve
    nonce'u, şifreli yanıt). İstemci tarafında `hpke-rs` geçici anahtarı (ephemeral key) rastgelelikten
    türettiği için RFC'nin verdiği gizli anahtar enjekte edilemez; istemci `info` dizisiyle ve çapraz testle
    denetlenir.
  - **Çapraz test:** aynı tohumdan `DeriveKeyPair` iki uygulamada aynı X-Wing açık anahtarını verir;
    `ohttp` 0.8.0 istemcisi bizim ağ geçidimize, bizim istemcimiz onun ağ geçidine bağlanır.
- **Anahtar:** `OHTTP_GATEWAY_KEY_FILE`'daki 32 baytlık tohumdan seçilen KEM için HPKE `DeriveKeyPair`;
  anahtar kimliği (key id) X-Wing için 1, ML-KEM-768 için 2. Aynı tohum iki KEM'de bağımsız anahtar verir
  (türetme KEM kimliğiyle etiketli); KEM değişimi yeni sır dosyası istemez, `make keys-dev` değişmedi. Eski
  KEM'in yapılandırmasıyla gelen istek "bilinmeyen anahtar" ile reddedilir; aktarıcı bunu 400 olarak
  iletir, cihaz yapılandırmayı yeniden çeker.
- **Boyutlar:** istek X-Wing ile 328.823 B, ML-KEM-768 ile 328.791 B (7 başlık + `enc` + 320 KiB + 16
  etiket); yanıt 16.432 B (32 yanıt nonce'u + 16 KiB + 16). Dolgu bilinen uzunluklu (known-length) ikili HTTP
  mesajının sonuna sıfır olarak eklenir (`bhttp` kendisi dolgu yapmaz); çözerken dolgu baytlarının hepsinin
  sıfır olduğu denetlenir. Bir istek en çok 4 kova (1,25 MiB, servislerin 1 MiB gövde sınırının üstü), yanıt
  en çok 32 kova (512 KiB).
- **`OhttpKeys`:** `key_configs` JSON'da küçük harfli hex, en çok 8 KiB; `not_after` Unix saniye.
  `zkv_api::ohttp::verify_ohttp_keys`: admin imzası, süre, tam olarak bir anahtar ve izinli takım; yeni
  `ClientCheckError::Expired`. `zkv-ohttp` `zkv-api`'nin olağan bağımlılığıdır (wasm32'ye de derlenir).
  - Ağ geçidi açılışta yapılandırmayı cihaz gibi denetler ve kendi anahtarıyla karşılaştırır; uymazsa açılmaz.
  - Dev'de `OHTTP_KEYS_SIGNED_PATH` boşsa ağ geçidi yapılandırmayı açılışta geliştirme admin seed'iyle
    bellekte imzalar (30 gün geçerli, dosya yazılmaz). Dev dışında dosya zorunludur.
    `ohttp-gateway print-key-config` imzalanacak baytları (hex) ve SHA-256 parmak izini yazar; imzalayan araç
    Faz 10'da.
- **Aktarıcı (`relay-mock`):** gateway'e giden istek sabit başlıklarla yeniden kurulur (`Host`,
  `Connection`, `Content-Type`, `Content-Length`); cihazın hiçbir başlığı iletilmez, `Forwarded` ya da
  `Via` eklenmez. Gövde sınırı en büyük geçerli istek; istek ve yanıt uzunlukları geçerli boyutlar dışındaysa
  reddedilir. Aynı anda en çok 64 istek (fazlası 503), üst akış süre sınırı 30 s. Log yok, yalnızca sayaçlar.
  TLS oturum devamı kapalı, her bağlantıda tek istek.
  - Yeni dinleyici türü `Listener::Oblivious`: kimliksiz dinleyicinin kuralları, ama POST yalnızca
    `message/ohttp-req`. Tarayıcı kökenleri `RELAY_ALLOWED_ORIGINS` (CORS).
- **Ağ geçidi (`ohttp-gateway`):** iç istek yalnızca POST, `https`, hedef `voting` ya da `edevlet`, tam yol
  listesi ve tek başlık `content-type: application/json` ise iletilir. Şifre çözüldükten sonraki her sonuç
  (hedefin yanıtı ya da ağ geçidinin hatası) dolgulanıp şifrelenir: aktarıcı kabul ile reddi ayırt edemez.
  Şifre çözülemezse düz 400 (RFC 9458 §5.2). Hedefin `Retry-After` başlığı iç yanıta taşınmaz.
- **Hedefler (`crates/net/src/http/peers.rs`, `VoterAccess`):** adres listesi yalnızca tam IP kabul eder (ad
  ya da aralık yok; IPv4-eşlemeli IPv6 IPv4'e eşlenir). Dev dışında liste boşsa servis açılmaz.
  - Oylama sunucusu: dört seçmen ucu ağ geçidi kuralı altında; yönetimin POST'ları (bildirge, oylama kökü)
    doğrudan gelir ve adres başına sıkı sınırdadır; GET uçları sınırsız.
  - e-Devlet: yalnızca `POST /v1/permits` ağ geçidi kuralı altında; bu uçta Faz 6'ya kadar adres sınırı yoktu.
  - `VOTING_RATE_*` anlamı değişti: artık doğrudan adreslerin sınırı, 600/6.000 → 20/60. Ağ geçidinin tavanı
    yeni `VOTING_GATEWAY_RATE_*` ve `EDEVLET_GATEWAY_RATE_*` (600/6.000). Dev'de ağ geçidi 127.0.0.1 olduğu
    için aynı makinedeki araçlar da tavana tabidir.
- **Dev muafiyeti:** `.env.example`'da `RELAY_RATE_EXEMPT_ADDRS=127.0.0.1,::1` (tek makinede mock oylama);
  dev dışında doluysa aktarıcı açılmaz; `.env.ci`'de boş (`APP_ENV=ci` dev değildir).
- **Yeni ayarlar:** `OHTTP_GATEWAY_PORT=8085`, `RELAY_*`, `OHTTP_*`, `VOTING_SERVER_URL` (+CA),
  `*_GATEWAY_ADDRS`, `*_GATEWAY_RATE_*`, `EDEVLET_RATE_*`. Servisler arası istemciye `POST` eklendi
  (`Client::post`, yanıtın içerik türüyle).
- **Bağımlılıklar:** `hpke-rs 0.8.2`, `hpke-rs-crypto 0.8.1`, `hpke-rs-libcrux 0.8.2` (MPL-2.0), `bhttp
  0.8.0`; yalnızca test: `ohttp 0.8.0`. Lisanslar `cargo deny` ile denetlenir.
- **Uçtan uca:** `services/voting-server/tests/gateway.rs` gerçek ispatlarla taahhüt ve oyu aktarıcı ve ağ
  geçidi üzerinden gönderir, fişi doğrular. e-Devlet'in izin ucu aynı iletme kodundan geçer; aktarıcı
  testlerinde saplama hedefle, adres kuralı e-Devlet testinde sınanır. Gerçek izin ispatıyla aktarıcı
  üzerinden mock oylama Faz 8'de devtool ile yapılır.

- **Yük ölçümü (tek makine):** 1.024 seçmen × 5 istek, aktarıcı ve ağ geçidi üzerinden saplama hedeflere:
  16 eşzamanlı seçmenle 4,6 s, tepe bellek 73 MiB; hata yok (docs/METRICS.md). Dev muafiyeti olmadan tek
  adres 20/60 sınırına takılır. OHTTP yolu darboğaz değildir; sınırlar Faz 8'de gerçek ispatlarla yeniden
  gözden geçirilir.

### Bilinen sınırlar
- Aktarıcı ile ağ geçidi işbirliği yaparsa IP ile içerik birleşir; burada ikisini tek işletmeci çalıştırır
  (mock). Gerçek kurulumda iki bağımsız işletmeci gerekir.
- Aktarıcının girişini ve ağ geçidinin çıkışını birlikte izleyen küresel gözlemci zamanlamayla eşleştirme
  yapabilir; istemcinin rastgele beklemesi bunu yalnızca bulanıklaştırır.
- X-Wing ve `draft-ietf-hpke-pq` taslaktır; kod noktaları değişirse yapılandırma `mlkem768`'e alınabilir ya
  da kütüphane güncellenir.
- Aktarıcının IP başına sınırı, aynı IP'yi paylaşan seçmenleri (CGNAT, kurum ağı) birlikte sınırlar.

## Faz 7 — 2026-12-12

### Sürümler ve kaynaklar — soru (2026-12-12)
- **Foundry ve solc** (1.10.1 + 0.8.39 (önerilen) · 1.8.6 + 0.8.30, kaynak repoyla aynı · 1.10.1 + 0.9.0,
  dört günlük kırıcı sürüm) → **Foundry 1.10.1 + solc 0.8.39**, `evm_version = "osaka"`, forge-std v1.18.0
  (git alt modülü, commit ile sabit). Foundry `scripts/tool-versions`'ta SHA-256 ile sabit;
  `scripts/install-tools foundry` ve CI aynı arşivi denetleyerek kurar. Lisanslar: Foundry ve forge-std
  MIT/Apache-2.0; solc GPL-3.0 ama yalnızca derleme aracıdır, çıktıya geçmez.
- **alloy 2.8.0** (MIT/Apache-2.0). Kaynak `proof-store` 2.6.1 ve `full` özelliğini kullanıyordu; burada en az
  özellik: `std`, `essentials`, `reqwest`, `reqwest-rustls-tls`; zincir crate'inde ayrıca `node-bindings`
  (Anvil). `ws` açılmaz: `webpki-roots` (CDLA-Permissive-2.0, izin listesinde değil) yalnızca oradan gelir. TLS
  rustls + aws-lc-rs, kök sertifikalar işletim sisteminden (`rustls-platform-verifier`); Linux derleme
  ağacında `ring`, OpenSSL ve native-tls yok. alloy'un secp256k1 ve Keccak'ı Ethereum hesap istisnası
  kapsamındadır; bizim verimiz SHA-256 ile özetlenir.
- **Kaynak sözleşmeler** (`eth-data-storage-cost@5755c00`, MIT, aynı yazar): `SSTORE2Store` ve `ProofRegistry`
  aşağıdaki kararlara göre uyarlandı. Ölçüm sözleşmeleri (`CalldataStore`, `EventLogStore`, `SlotStore`,
  `BlobAnchor`) alınmadı. `NullifierRegistry` yenidir.
- **Kapsam** (kütüphane + CLI (önerilen) · iş kuyruğu tüketicisi de · yalnızca kütüphane) → **kütüphane +
  CLI**: `crates/chain` ve `aggregator chain write|read|preview`. `chain_write` kuyruk döngüsü Faz 8'de aynı
  kodu çağırır.

### S7.1 Sepolia RPC — soru (2026-12-12)
- **Seçenekler:** herkese açık RPC (önerilen) · sağlayıcı anahtarı (Alchemy/Infura URL'si `.env`'de).
- **Karar: herkese açık RPC.** `SEPOLIA_RPC_URL` boşsa anahtarsız, sabit bir uç kullanılır:
  `https://ethereum-sepolia-rpc.publicnode.com` (hız sınırlı). `.env`'e bir sağlayıcı URL'si girilirse o
  kullanılır; URL sır sayılır, hata metinlerinden silinir.

### Ethereum'un fiyatlandırma değişikliği ve yerel kurallar — soru (2026-12-12)
- **Bulgu:** Sepolia 2026-10-06'dan beri Glamsterdam (yürütme katmanı: Amsterdam) kurallarında; ana ağ Osaka'da,
  Glamsterdam tarihi yok (ethereum.org, sayfa güncellemesi 2026-12-02). EIP-8037 durum oluşturmayı sabit bir
  durum baytı maliyetiyle (CPSB = 1.530 gas) yeniden fiyatlar: kod yazma bayt başına 200 → 1.530 gas, yeni
  depolama yuvası 20.000 → 97.920, yeni hesap/CREATE → 183.600. Bu "durum gas'ı" (state gas) ayrı sayılır;
  EIP-7825'in 2^24 tavanı yalnızca yürütme gas'ına uygulanır (işlem gas sınırı 2^32 − 1'e kadar). EIP-8038
  durum erişimini pahalılaştırır; meta EIP-8007. EIP-7954 sözleşme kod sınırını 24.576'dan 65.536 bayta
  çıkarır. Kaynaklar: eips.ethereum.org/EIPS/eip-8037, eip-8007, eip-7954, eip-7825;
  ethereum.org/roadmap/glamsterdam (2026-12-12'de okundu).
- **Seçenekler:** Osaka + Amsterdam ölçümü (önerilen) · Amsterdam varsayılan · bugünkü gibi
  (`--hardfork prague --enable-tx-gas-limit`). Kullanıcı konuya aşina olmadığını söyledi; açıklamadan sonra
  karar verdi.
- **Karar: Osaka varsayılan, Amsterdam da ölçülür.** `make dev` ve testler `ANVIL_HARDFORK=osaka` ile; ölçüm
  örneği ve paket testi Amsterdam'ı da çalıştırır. Kullanıcı ekledi: fiyatlandırma değişikliği kaynaklarıyla
  belgelenir ve metriklerde yer alır → `docs/METRICS.md`, "Faz 7 ölçümleri" (iki sütun ve açıklama). Ana ağ
  Glamsterdam'a geçince varsayılan tek satırla değişir; yazıcı kuralı zincir kimliğinden seçer (Sepolia →
  Amsterdam, ana ağ → Osaka).

### Erişim modeli — soru (2026-12-12)
- **Bağlam:** kaynak repodaki `ProofRegistry` her oylama için ilk yazana aitti. Oylama kimliği bildirgede
  açık olduğu için biri kurumdan önce kayıt açıp sonucun yazılmasını kalıcı olarak engelleyebilirdi (DoS).
- **Seçenekler:** yazarın kendi alanı (önerilen) · yalnızca sahibin izin verdiği yazarlar · ilk yazan.
- **Karar: yazarın kendi alanı.** Bütün kayıtlar `(msg.sender, electionId)` altında; izin yok ama herkes
  yalnızca kendi alanına yazar. Sahip anahtarı ya da yönetim işlevi yok. Doğrulayıcı yalnızca imzalı
  bildirgedeki `institution_address`'in kayıtlarını, bildirgedeki sözleşmelerde okur.

### Zincir paketi — soru (2026-12-12)
- **Seçenekler:** postcard, SHA-256, bytes28 (önerilen) · aynısı zstd ile (STARK ispatları kötü sıkışır) ·
  Keccak-256 ve bytes32 (Keccak proje hash listesinde yok).
- **Karar: postcard, SHA-256, bytes28.** `core::ChainPacket` = sürüm baytı (1), admin'in ML-DSA ile
  imzaladığı `ElectionResult`, grup derinliği, grup sayısı, birleşik ispatın açık ifadesi (u32'ler) ve ispat
  baytları; kanonik postcard, sıkıştırma yok. `ProofRegistry` paketin SHA-256'sını ve uzunluğunu tutar;
  oylama kimliği zincirde olduğu gibi 28 bayttır. Grup derinliği, doğrulayıcının birleştirme düzenini kayıttan
  kurabilmesi için eklendi.

### Olaylar — soru (2026-12-12)
- **Seçenekler:** önerilen olaylar · olayda yalnızca özet (doğrulayıcı işlem gövdelerini indirmek zorunda) ·
  daha az indeks (süzme istemcide).
- **Karar: önerilen olaylar**, `writer` ve `electionId` her olayda indeksli:
  `PointerCreated(writer, electionId, index, pointer)`,
  `Registered(writer, electionId, packetSha256, length, chunks)`,
  `NullifierBatch(writer, electionId, firstIndex, bytes32[] nullifiers)`,
  `NullifiersClosed(writer, electionId, count, sha256Chain)`. N_e listesi `eth_getLogs` ile indirilir;
  zincirdeki sayı ve SHA-256 zinciri olayların eksiksiz olduğunu denetletir.

### Bütçe ve gas tavanı — soru (2026-12-12)
- **Seçenekler:** `.env` tavanları + ana ağ onayı (önerilen) · her ağda `--budget` zorunlu · Sepolia'da
  yalnızca fiyat tavanı.
- **Karar: `.env` tavanları + ana ağ onayı.**
  - anvil ve anvil-fork: sınır yalnızca bayraklardan; soru yok.
  - sepolia: `SEPOLIA_BUDGET_ETH=0.1`, `SEPOLIA_MAX_GAS_GWEI=10`; bayraklar yalnızca düşürür; `--yes` yoksa
    terminalde "yes" yazılmasını ister. Faz 14'te ölçümle ayarlanır.
  - mainnet: `MAINNET_BUDGET_ETH=0` ve `MAINNET_MAX_GAS_GWEI=0` (kapalı). Her komutta `--budget` ve
    `--max-gas-price` zorunlu, ikisi de `.env` tavanını aşamaz; terminal gerekir ve "mainnet" yazılarak
    onaylanır; `--yes` sayılmaz.
  - Her yazımdan önce bütün işlemlerin tahmini gas'ı × güncel fiyat, %20 payla bütçeyle karşılaştırılır;
    aşan iş hiç başlamaz. Her işlemden önce güncel fiyat tavanla, harcanan + bu işlem bütçeyle yeniden
    denetlenir. Yarıda kesilen yazım bir sonraki çalıştırmada kaldığı yerden sürer.

### S7.2 N_e kaydı — soru (2026-12-12)
- **Ölçüm** (Anvil, 1.024 N_e; Osaka / Amsterdam): toplu 1,69 M / 2,15 M gas; tek tek yuva 24,4 M / 114,9 M;
  yalnızca olay (denetimsiz alt sınır) 1,33 M / 2,12 M. Tablo: `docs/METRICS.md`.
- **Seçenekler:** toplu kök + olay (önerilen) · tek tek yuva.
- **Karar: toplu kök + olay** (`NULLIFIER_MODE=batch`, varsayılan). Partiler kesin artan sırada (bytes32
  sırası = uint256 sırası), böylece aynı N_e iki kez giremez; zincirde sayı, son değer ve SHA-256 zinciri
  `acc_i = SHA-256(acc_{i−1} ‖ N_i)` (`acc_0 = 0`) tutulur; `close(count)` listeyi kapatır. Sözleşme
  `slots` modunu da taşır (`isRecorded` ile tek tek sorulabilir); bir oylama için mod ilk yazımda sabitlenir.
  Bedeli: zincirdeki başka bir sözleşme tek bir N_e'yi soramaz.

### Ana ağ imzası — soru (2026-12-12)
- **Bağlam:** ana ağda ham özel anahtar yok, yalnızca keystore ya da Ledger. Rust içinde keystore çözmek
  onaylı listede olmayan kriptografi gerektirir (`eth-keystore` 0.5.0: scrypt, AES-128-CTR; eski bağımlılıklar,
  ikinci bir k256); Ledger LGPL `libusb`'ye dayanır.
- **Seçenekler:** Foundry `cast` ile (önerilen) · alloy keystore · şimdilik yok, Faz 15'te.
- **Karar: Foundry `cast` ile.** Rust işlemi hazırlar; `cast mktx` keystore (`ETH_KEYSTORE`, ortamla) ya da
  `--ledger` ile imzalar; parola terminalden ya da `ETH_PASSWORD`'ün gösterdiği dosyadan okunur; Rust ham
  işlemi `eth_sendRawTransaction` ile gönderir. Çağrı verisi argümandır (en çok 120.000 onaltılık karakter;
  sır değildir). Zincir kimliği her şeyden, parola sorulmadan da önce denetlenir.

### Lisans denetimi ve RUSTSEC-2026-0387 — soru (2026-12-12)
- **Lisans bulgusu:** `cargo-deny`, hedef verilmeyince bütün platformların bağımlılıklarını sayar ve
  `rustls-platform-verifier`'ın yalnızca wasm32 için bağımlılığı `webpki-root-certs`'i (CDLA-Permissive-2.0)
  reddetti. `reqwest` o crate'i wasm32-unknown-unknown'da hiç kullanmaz; yerel hedeflerde de
  `webpki-root-certs` derlenmez (`cargo tree --target` ile her hedefte denetlendi).
- **Karar (ucuz, kayıt için):** izin listesi değişmez. `deny.toml` yerel hedefleri (Linux, macOS, Windows;
  x86-64 ve arm64) listeler; seçmenin wasm32-unknown-unknown derlemesi ayrı bir geçişte denetlenir (`make deny`,
  CI). Tek listede ikisi birlikte olursa `cargo-deny` hedefe özgü bir kenarı herhangi bir hedef uyduğunda
  sayar ve aynı yanlış alarm döner.
- **Güvenlik bulgusu:** RUSTSEC-2026-0387, `crypto-bigint` 0.5.5'te sabit zamanlı (constant-time) olması
  gereken işlemlerde (çıkarma, sıfır sayma, bölme, Montgomery çarpımı) zamanlama sızıntısı (timing side
  channel). Paket yalnızca alloy'un secp256k1 zincirinden gelir (`alloy-signer` → `elliptic-curve` 0.13). 0.5
  serisinin düzeltmesi yok (yalnızca ≥ 0.7.6); alloy'un k256 0.14'e geçen sürümü yok. Süreçte bu koddan geçen
  tek gizli anahtar Sepolia test anahtarıdır (yüklenirken bir kez); Anvil anahtarları açık; ana ağ anahtarı
  sürece girmez (`cast` ya da Ledger). Sömürü aynı makinede ölçüm yapabilen bir saldırgan gerektirir.
- **Seçenekler:** gerekçeli istisna (önerilen) · istisna + Sepolia da `cast` ile · PR'ı beklet.
- **Karar: gerekçeli istisna.** `deny.toml`'da yalnızca bu kimlik için `ignore`, gerekçesiyle. alloy
  `crypto-bigint` ≥ 0.7.6'ya geçince kaldırılır. Ana ağda Ledger, imzayı bilgisayar dışında tuttuğu için
  tercih edilir.

### Teknik kararlar
- **Sözleşmeler** (`contracts/`, solc 0.8.39, `MIT OR Apache-2.0`): `SSTORE2Store` (parça başına bir işaretçi
  sözleşmesi, kod = `0x00 ‖ parça`, en çok 24.575 B), `ProofRegistry` (tek yazımlık kayıt; işaretçilerin kod
  uzunlukları `totalLength`'e eşit olmalı; SHA-256'yı okuyucu denetler), `NullifierRegistry` (iki mod,
  kapanış). Arayüzler `src/interfaces/I*.sol`; Rust bağlamaları bunlardan `sol!` ile üretilir, `cargo build`
  Foundry istemez. Foundry testleri birim + fuzz (24 test).
- **Parçalar ve işlemler:** parça 24.575 B (EIP-170 sınırı eksi STOP baytı; Amsterdam'ın 64 KiB sınırında da
  aynı kalır, okuyucu parça boyutundan bağımsızdır). İşlem başına Osaka'da 2 parça, Amsterdam'da 1. Gas
  sınırı = tahmin × 1,2; Osaka'da 2^24 ile sınırlanır, tahmini tavanı aşan işlem gönderilmez. N_e işlem
  başına toplu modda 4.096, yuva modunda 256.
- **Anvil blok gas sınırı 60 M** (`make dev`, testler, ölçüm): Anvil'in varsayılan 30 M'u Amsterdam'da tek
  parçalık işlemi (~38,2 M) almaz; 60 M bugünkü ana ağ ve Sepolia sınırıdır.
- **Sürdürme ve tekrar:** yazıcı önce plan çıkarır. Paket kaydı aynı SHA-256 ve uzunlukla varsa iş yoktur;
  başka bir paket varsa hata verir. Yazılmış parçalar `PointerCreated` olaylarından bulunur ve her
  işaretçinin kodu parçayla bayt bayt karşılaştırılır. N_e'de zincirdeki önek (sayı, son değer, SHA-256
  zinciri) yerel listeyle uyuşmalıdır; kapalı liste tam sayıyı ister. Yazımdan sonra her şey zincirden geri
  okunup karşılaştırılır.
- **Adresler:** `forge script` (`make deploy-contracts`) adresleri ve dağıtım bloğunu
  `contracts/deployments/<chain_id>.json`'a yazar; olay aramaları o bloktan başlar (10.000 blokluk
  pencereler). `31337.json` git dışında, `11155111.json` izlenir; `.env`'deki `*_ADDRESS` anahtarları
  isteğe bağlı üstüne yazmadır. Bildirgedeki sözleşme adları sabit: `nullifier-registry`, `proof-registry`,
  `sstore2-store`.
- **`aggregator chain write`** önce klasörün tutarlılığını denetler: bildirge ve sonuç bildirgenin admin
  anahtarıyla imzalı, sonuç aynı oylamayı adlandırıyor, `final.json` `election.json`'ın ifadesi; bildirgedeki
  zincir kimliği, sözleşme adresleri ve kurum adresi ağın, dağıtımın ve imzalayanınkiyle aynı. Sonra bütün
  plan bütçeye sığmadan ilk işlem gitmez. `read` paketi kayıttan okuyup denetler ve dosyaya yazar.
- **Sırlar komut satırına girmez:** `forge`'a RPC URL'si `rpc_endpoints` takma adı ve ortam değişkeniyle,
  `cast`'e keystore ve parola dosyası ortamla verilir. Anvil'in fork URL'si için ortam değişkeni olmadığından
  `anvil-fork` önizlemesi kaynağı 127.0.0.1'deki küçük bir JSON-RPC ileticisinin (forwarder) arkasına koyar;
  Anvil yalnızca o yerel adresi görür. RPC hata metinlerinden URL, yolu, sorgu değerleri, kullanıcı adı ve
  parola silinir. Etherscan anahtarı yalnızca ortamdan okunur, URL'si hata metnine yazılmaz.
- **`anvil-fork` önizlemesi** (`aggregator chain preview`): kaynak ağın bir blok kopyasında sözleşmeleri
  (yoksa) kurar, aynı yazımı Anvil'in açık anahtarıyla yapar ve gas'ı raporlar; kaynağa hiçbir işlem gitmez
  (testte denetlenir). Etherscan anahtarı varsa USD karşılığı da yazılır. Sepolia RPC'siyle çalıştırmak
  ayrıca sorulur.
- **CI:** yeni `foundry` işi: forge-std alt modülü, Foundry'nin SHA-256 denetimli kurulumu, `forge fmt
  --check`, `forge build`, `forge test --json` (özet tablosu), `make test-chain` (10 Anvil testi, yalnızca
  Anvil'in açık test anahtarları).
- **İlk `forge script`** kullanıcı onayıyla yerel Anvil'de çalıştırıldı (2026-12-12): üç sözleşme kuruldu,
  `deployments/31337.json` doğru yazıldı. Sepolia'ya dağıtım Faz 14'te, ayrıca sorularak.

### Disk — bulgu (2026-12-13)
- **Ne oldu:** son `make ci-local` diskin dolmasıyla yarıda kaldı (686 GB'lık bölümde 1,3 GB boş; derleyici
  "No space left on device", bağlayıcı Bus error). Kodda hata yoktu; commit'ler önceden yapılmıştı.
- **Neden:** `target/` 221 GB'a ulaşmıştı; 196 GB'ı `target/debug/build`, aynı paketlerin 4.285 ayrı derleme
  kopyası (`circuits` 240 kopya, 70 GB). Cargo her bağımlılık ve özellik (feature) bileşimi için ayrı bir
  kopya derler, eskileri silmez. Fazlar boyunca biriktiler: Faz 1–3 ~80 GB, Faz 5–6 ~80 GB, Faz 7 ~45 GB
  (alloy'un 271 bağımlılığı ortak bağımlılıkların özellik bileşimini değiştirip bütün çalışma alanını yeniden
  derletti; `-p`, `--workspace`, clippy, test ve örnek komutları ayrı kopyalar üretti). Bağımlılıklar
  `opt-level = 3` ve tam hata ayıklama bilgisiyle (debug info) derlendiği için her kopya büyüktü.
- **Karar:** kullanıcı `target/debug`'ı kendisi siler (`cargo clean --profile dev`; kuru çalıştırma
  (`--dry-run`) yalnızca o klasörü, 216,5 GiB gösterdi). Önlemler:
  - `[profile.dev] debug = "line-tables-only"`, bağımlılıklarda `debug = false`: kendi crate'lerimizde
    panik ve geri izlemede (backtrace) dosya:satır kalır, kopyalar küçülür.
  - `make disk-check`: `test-rust`, `clippy`, `test-db`, `test-chain`, `test-heavy` başlamadan önce
    `target/`'ın bulunduğu yerde `MIN_FREE_GB` (varsayılan 40) boş yer yoksa durur. CI'da atlanır.
  - `make clean-debug` (önce sor): yalnızca `target/debug`'ı siler, terminalde "clean" yazılmasını ister;
    yapay zekâ araçları için `.claude/settings.json`'da onaylı. Faz sonlarında önerilir, kullanıcı onaylar.

### Bilinen sınırlar
- Sepolia varsayılan bütçesi (0,1 ETH, 10 gwei) Amsterdam'daki paket için düşük fiyat varsayar: ~572 M gas,
  %20 payla ancak ~0,15 gwei'ye kadar sığar. Faz 14'te gerçek ücretlerle ayarlanır.
- Toplu modda zincirdeki başka bir sözleşme tek bir N_e'yi soramaz; liste olaylardan (ve Faz 8'de
  Arweave'den) okunur.
- Anvil'in Amsterdam kuralları Anvil'in uygulamasıdır; gerçek Sepolia ölçümü Faz 14'tedir.
- RUSTSEC-2026-0387 istisnası alloy güncellenene kadar sürer.

---

## Faz 8 — 2026-12-13

Arweave yazıcı (`services/arweave-writer`), birleştiricinin kuyruk döngüsü ve devtool. Sistem gerçek seçmenler
içindir; testler ve ölçümler devtool'un ürettiği sahte seçmenlerle (8, 64, 1.024) yapılır, çünkü bu boyutta
gerçek katılımcı bulunamıyor. Tek makinede çalışmak için gereken kolaylıklar (hız sınırı muafiyeti, kısa
bekleme, `TEST-` kimlikleri) yalnızca dev profilinde açıktır.

### Araştırma (2026-12-13)
- **Turbo SDK:** `@ardrive/turbo-sdk` 2.2.0 (Apache-2.0, npm'deki en yeni sürüm). Bağımlılık kapanışı 258 paket:
  228 MIT, 12 Apache-2.0, 7 ISC, 4 BSD-3-Clause, 1 BSD-2-Clause, 1 0BSD, 1 Unlicense ve lisans alanı boş 3 paket.
  GPL-3.0 yalnızca `arweave-stream-tx` (`@dha-team/arbundles` üzerinden), LGPL-3.0 yalnızca `rpc-websockets`
  (`@solana/web3.js` üzerinden); ikisine de yalnızca `services/arweave-writer`'dan ulaşılır (Bölüm 3.10 kuralı).
  Lisans alanı boş paketlerin kendi LICENSE dosyaları: `arweave-stream-tx` GPL-3.0 metni, `eyes` MIT metni,
  `text-encoding-utf-8` The Unlicense. Kaynak: `arweave-proof-storage-test@7aa3249`'un kilit dosyası ve kurulu
  paketleri.
- **zstd:** Node 24.21'in yerleşik `zlib.zstdCompressSync` / `zstdDecompressSync` işlevleri uyarısız çalışıyor;
  yazıcı için ek kütüphane gerekmez. Ancak kaynak repoda zstd-19 STARK ispatlarını yalnızca ~%5 küçültmüş
  (121,7 KB → 115,6 KB); özetler ve ML-DSA imzaları rastgele olduğu için sıkışmaz. Sıkıştırılan her şeyi
  doğrulayıcı da (Faz 11, tarayıcıdaki WASM dahil) açmak zorunda kalırdı.
- **ArLocal:** 1.1.66 npm'deki en yeni sürüm (2024-03). ANS-104 paketlerini (`Bundle-Format: binary`,
  `Bundle-Version: 2.0.0`) açıp içindeki öğeleri ayrı işlem olarak dizinliyor. İçindeki `arbundles` 0.6.23 imza
  türü 4'ü ("solana", Ed25519) tanıyor. `owner_address = base64url(SHA-256(owner))`, ar.io ağ geçitleriyle
  aynı. Paket açılırken öğelerin imzası doğrulanmıyor (aşağıda, bilinen sınırlar).
- **turbo-dev uçları** (docs.ar.io, "Testnet Sandbox" ve "Uploading & Credits", 2026-12-13'te okundu):
  yükleme `https://upload.services.ar-io.dev`, ödeme `https://payment.services.ar-io.dev`, okuma
  `https://ar-io.dev`. Veri Arweave ana ağına hiç yazılmaz ve ~3 gün sonra silinir. Ücretsiz katman öğe başına
  ≤5 MiB, cüzdan başına (ve /24 IP bloğu başına) ömür boyu 100 MiB. Solana devnet ile ödeme belirteci
  `solana`; imzalayıcı `HexSolanaSigner` (base58 gizli anahtar).
- **arweave-mainnet uçları:** yükleme `https://upload.ardrive.io` (kaynak repo), okuma `https://arweave.net`;
  ücretsiz katman öğe başına ≤105 KiB.

### Kaynak repodan alınanlar — teknik
- `src/lib/common.mjs` → `services/arweave-writer/src/format.mjs` (parçalama, index, SHA-256, doğrulamalı
  birleştirme), zstd çıkarıldı. `src/cli/upload.mjs` ve `src/cli/arlocal-test.mjs`'in yükleme ve ArLocal
  yolları, kaynaktaki yeniden deneme (retry) mantığı uyarlandı.
- `envfile.mjs` ve `licenses.mjs` Faz 0'da zaten alınmıştı (`scripts/lib/envfile.mjs`, `scripts/licenses.mjs`).
- `batch.mjs` alınmadı: her oy ispatı ayrı bir öğedir (Faz 2 kararı: `Proof-Id = N_e`) ve sıkıştırma yok.

### Etiketler ve Kind değerleri — soru (2026-12-13)
- **Seçenekler:** önerilen etiketler · daha az etiket (parça bilgisi yalnızca index'te) · Türkçe Kind değerleri.
  Kullanıcı konuya aşina olmadığını söyledi; sade anlatımla yeniden soruldu.
- **Karar: önerilen etiketler.** Her öğede `App-Name: zk-pqc-voting`, `Format: zk-pqc-voting-item/v1`,
  `Election-Id: <56 hex>`, `Kind`; oy ispatında ayrıca `Proof-Id: <N_e, 64 hex>`; parça ve index öğelerinde
  `Type: chunk|index`, `Chunk-Index`, `Chunk-Count`, `Sha256`. `Kind` değerleri İngilizce kebab-case:
  `manifest`, `eligibility-tree`, `voting-tree`, `ballot-proof`, `ballot-list`, `aggregate-proof`; Faz 10'da
  `preparation-end` eklendi.
- **Gizlilik:** hiçbir etiket zaman, sıra numarası ya da IP taşımaz. Oy ispatları kuyruğa **N_e sırasıyla**
  girer; Faz 5'te sıra numarası (`seq`) sırasıyla giriyorlardı, bu da yükleme sırasıyla oy verme sırasını
  Arweave'e sızdırırdı.
- **Yayıncı:** öğeler bildirgedeki `arweave.publisher` Solana anahtarıyla imzalanır (ANS-104 owner).
  Doğrulayıcı öğeleri bu adrese göre süzer. Owner yalnızca bir süzgeçtir: güven ML-DSA imzalarından (bildirge,
  kökler, sonuç) ve ispatlardan gelir.

### Öğe biçimi — soru (2026-12-13)
- **Seçenekler:** parça + index, zstd yok (önerilen) · kaynak biçim (zstd + parça + index) · tek öğe.
- **Karar: parça + index, zstd yok.** Her mantıksal öğenin kanonik baytları ≤100.000 B parçalara bölünür; her
  parça bir veri öğesidir (data item). Bir JSON index öğesi parça kimliklerini, her parçanın ve bütünün
  SHA-256'sını tutar. Biçim her profilde aynıdır, ana ağda ücretsiz katmana sığar, doğrulayıcıya zstd çözücü
  gerekmez. `Format` etiketi ileride sıkıştırma eklemeye izin verir.

### (N_e, oy) listesi — soru (2026-12-13)
- **Seçenekler:** kanonik postcard (önerilen) · sabit genişlikli ikili · JSON.
- **Karar: kanonik postcard**, `core::publication::BallotList { election_id, entries }`, N_e'ye göre kesin
  artan. Liste imzasızdır ve kendi kendini doğrular: doğrulayıcı fiş taahhüdünü (receipt commitment) listeden
  yeniden hesaplayıp admin imzalı sonuç ve birleşik ispatla (aggregate proof), N_e'leri zincirdeki SHA-256
  zinciriyle karşılaştırır. Seçmen kendi kaydını yerelde arar.

### Kuyruk işleri — soru (2026-12-13)
- **Seçenekler:** tek `aggregate` işi (önerilen) · grup başına iş (`prove_group`, `merge_groups`) · toplama
  yüklemeyle paralel.
- **Karar: tek `aggregate` işi.**
  - Göç `0003`: iş türleri `verify_commitment`, `verify_ballot`, `arweave_upload`, `aggregate`, `chain_write`.
    Hiç kullanılmamış `prove_group` ve `merge_groups` kalkar.
  - Kapanışta oy ispatları ve liste Arweave kuyruğuna girer. Her oy ispatı yüklenince oy `verified → stored`
    olur. Hepsi yüklenince zamanlayıcı `aggregate` işini koyar. Birleştirici sonuç klasörünü (`nullifiers.bin`
    dahil) ve imzasız sonucu yazar, oylar `grouped` olur. Durum sırası `pending → verified → stored → grouped
    → final` korunur ve sonuç imzalanmadan önce tam yeniden sayımın verisi Arweave'dedir.
  - Admin sonucu, Faz 5'in "imza yetkidir" deseniyle imzalar: `GET /v1/elections/{id}/result/draft` ve
    `POST /v1/elections/{id}/result`. Bu, `chain_write` işini koyar. İş, `aggregator chain write` ile aynı kodu
    çağırır, klasöre `result.bin`'i yazar ve birleşik ispat öğesini Arweave kuyruğuna koyar. Zincir ve Arweave
    bitince oylama `final` olur.
  - Yükleme işi yeni `arweave_items` satırına başvurur: baytları Rust hazırlar, Node yalnızca yükler.

### devtool çıktısı — soru (2026-12-13)
- **Seçenekler:** JSON özet + ekran (önerilen) · JSON + Markdown rapor · yalnızca ekran.
- **Karar: JSON özet + ekran, ek olarak indirilebilir rapor** (kullanıcı: 1.024 oy gibi büyük koşularda
  histogramlar, grafikler ve tablolarla genel değerler; önerilere açık).
  - Her koşunun klasörüne `summary.json`, `expected.json`, `timings.csv` ve tek dosyalık `report.html` yazılır.
  - `report.html` satır içi CSS ve SVG grafikler içerir; JS ve CDN yoktur, tarayıcıdan PDF'e basılabilir.
  - Raporda seçmen değeri (s, K, N_e, C_e, IP) bulunmaz.
  - Faz 12'nin raporları aynı `summary.json`'u okur.

### e2e ayarları — soru (2026-12-13)
- **Sorun:** CI'da yükleyici yalnızca `.env.ci`'yi açar ve orada `APP_ENV=ci` yazılıdır. `TEST-` hesap açma,
  aktarıcı muafiyeti ve geliştirme admin imzası ise yalnızca `APP_ENV=dev`'de çalışır. Yerelde de kullanıcının
  `.env`'i (ör. turbo-dev profili) e2e'yi etkilememeli.
- **Seçenekler:** ayrı `.env.e2e` (önerilen) · `.env.ci`'de `APP_ENV=dev`.
- **Karar: ayrı `.env.e2e`.**
  - Dosya yalnızca açık değerler içerir. Yükleyici onu `ZKV_CONFIG=e2e` ile seçer, yerelde de CI'da da.
  - `.env` hiç açılmaz, anvil/arlocal profil kilidi geçerlidir.
  - `.env.ci` `APP_ENV=ci` olarak kalır.
  - Dev dışı profillerde kolaylıkların kapalı olduğu ayrıca test edilir.

### S8.1 Turbo test servisi — soru (2026-12-13)
- **Seçenekler:** şimdilik hayır, Faz 14 (önerilen) · küçük duman testi · 8 seçmenli oylama.
- **Karar: bu fazda Claude turbo-dev'e yükleme yapmaz ve `make doctor` çalıştırmaz.**
  - turbo-dev kod yolu tam yazılır ve sahte bir Turbo sunucusuyla test edilir.
  - Kullanıcı ekledi: kendi Solana devnet anahtarıyla elle mock oylama yapabilmeli, böylece devnet
    belirteçlerini Claude harcamaz. Bunun için `make e2e-turbo-dev` var: önce tahmini öğe ve bayt sayısını,
    ücretsiz katmanı ve krediyi gösterir, terminalde "turbo-dev" yazılmasını ister. Yapay zekâ araçları için
    `.claude/settings.json`'da `deny` listesindedir.

### Lisanslar ve sürümler — soru (2026-12-13)
- **Seçenekler:** onay (önerilen) · Turbo SDK yerine yalnızca `@dha-team/arbundles` + düz HTTP.
- **Karar: onay.**
  - Turbo SDK 2.2.0 tam sürümle sabitlenir.
  - `scripts/licenses.mjs` OVERRIDES: `arweave-stream-tx` → GPL-3.0-only, `eyes` → MIT, `text-encoding-utf-8`
    → Unlicense.
  - ArLocal 1.1.66'da kalır.
  - `make keys-dev` ArLocal'daki yayıncı imzası için bir geliştirme Solana (Ed25519) seed'i üretir
    (`DEV_SOLANA_SEED_FILE`, yalnızca dev); gerçek `SOLANA_PRIVATE_KEY` testlerde hiç kullanılmaz.
  - Turbo SDK zinciri Faz 15'teki güvenlik gözden geçirmesine eklenir (Dependabot kararı).

### Teknik kararlar (2026-12-13)
- **Yayın türleri `crates/api/src/publication.rs`'te.** Plan `crates/core` diyordu; uygunluk ve oylama ağacı
  türleri ve denetimleri zaten `crates/api`'de olduğu için yayın öğeleri de oraya kondu (wasm32'ye derlenir).
- **`groups` tablosu kaldırıldı (göç 0003).** Birleştirme tek `aggregate` işidir; grup ve birleştirme ispatları
  doğrulayıcının okuduğu sonuç klasörüne yazılır. Tabloda hiç satır yoktu.
- **Bildirgenin Arweave profili ve yayıncısı `elections` satırına kopyalanır** (`arweave_profile`,
  `arweave_publisher`; göç 0003). Yazıcı bildirgeyi çözmez; bu sütunlarla başka profille ya da başka anahtarla
  yüklemeyi reddeder (`wrong_profile`, `wrong_publisher`). Başka anahtarla imzalanmış öğeleri okuyucular
  bulamazdı.
- **Tekrar yükleme kimlikle önlenir.** Veri öğeleri çapasız imzalanır; Ed25519 belirlenimci olduğu için aynı
  bayt ve etiketler aynı kimliği verir. Yazıcı her veri öğesinden önce kimliğin orada olup olmadığını sorar
  (ArLocal: GraphQL `ids`; Turbo: `/tx/<id>/status`). Plandaki owner + etiketle GraphQL araması bu yüzden
  gerekmedi; okuyucular (devtool, doğrulayıcı) öğeleri yine owner + etiketle bulur.
- **Owner adresi** `base64url(SHA-256(Solana açık anahtarı))`; ArLocal 1.1.66 ve ar.io aynı hesaplar
  (ArLocal'da denendi).
- **ArLocal'a gönderim:** her veri öğesi kendi ANS-104 paketinde, bellekte üretilen geçici bir Arweave
  anahtarıyla imzalı katman-1 işlemi olarak gönderilir ve blok çıkarılır. arbundles'ın `bundleAndSignData`'sı
  baytlardan okunan öğeyi yeniden imzalamaya çalıştığı için paket baytları doğrudan kurulur (öğe imzası önce
  doğrulanır).
- **Turbo yüklemesi yazıcıda yeniden denenir.** SDK akış (stream) olarak gönderilen isteği yeniden denemez;
  yazıcı 429, 5xx ve ağ hatalarında yeni bir akışla yeniden dener, önce Turbo'nun öğeyi almış olup olmadığına
  bakar (iki kez ücret alınmasın).
- **Ücretli yükleme durdurur.** Turbo bir yükleme için kredi düşerse yazıcı işi kaydeder ve durur (çıkış 3).
  `--allow-paid` yalnızca turbo-dev'de (devnet kredisi) kabul edilir; arweave-mainnet'te yazıcı ücretli
  yükleme yapmaz.
- **Yüklenen öğenin baytları silinmez.** devtool geri okuduğunu veritabanıyla karşılaştırır ve turbo-dev veriyi
  ~3 günde siler. 1.024 oyda bu ~120 MB'lık bir kopya demektir; gerekirse sonraki bir fazda budanır (şema
  buna izin verir).
- **npm `overrides` (kök `package.json`):** Turbo SDK zincirindeki uyarıların aynı ana sürümde yaması olanlar
  zorlandı: `ws` 7.5.15 / 8.23.2, `secp256k1` 5.0.1, `elliptic` 6.6.1, `jayson` 5.1.0 (uuid@8 ve stream-json
  bağımlılığını bırakır; `@solana/web3.js`'in kullandığı `lib/client/browser` aynı). 25 uyarı 17'ye indi
  (13 düşük, 4 yüksek). Kalanların yaması yok: `bigint-buffer` (yalnızca SPL token yolunda; yazıcı token
  işlemi yapmaz) ve `elliptic`'in düşük düzeyli "riskli ilkel" uyarısı (yalnızca ECDSA imzalayıcılarında;
  yazıcı Ed25519 kullanır). İkisi Faz 15'teki gözden geçirmeye kalır.
- **Lisans OVERRIDES iki girdi:** `arweave-stream-tx` → GPL-3.0-only, `text-encoding-utf-8` → Unlicense.
  Onaylanan `eyes` → MIT gerekmedi: `jayson` 5 ile ağaçtan çıktı.
- **ESLint** artık `services/` altındaki Node kodunu da denetler (yalnızca arweave-writer Node'dur).

### Birleştirici döngüsü — teknik (2026-12-13)
- **`aggregator run`** kuyruktan `aggregate` ve `chain_write` işlerini birer birer alır: bir birleştirme
  makinenin çekirdeklerini ve belleğinin çoğunu kullanır.
- **Bellek ve grup boyutu.** Bütçe `AGGREGATOR_MEMORY_BUDGET_GB` ile iş başladığında boşta olan bellek
  (`MemAvailable`) arasından küçük olanıdır; grup boyutu, aynı anda ispatlanan grup sayısı ve birleştirme
  `circuits::election::options_for_budget` ile seçilir. Grup boyutu ayrıca `AGGREGATOR_GROUP_SIZE`'ı ve
  bildirgedeki `group_size`'ı aşmaz (verifier-cli bunu denetler). Birden çok grup her zaman birleştirilir:
  zincire tek bir son ispat gider; bütçe birleştirmeye yetmezse iş `memory_budget` ile geri konur.
- **Sonuç klasörü** `AGGREGATOR_RESULTS_PATH/<oylama hex>/`: `circuits::publish` düzeni ve sıralı
  `nullifiers.bin`; imzadan sonra `result.bin` eklenir. Klasör önce geçici bir adla yazılır, sonra adı
  değiştirilir; yarıda kalan bir iş eski klasörü bozmaz. Yönetim imzalamadan önce bu klasörü verifier-cli ile
  doğrular.
- **`results` satırı:** `eligible` = uygunluk kökünün `leaf_count`'u, `commitments` = oylama kökünün
  `leaf_count`'u, `valid_ballots` = sayılan oy sayısı; sayım ve fiş taahhüdü (receipt commitment) ispatın
  ifadesinden (statement) alınır.
- **`chain_write`** klasöre `result.bin`'i yazar ve `aggregator chain write --network anvil <klasör>` ile aynı
  kodu çağırır (bütün denetimler, geri okuma). Sonra aynı paketi `aggregate-proof` öğesi olarak Arweave
  kuyruğuna koyar ve `results.chain_done`'ı işaretler. Döngü yalnızca `anvil`'e yazar; Sepolia (Faz 14) ve
  ana ağ (sahibin kendi komutu) `network_not_allowed` ile reddedilir.
- **Ortak yayın yardımcısı** `zkv_db::arweave::publish`: oylama sunucusu ve birleştirici aynı kodla
  `arweave_items` satırı ve yükleme işi yazar.
- **Test:** `make test-aggregator` (release; PostgreSQL ve Anvil), e2e.yml'nin `e2e` işinde çalışır.
- **Bilinen sınırlar:**
  - Hiç sayılan oy yoksa ispatlanacak bir şey yoktur; iş `no_ballots` ile geri konur ve oylama sonuçlanmaz.
    Sıfır oylu bir oylamanın sonucu sonraki bir fazda ele alınır.
  - Bildirgede `group_size = 1` desteklenmez (`group_size_unsupported`): bir grup en az 2 yuvadır.
  - `aggregate` işi ispat sürerken işlemini (transaction) açık tutar (1.024 oyda dakikalar); yalnızca kendi iş
    satırını kilitler.

### devtool ve `make e2e` — teknik (2026-12-13)
- **Komutlar sadeleşti:** planlanan `voters create`, `commit` ve `vote` ayrı komutlar olmadı; hepsi
  `devtool scenario full`'un adımlarıdır. `devtool report <klasör>` raporu `summary.json` ve `timings.csv`'den
  yeniden kurar. Ayrı komutlar bir koşunun yarısını başka bir süreçte sürdürmeyi gerektirirdi; ölçümler ve
  e2e için bütün akış yeterli.
- **Sahte seçmen cihazı** seçmen uygulamasının yaptığını yapar: e-Devlet'e kayıt (doğrudan, kimlikli dinleyici),
  izin ispatı ve izin, taahhüt, oy ispatı ve oy, durum yoklaması; istemci denetimleri `zkv_api`'nin
  (`verify_registration_ack`, `verify_permit`, `verify_eligibility_tree`, `verify_voting_tree`,
  `verify_receipt`, `verify_ohttp_keys`). Seçmen istekleri varsayılan olarak aktarıcı (OHTTP relay)
  üzerinden gider; açık okumalar (oylama bilgisi, ağaçlar, taslak) doğrudandır.
- **Yönetim** (geliştirme admin seed'iyle) bildirgeyi önce e-Devlet'e, sonra oylama sunucusuna gönderir;
  oylama ağacını `check_voting_tree` ile ve kabul edilen her taahhüdün içinde olduğunu denetleyerek kökü
  imzalar; sonucu imzalamadan önce birleştiricinin klasörünü verifier-cli ile doğrular ve taslağın ispatın
  ifadesiyle aynı olduğuna bakar.
- **Enjeksiyonlar** (pay olarak): başka oy için ispat, yanlış oylama kökü, ikinci oy (aynı N_e), imzasız
  taahhüt. İlk üçünde reddedilen oydan sonra doğrusu gönderilir, böylece beklenen sayım her oy veren sahte
  seçmeni bir kez sayar; imzasız taahhüdün sahibi oy vermez. Oylar dağılıma en büyük kalan yöntemiyle
  bölünür ve seçeneklere sırayla dağıtılır.
- **Takvim** makinede ölçülen bir izin ispatının süresinden ve ispat eşzamanlılığından hesaplanır (kesim
  şimdi + 15 s; hazırlık ve oylama pencereleri işin üç katı + 30 s). Ağaç derinliği seçmen sayısından bir
  düzey fazladır (en çok 10).
- **Son denetimler** (her biri `summary.json`'da ad, sonuç, ayrıntı): ispatlanan sayım = beklenen; sonuçtaki
  sayılar ağaçlara ve sayılan oylara eşit; Anvil'den geri okunan paket klasördekiyle bayt bayt aynı; ArLocal'da
  yayıncı ve etiketlerle bulunan öğeler beklenen kümeyle tam aynı (bildirge, iki ağaç, her sayılan oyun
  ispatı, oy listesi, birleşik paket; ne eksik ne fazla); yayımlanan listeden kurulan fiş taahhüdü imzalı
  sonuçtakiyle aynı; her sahte seçmenin (N_e, oy) çifti listede. turbo-dev'de Arweave'den geri okuma yapılmaz
  (ar.io ağ geçidi TLS ister; Faz 14), fiş taahhüdü koşunun kendi listesinden denetlenir.
- **Rapor** tek dosyalık `report.html`: satır içi CSS ve SVG, betik yok; değerler fareyle üzerine gelince SVG
  `<title>` ile görünür ve her grafiğin aynı sayıları gösteren bir tablosu vardır. Renkler açık ve koyu temada
  ayrı seçilir. `timings.csv` yalnızca (aşama, ms) satırlarıdır ve sıralıdır: olayların sırası kalmaz.
- **Sahte seçmen sırları** (`voters.json`) koşu klasöründe kalır (`data/` git dışı; klasör 0700, dosya 0600);
  `make e2e` CI artifact'ı olarak yalnızca `reports/e2e/`'ye kopyalanan dört açık dosyayı yükler.
- **`scripts/e2e`** bütün servisleri release ikilileriyle kendi süreç gruplarında başlatır; devtool sürerken bir
  servis çıkarsa koşu durdurulur ve servis loglarının sonu yazdırılır. Çıkış kodu devtool'unkidir. Postgres
  kapsayıcısı açık kalır (öteki veritabanı hedefleri gibi). Anvil her koşuda yeni başlar ve açık test
  anahtarıyla dağıtılan sözleşmelerin adresleri her seferinde aynıdır (`contracts/deployments/31337.json`).
- **`make e2e-turbo-dev`** yalnızca sahibin: `.env` (ARWEAVE_PROFILE=turbo-dev, ETH anvil, APP_ENV=dev, şemalar
  `public` değil), önce yazıcının `preflight`'ı, sonra terminalde "turbo-dev" yazılması. CI'da çalışmaz;
  `.claude/settings.json` yapay zekâ araçlarına bu hedefi ve `preflight`'ı yasaklar.
- **e2e.yml** artık servis, sözleşme ve betik değişikliklerinde de tetiklenir (ağır testler de bu yollarda
  çalışır). `e2e` işi sırayla `make test-aggregator`, `make test-arweave` ve `make e2e`'yi çalıştırır; her
  birinin sonuçları iş özetinde görünür (`scripts/test-summary.mjs` `devtool` biçimi), rapor artifact olarak
  30 gün kalır.

### Tek makinede hız sınırları — soru (2026-12-14)
- **Bağlam:** 64 sahte seçmenli koşuda e-Devlet kaydı 152 s sürdü: kayıt ve kayıt durumu (parola
  denetleyen uçlar, Argon2id) adres başına anlık 20, dakikada 20 deneme kabul eder; tek makineden bütün
  sahte seçmenler 127.0.0.1'den gelir. 1.024 seçmende yalnızca kayıt ~50 dk sürerdi ve devtool'un yeniden
  deneme sınırını (12 deneme, ~3,5 dk) aşardı.
- **Seçenekler:** yalnızca dev'de muafiyet (önerilen) · `.env.e2e`'de sınırı yükseltmek · devtool'un
  kendini yavaşlatması.
- **Karar (kullanıcı):** yalnızca dev'de muafiyet: `EDEVLET_RATE_EXEMPT_ADDRS`, aktarıcıdaki
  `RELAY_RATE_EXEMPT_ADDRS`'nin aynısı. Kullanıcı ekledi: gerçek bir oylamada 1.024 kişinin aynı IP'den
  gelmesi beklenmez; mock denemelerde bu sınır olmasın.
  - Muafiyet yalnızca adres kovasını atlar; kimlik başına yanlış parola beklemesi ve aynı anda en çok 4
    Argon2 denetimi kalır.
  - `APP_ENV=dev` dışında liste doluysa e-Devlet mock açılmaz (birim testi). `.env.example` ve `.env.e2e`'de
    `127.0.0.1,::1`, `.env.ci`'de boş (`APP_ENV=ci`).
  - Gerçek seçmenlerde: mobil operatörlerin ortak IP'si (CGNAT) arkasındaki seçmenler aynı kovayı paylaşır;
    kayıt günlere yayıldığı için bu sınır bugün sorun değildir (Faz 6 bilinen sınırı).
- **Aktarıcı (relay):** kullanıcı kararı: tek makineden 1.024 sahte seçmen, aynı IP'den bile olsa, mock
  oylamada aktarıcı üzerinden oy verebilmelidir; muafiyetle yapılır. Muafiyetsiz 64 ve 1.024 koşuları
  yapılmaz: aktarıcının IP başına sınırı (anlık 20, dakikada 60) seçmen başına ölçülen istek sayısıyla
  hazırlık penceresine sığmaz; hesap `docs/METRICS.md`'de ("Faz 8 ölçümleri").

### Aynı N_e'li oylar, rastgele bekleme ve 409 — soru (2026-12-14)
- **Kullanıcının sorusu:** Rastgele bekleme oyların sunucuya varış sırasını karıştırıyorsa, sıra numarasıyla
  karar veren kural aynı N_e'li iki oyu yarıştırmaz mı? Çift oyu akıllı sözleşmeler engelliyor; bunu HTTP
  isteklerine bırakmak sözleşmenin güvenilirliğini azaltır mı? Sonradan gelen oyu ispatını doğrulamadan
  elemek hata değil mi?
- **Yanıt (kod ve testlerle doğrulandı):**
  - Rastgele bekleme seçmenin cihazındadır (Faz 6, "Zamanlama"); aktarıcı istekleri bekletmez, karıştırmaz.
    Amacı gizliliktir (IP ile isteğin zamanını eşleştirmeyi bulanıklaştırmak), sıralama değil.
  - Aynı N_e'yi yalnızca s'yi bilen üretir (N_e = H(s ‖ oylama ‖ 4)); yarış yalnızca bir seçmenin kendi
    oyları arasındadır (yeniden gönderme, iki cihaz, çalınmış s). Farklı seçmenler hiç yarışmaz; sıra
    numarası hiçbir yerde yayımlanmaz (Arweave'e N_e sırasıyla yazılır).
  - Çift sayımı ispat ve sözleşme engeller: birleşik ispat N_e'lerin bütün gruplar boyunca kesin artan
    olduğunu kanıtlar ve her oyun ispatını kendi içinde doğrular; `NullifierRegistry` sırasız ya da tekrar
    eden N_e'yi geri çevirir (`NotAscending`, `Duplicate`). Kötü niyetli bir sunucu da bir N_e'yi iki kez ya da
    geçersiz bir oyu saydıramaz. Sunucunun işi, aynı seçmenin birden çok oyundan hangisinin listeye
    gireceğini seçmektir; aynı N_e'yi iki kez içeren listenin ispatı üretilemeyeceği için bu seçim
    birleştirmeden önce yapılmak zorundadır. Sözleşme tek tek oyları görmez (her oy ispatı ~120 KB).
    Sunucu başka bir oyu seçerse seçmenin imzalı fişi yayımlanan listeyle uyuşmaz (devtool'un "her seçmenin
    oyu listede" denetimi).
  - Kural "önce varan geçerli oy sayılır"dır, çünkü fiş verildiği anda kesinleşir.
- **409 için karar (kullanıcı):** sonradan gelen aynı N_e'li oyları elemeden önce, ilk gelenin ispatı
  doğrulanmış olmalı; yoksa ilk geldi diye kabul edilen oyun ispatı geçersiz olabilir.
  - Kod bunu zaten sağlar: 409 yalnızca ispatı doğrulanıp geçerli bulunmuş ve sayılmış (`verified` ya da
    sonrası) bir oy varken verilir. `pending` (henüz doğrulanmamış) ya da `rejected` (geçersiz ispat) bir oy
    409'a yol açmaz; yeni oy kaydedilir ve işçi aynı N_e'li oyları sıra numarasıyla, hepsi doğrulandıktan
    sonra karara bağlar. Geçersiz ispat N_e'yi harcamaz.
  - Testler (`services/voting-server/tests/ballots.rs`): geçersiz oydan sonra geçerli oy sayılır; ilk oy
    beklerken ikincisi 409 almaz; ilk (geçersiz) oy ikinciden sonra doğrulansa da geçerli olan sayılır.
  - `ballots.rs`'nin belgesine bu koşul açıkça yazıldı; davranış değişmedi.
- **Aynı N_e'li iki geçerli oy için karar (kullanıcı):** önce varan sayılır + eşzamanlı test. devtool'a
  `--race P` enjeksiyonu: bir sahte seçmen aynı N_e ile iki farklı oyu aynı anda, her biri 0–50 ms rastgele
  beklemeyle aktarıcı üzerinden gönderir. Bekleme bir karardan (onlarca ms) kısadır: çoğu kez iki oy birlikte
  beklemededir ve işçinin sıralı kuralı karar verir (`duplicate`), kimi zaman ilki sayılmışken ikincisi
  varır (409); ilk denemede 0–1 s ile hep 409 yolu görüldü. Denetim: tam biri sayılır, diğeri `duplicate` (ya da ilki çoktan
  sayıldıysa 409) ile reddedilir; beklenen sayım o seçmen için cihazın aldığı imzalı fişteki oyu sayar.
  - Durum ucu N_e'ye göre yanıt verir: kaybeden oyun cihazı kazananın fişini görür; devtool bunu "ikinci oy
    reddedildi" olarak sayar (seçmen uygulamasında aynı durum "bu N_e ile başka bir oy sayıldı" uyarısıdır,
    Faz 9).
  - Enjeksiyon paylarının üst sınırı %50'den %75'e çıktı: imzasız taahhüt dışındaki her enjeksiyonda seçmen
    yine bir oyla sayılır; `make e2e` 8 seçmenle beş enjeksiyonu birer kez çalıştırır.

### Çok iş parçacıklı ispat — soru (2026-12-14)
- **Bulgu:** Plonky3'ün bütün döngüleri `p3-maybe-rayon` üzerinden çalışır ve yalnızca onun `parallel`
  özelliğiyle (rayon) çok iş parçacıklı olur. Bu özellik Faz 2'den beri hiçbir yerde açık değildi: her ispat
  ve doğrulama tek çekirdekte çalışıyordu (Faz 2'nin birleştirme ölçümleri dahil). "1.024 oy ispatı bütün
  çekirdeklerde" ölçümü ayrı ispatların yan yana çalışmasıydı. Kullanıcı 1.024 seçmenli koşunun neden uzun
  sürdüğünü sorunca bulundu.
- **Seçenekler:** koşuyu durdurup özelliği açmak ve yeniden ölçmek (önerilen) · koşuyu bitirip sonra açmak ·
  tek iş parçacıklı bırakmak.
- **Karar (kullanıcı):** durdur, aç, yeniden ölç.
  - `crates/circuits`: `p3-maybe-rayon` `parallel` özelliğiyle, yalnızca yerel derlemelerde
    (`cfg(not(target_arch = "wasm32"))`): sunucular, doğrulama işçisi, birleştirici, devtool, verifier-cli.
    Tarayıcının WASM ispatlayıcısı tek iş parçacıklı kalır (Faz 2 kararı; WASM ağacında rayon yok).
  - Yeni bağımlılıklar: `rayon` 1.12, `rayon-core` 1.13, `crossbeam-deque`, `crossbeam-epoch` (MIT OR
    Apache-2.0). Devreler ve ispat biçimi değişmez; yalnızca hesap çekirdeklere dağılır.
  - Ölçüm (AVX2, 4 çekirdek / 8 iş parçacığı): 32'lik grup ispatı 51–54 s → 23–24 s, 64 oyluk birleştirme
    131 s → 60 s; tepe bellek 9.340 → 9.463 MiB. 1.024 oy: `docs/METRICS.md` ("Faz 8 ölçümleri").

### ArLocal'a yükleme hızı — teknik (2026-12-14)
- Yazıcı her oy ispatını üç veri öğesi (iki parça + index) olarak yükler; ArLocal'da her öğe bir GraphQL
  sorgusu, bir katman-1 işlemi ve bir `/mine` çağrısıdır. ArLocal tek iş parçacıklı bir Node sürecidir:
  1.024 oyluk koşuda oy ispatı başına ~2 s (toplam ~33 dk), makinenin geri kalanı boştayken. Bu yerel test
  düğümünün sınırıdır, sistemin değil; gerçek yükleme Turbo'yadır (Faz 14'te ölçülür). Değiştirilmedi.

### Oylama sırasında N_e denetimi — soru (2026-12-16)
- **Soru (kullanıcı):** aynı N_e'li ikinci oyu oylama sürerken yalnızca veritabanı ve doğrulama işçisi eliyor;
  `NullifierRegistry` listeyi ancak birleştirmeden sonra görüyor. N_e'lerin elenmesi ya da en azından kabul
  edilen oyların değişmez kaydı canlı oylamada zincirde olmalı mı?
- **Bugünkü güven modeli (kodla doğrulandı):**
  - Oylama sürerken kararı doğrulama işçisi (`decide_chain`: sıra numarası ve N_e kilidi) ve veritabanının
    kısmi benzersiz dizini (`ballots_counted_once`) verir.
  - Çift sayımı birleşik ispat (aggregate STARK; N_e'ler kesin artan, her oyun ispatı geçerli) ve sondaki
    `NullifierRegistry` engeller. Veritabanı yanılıp aynı N_e'yi iki kez sayarsa birleşik ispat üretilemez.
    Sunucu oy uyduramaz ve oyu değiştiremez: geçerli ispat s'yi gerektirir.
  - Sunucu bir oyu **düşürebilir**. Seçmenin kanıtı sunucunun ML-DSA imzalı fişidir (receipt: N_e, oy); liste
    oylama bitince yayımlandığı için düşürme ancak o zaman, fişini saklayan seçmen bakarsa yakalanır. Fiş hiç
    verilmediyse seçmenin kanıtı yoktur.
- **Seçenekler:**

| | Güvence | Gizlilik | Maliyet | Gecikme |
|---|---|---|---|---|
| a) Sonda toplu yazım (bugünkü) | Çift sayım yok; düşürme sonda, fişle yakalanır | Zaman izi yok | 1.024 N_e: 1,69 M (Osaka) / 2,15 M (Amsterdam) gas, ölçüm | Fiş ~1 s |
| b) Periyodik çapa (anchor), herkesin denetlediği | Geçmiş kayıt sonradan değiştirilemez | Her N_e'nin hangi aralıkta verildiği açığa çıkar | Çapa başına sabit (ölçülmedi) | Fiş ~1 s; çapa aralık + kesinlik |
| c) Her N_e canlı (`slots`) | Tekrarı sözleşme reddeder; ispatsız yazımı ayırt edemez | En zayıf: N_e ve blok zamanı herkese açık | 1.024 N_e toplu işlemlerle 24,4 M / 114,9 M gas, ölçüm; oy başına ayrı işlemde daha çok | Blok ≥12 s; kesinlik (finality) ~13–15 dk |
| d) Tuzlu (salted) çapa + seçmene özel Merkle yolu | b gibi; kapsamayı her seçmen kendi oyu için denetler | Zincirde yalnızca kök; N_e, oy ve sayı görünmez | b ile aynı | b ile aynı |

- **Sözleşme oy ispatını doğrulayabilir mi?** Bugün hayır. İspat ~120 KB, BabyBear/Poseidon2 üzerinde hiding
  FRI'dır; onaylı listede Solidity doğrulayıcısı yok, aramada bu yapı için ölçülmüş hazır bir doğrulayıcı
  bulunmadı. Kendimiz yazmak ya da eliptik eğrili bir ispatla sarmalamak proje kurallarına aykırıdır. Yalnızca
  veriyi göndermenin tabanı oy başına ~4,9 M (Osaka, bayt başına 40 gas) / ~7,9 M (Amsterdam, 64 gas) gas'tır
  (hesap, ölçüm değil). Bu yüzden zincire yazan kurumdur; canlı yazım kaydı değişmez yapar, ama neyin
  yazılacağına yine sunucu karar verir.
- **Seçmen kendisi yazarsa** sunucunun oyu reddetmesi aşılır, ama Ethereum hesabı ve gas kaynağı N_e'ye bağlanır
  (aktarıcının (relay) sağladığı IP gizliliği boşa gider). Sözleşme ispat doğrulamadığından, bekleyen işlemde
  (mempool) N_e'yi gören biri onu önce yazıp seçmeni engelleyebilir.
- **Karar (kullanıcı): şimdilik a.** N_e listesi bugünkü gibi oylama sonunda toplu yazılır; bu, sistemin bilinen
  sınırı olarak belirtilir. Kod, sözleşme ve protokol değişmez.
- **Gerekçe:** çift sayım zaten ispat ve sözleşmeyle engellidir; canlı yazım oy verme zamanını zincire sızdırır
  (Faz 8'in N_e sırasıyla yazım ve zaman sütunu olmaması kararlarıyla çelişir); sözleşme arayüzünü ve protokolü
  değiştiren, geri alması pahalı bir iştir ve gerçek ağ ölçümü olmadan karar verilemez.
- **Bilinen sınırlar:** oylama sürerken sunucudan bağımsız, değişmez bir kayıt yoktur; düşürülen oy ancak liste
  yayımlanınca yakalanır; sunucunun bir oyu baştan reddetmesi kanıtlanamaz; sözleşme oy ispatını doğrulamaz,
  kurumun yazdığını saklar; zincirdeki N_e listesini ispatla karşılaştıran bağımsız doğrulayıcı Faz 11'dedir.
- **Gelecek hedefi (kullanıcı): canlı akıllı sözleşme denetimi.** Oy veritabanına `pending` yazılır, N_e oylama
  sürerken sözleşmeye gider, veritabanı sözleşmenin sonucunu "onaylandı" ya da "çift" (double) olarak kaydeder.
  Başlamadan önce çözülecekler:
  - gizlilik: blok zamanı N_e'nin ne zaman verildiğini açığa çıkarır (gruplama, sabit aralık ya da d'nin karışımı);
  - kim yazar: ispatı doğruladıktan sonra kurum mu, başka bir yol mu;
  - fişin ne zaman kesinleştiği (blok, kesinlik) ve zincir yeniden düzenlenirse (reorg) ne olacağı;
  - maliyet: oy başına ayrı işlem, Osaka ve Amsterdam kurallarında yerel Anvil ölçümü.
- **Faz önerisi:** Faz 14'ün Sepolia ölçümlerinden sonra ayrı bir faz; arayüz ve protokol değişeceği için önce
  yeniden sorulur.
- **Kaynaklar:** [ethereum.org: single slot finality](https://ethereum.org/en/roadmap/single-slot-finality/) (kesinlik
  ~15 dk), [PoS](https://ethereum.org/developers/docs/consensus-mechanisms/pos/) (12 s'lik slot, 32 slotluk epoch),
  [EIP-7976 raporu](https://eips.ethereum.org/assets/eip-7976/eip7976_empirical_analysis) (calldata tabanı 10/40 →
  64/64); gas ölçümleri `docs/METRICS.md` (Faz 7).

### standart-128 profili ne zaman — soru (2026-12-16)
- **Bağlam:** ikinci bir ispat profili isteniyor: "standart-128". Hedef, ispatlarda NIST kategori 1'e denk güvenlik
  düzeyi (≥ 128 bit tahmini), hash'lerde kategori 2'ye (SHA-256) denk çakışma direnci. İçeriği: BabyBear⁵, en az 9
  elemanlı özet ve kapasite, özyinelemeli birleştirme yerine tam yeniden sayım. Mevcut profil yanında aynen kalır.
- **Seçenekler:** tamamı Faz 9'dan önce · bölünmüş (biçim kararları Faz 9'dan önce, profil Faz 11'den sonra) ·
  tamamı Faz 11'den sonra.
- **Karar (kullanıcı): tamamı Faz 11'den sonraya kalır.** Yapılıp yapılmayacağına Faz 11'in sonunda, kalan zamana
  göre karar verilir. Evet ise Faz 12'den önce ayrı bir faz olur (Faz 12 ölçümleri ve Faz 14 iki profili birlikte
  kapsar); hayır ise raporda "gelecek çalışma" olarak yazılır.
- **Gerekçe:** seçmenin, yöneticinin ve doğrulayanın arayüzleri henüz yok; profil güvenlik payını artırır, eksik bir
  işlevi tamamlamaz. Mevcut sınırlar (101,5 / 90,2 / ~123,6 bit) README'de yazılı. Sonradan eklemek ucuz: bildirgede
  `format_version` var (profil alanı sürüm 3 ile gelir, sürüm 2 mevcut profil demektir; sürüm 2'yi Faz 10'da aday resmi aldı); WASM arayüzü özetleri ve
  ispatları uzunluğu belirtilmemiş bayt dizileri olarak verir. Bu arada Plonky3-recursion BabyBear⁵ birleştirmeyi
  destekleyebilir (kanarya testi `bb5_trial.rs`).
- **Tam yeniden sayım öne alınır:** mevcut profil için `verifier-cli`'da Faz 11'de yapılır (önceden Faz 12). Yalnızca
  birleşik ispata (90,2 bit) değil, oy ispatlarına (101,5 bit) dayanan doğrulamayı sağlar; standart-128'in de
  temelidir. 1.024 oyluk ölçümü Faz 12'de kalır.
- **Faz başında cevaplanacak sorular:**
  - Merkle düğümü: genişlik 24'te 12 + 12 eleman alan ayırma etiketine yer bırakmaz. Seçenekler: genişlik 24, 11
    eleman, etiketli (~170 bit çakışma) · genişlik 24, 12 eleman, etiketsiz (~185; bugünkü gibi sabit derinliğe ve
    etiketli yapraklara dayanır) · genişlik 32, 12 eleman, etiketli (~185; daha çok tur).
  - N_e 8 elemandan uzun olunca `bytes32`'ye sığmaz (9 eleman ~278 bit). Sözleşmeye SHA-256(N_e) yazmak arayüzü
    korur; veritabanındaki 32 baytlık kısıtlar yine değişir. `oylama_id` (7 eleman, bytes28) değişmek zorunda değil.
  - Birleşik ispat olmayınca Ethereum paketine ne yazılacağı; sunucu, toplayıcı ve devtool akışı.
  - FRI: BabyBear⁵'te bağlayan terim sorgu terimidir (38 sorguda 128,4 bit); sorgu sayısı, batch grinding'in gerekip
    gerekmediği ve kanıtlanabilir değer (bugün 72,9) hesaplanır.
  - STARK'ın iç katmanı: genişlik-24 Poseidon2 ya da Plonky3'ün SHA-256 paketi (yeni bağımlılık, onay ister).
  - Poseidon2 kriptanalizi (ör. ePrint 2026/306) ve NIST IR 8547 asıl kaynaktan okunur; Plonky3'ün tur sayıları
    denetlenir.

### AVX-512 — teknik (2026-12-16)
- Plonky3 AVX-512 kodunu derleme anında seçer; tek iş parçacığında 8 oyun birleştirmesi 15,4 s (AVX2) → 10,9 s (B6
  raporu). İspat doğrulamayı, derlemeyi, ArLocal'a yüklemeyi ve WASM'ı hızlandırmaz.
- **Karar (kullanıcı):** şimdilik AVX2'de kalınır (CI ile aynı); testler iki ayarla tekrarlanmaz. Faz 12'nin ağır
  birleştirmelerinden önce yeniden bakılır.

---

## Faz 9 — 2026-12-16

Seçmen uygulaması (`apps/voter-web`): seçmen masaüstü tarayıcısında kayıt olur, hazırlanır, oy verir, fişini saklar
ve sonucu görür. İki PR: güvenlik çekirdeği (`faz-9-secmen-cekirdek`) ve ekranlar (`faz-9-secmen-ekranlar`).

### S9.1 Kurtarma ifadesi — soru (2026-12-16)
- **Soru:** cihazını kaybeden seçmen gizli değeri (s, 32 bayt) nasıl geri alır?
- **Seçenekler:** 24 kelime, BIP-39 İngilizce · Türkçe kelime listesi · yalnızca yeniden kayıt.
- **Karar (kullanıcı): 24 kelime, BIP-39 İngilizce.** s'nin 256 biti ifadenin entropisidir (entropy); BIP-39'un
  PBKDF2 ile tohum (seed) türetme adımı kullanılmaz. Yeni kütüphane: Rust `bip39` 3.0.0 (rust-bitcoin, CC0-1.0),
  WASM içinde; yalnızca SHA-256 kullanır, eliptik eğri içermez.
- **Gerekçe:** standart ve sınanmış bir biçim; 8 bitlik sağlama (checksum) yazım hatalarının çoğunu yakalar. Türkçe
  liste BIP-39'da yoktur: listeyi ve biçimi bizim tanımlamamız gerekirdi. İfade olmasaydı kesimden sonra cihazını
  kaybeden o oylamada oy veremezdi.
- **Dosya olarak indirme (kullanıcı, 2026-12-16):** seçmen kelimeleri `recovery-words.txt` olarak da indirebilir (kurulumda ve
  Ayarlar'da PIN'le). Dosyada yalnızca kelimeler vardır; geri yükleme ekranına olduğu gibi yapıştırılır. Dosya **şifreli
  değildir**: eline geçiren s'yi de alır. Düğmenin üstündeki uyarı bunu söyler.

### PIN kuralları — soru (2026-12-16)
- **Seçenekler:** en az 8 karakter · 6 haneli PIN · en az 12 karakterlik parola.
- **Karar (kullanıcı): en az 8 karakter** (rakam, harf ya da cümle). Tek karakterin tekrarı ve ardışık diziler
  (11111111, 12345678) reddedilir. Argon2id m = 64 MiB, t = 3, p = 1 (OWASP alt sınırının üstü). Beş yanlış denemeden
  sonra artan bekleme. Sır hiçbir zaman kendiliğinden silinmez.
- **Gerekçe:** cihazın deposu kopyalanırsa PIN çevrimdışı denenir; uygulamanın bekletmesi bunu engellemez, asıl koruma
  PIN'in uzunluğu ve Argon2id'in maliyetidir. 6 hane yalnızca bir milyon olasılıktır. Kendiliğinden silme, cihaza
  erişen birinin seçmeni oy hakkından etmesine yol açardı.

### Arayüz dili ve tarayıcı testleri — soru (2026-12-16)
- **i18n** (`use-intl` · `next-intl` · `react-i18next`) → **`use-intl`** (MIT). next-intl'in çekirdeğidir, aynı ICU ileti
  biçimini kullanır; derleme eklentisi getirmez ve statik çıktıyla çalışır.
- **Tarayıcı testi** (Playwright · Cypress · `puppeteer-core` ve kurulu Chrome) → **Playwright** (Apache-2.0). Bütün ağ
  isteklerini gövdeleriyle yakalar; Web Worker ve IndexedDB ile, Chromium ve Firefox'ta çalışır.

### Oylama sunucusuna üç okuma ucu — soru (2026-12-16)
- **Bağlam:** seçmen uygulamasının ihtiyacı olan her uç vardı, üçü dışında.
- **Seçenekler:** üçü de · yalnızca liste ve imzalı sonuç · hiçbiri.
- **Karar (kullanıcı): üçü de.** Yalnızca `GET`; veritabanı ve imzalı veri biçimleri değişmez.
  - `GET /v1/elections`: en yeni 100 oylamanın imzalı bildirgesi ve aşaması.
  - `GET /v1/elections/{id}/result`: yönetimin imzaladığı sonuç (önceden yalnızca imzasız taslak okunabiliyordu).
  - `GET /v1/elections/{id}/publication`: sonucun zincire yazılıp yazılmadığı ve her Arweave öğesinin türü, SHA-256'sı
    ve kimliği. Oy ispatları yalnızca sayı olarak verilir, yanıtta N_e bulunmaz. Ethereum işlem özeti (transaction
    hash) saklanmadığı için verilmez; sözleşme adresleri bildirgededir.

### Next.js'in lisansları — soru (2026-12-16)
- **Bağlam:** Next.js izin listesi dışında iki lisans getiriyor: `caniuse-lite` (CC-BY-4.0, derlemede kullanılan
  tarayıcı tablosu) ve isteğe bağlı `sharp` paketinin libvips dosyaları (LGPL-3.0-or-later).
- **Seçenekler:** yalnızca `caniuse-lite`'a istisna, `sharp`'ı boş paketle değiştirmek · ikisine de istisna · Next.js
  yerine Vite + React.
- **Karar (kullanıcı): ikisine de adıyla istisna.** Liste genişlemez, başka paket bu lisanslarla kabul edilmez.
- **Gerekçe:** ikisi de yalnızca derleme zamanındadır; uygulama statik dosyadır, görüntü işleme kullanmaz ve yayımlanan
  çıktıda ikisi de yoktur.

### Aynı N_e'li iki oy, farklı cihazlar — kural (kullanıcı, 2026-12-16)
- **Durum:** s sızmışsa ya da seçmen ifadesini ikinci bir cihaza yüklediyse iki cihaz aynı N_e ile oy gönderebilir.
- **Kural:** aktarıcıya (relay) ilk varan oy, ispatı geçerliyse sayılır; geçersizse sıradaki geçerli oy sayılır.
  Sonrakiler `duplicate` olur (sayım kesinleştikten sonra gelen oy 409 alır).
- **Uygulama değişmez:** sunucu oyları varış sırasıyla (`seq`) kaydeder ve bu sırayla karara bağlar; aktarıcı istekleri
  bekletmeden iletir. Aktarıcıya sıra numarası eklenmez: oyların sırasını aktarıcıda bilinir kılardı.
- **Bilinen sınır:** aktarıcıya neredeyse aynı anda varan iki oy, ağ geçidi ile sunucu arasında yer değiştirebilir.
- **Seçmen ne görür:** iki cihaz da N_e ile aynı yanıtı, sayılan oyun fişini alır. Fiş cihazın gönderdiği oyu
  göstermiyorsa uygulama "Bu N_e ile başka bir oy sayıldı" uyarısını verir.
- **Test:** `services/voting-server/tests/gateway.rs`, iki cihaz, aktarıcı üzerinden, belirgin arayla: (a) ilk varan
  geçerli oy sayılıyor, ikinci cihaz sayılan oyun fişini görüyor; (b) ilk varanın ispatı geçersizse ikinci sayılıyor.

### Seçmen çekirdeği — teknik (2026-12-16, planla onaylandı)
- **s JavaScript'e verilmez.** Web Worker'daki WASM nesnesi (`Voter`) s'yi, gömülü anahtarları ve doğrulanmış
  bildirgeyi tutar; JavaScript yalnızca hazır istekleri gönderir ve yanıtları geri verir. `crates/wasm`'ın s'yi ham bayt
  olarak alan işlevleri kaldırılır. Tek istisna kurtarma kelimeleridir: seçmen isteyince ekranda gösterilir.
- **Güven çapası:** uygulamaya admin'in ve e-Devlet'in ML-DSA açık anahtarları gömülür. Bildirge ve ağ geçidi
  yapılandırması admin anahtarıyla doğrulanır; bildirgedeki e-Devlet anahtarı gömülü olanla aynı değilse bildirge
  reddedilir; sunucunun fiş anahtarı yalnızca doğrulanmış bildirgeden alınır.
- **AES-256-GCM** WebCrypto'dadır ve Rust'tan çağrılır (`web-sys`, `js-sys`, `wasm-bindgen-futures`); JavaScript'te
  kriptografi kodu yoktur.
- **Cihazdaki kayıt (yerel biçim, sürüm 1):** IndexedDB'de sürüm, Argon2id ayarları, salt, nonce ve şifreli metin. Kaydın
  adı, sürümü ve Argon2id ayarları ek doğrulanan veridir (AAD). **Tek kayıt vardır** ve her şeyi içerir: s, e-Devlet'in
  kayıt onayı ve her oylamanın aşaması, oyu, ispatı ve fişi. (Planda oylama başına ayrı kayıtlar vardı.) Böylece depoya
  bakan biri kaç oylamaya katılındığını göremez, kayıtların biri tek başına eski hâline döndürülemez ve PIN değişimi tek
  yazımdır. Şifrelenmeyen tek veri yanlış PIN sayacıdır.
- **Kilit:** 10 dakika boşta kalınca worker bitirilir; çözülmüş veri ve anahtar belleğiyle birlikte gider. Aynı tarayıcıda
  tek sekme çalışır (Web Locks), yoksa iki sekme birbirinin kaydını ezerdi.
- **Bekleme (0–10 s):** aktarıcıya giden her istekten ve ağaçların indirilmesinden önce. Herkese açık okumalarda (oylama
  listesi, sonuç, yayın bilgisi, ağ geçidi anahtarları) bekleme yoktur.
- **Tarayıcı testleri** Playwright'ın kitaplığıyla (`playwright`) ve repodaki her Node testi gibi `node --test` ile
  çalışır; ayrı test koşucusu (`@playwright/test`) ve ayrı özet biçimi gerekmedi.
- **`simd128` kapalı kalır** (Faz 1'deki karar tarayıcıda yeniden ölçüldü): Chromium ve Firefox'ta ispatları 1,4–1,7 kat
  yavaşlatıyor. Argon2id iki tarayıcıda da ~0,25 s; maliyeti değişmez ([`METRICS.md`](METRICS.md), Faz 9).
- **Uygulama statik çıktıdır** (Next.js `output: 'export'`), kendi sunucu kodu yoktur; düz JavaScript, sistem yazı tipleri.
- **Bilinen sınırlar:** uygulamayı sunan site ya da tarayıcı ele geçirilmişse PIN ve s korunmaz; fiş oyu gösterir,
  baskıya karşı koruma yoktur.

### Seçmen ekranları — teknik (2026-12-16)
- **Tek sayfa:** ekranlar bellekte seçilir, adres hiç değişmez. Adımlar ayrı adreslerde olsaydı oylama kimliği tarayıcı
  geçmişine, istenen sayfa da siteyi sunan sunucuya kalırdı. Tarayıcının geri tuşu yine çalışır.
- **Tarayıcıda şifresiz duran tek ekran verisi** seçilen dildir (`localStorage`).
- **Güvenlik başlıkları** (`scripts/headers.mjs`) derlenmiş dosyalardan hesaplanır: satır içi betikler yalnızca SHA-256 ile,
  bağlantılar yalnızca dört servise, `'unsafe-inline'` ve `'unsafe-eval'` yok. Uygulamayı sunan her sunucu aynı başlıkları
  bütün dosyalarla göndermelidir. `scripts/serve.mjs` yalnızca 127.0.0.1'de dinler ve günlük (log) tutmaz.
- **Next.js:** telemetri kapalı; `agentRules` ve `agentUpgrade` kapalı (yoksa `next dev` repoya `AGENTS.md` yazar).
- **Verilmiş oyu arama (`findBallot`):** 24 kelimeyle geri yüklenen cihaz, oylama kapandıktan sonra da N_e ile fişini alabilir.
  Yeni uç gerekmez; var olan durum sorgusu aktarıcı üzerinden kullanılır.
- **Misafir seçmen (`devtool scenario full --guest S`, `make e2e-web`):** sahte seçmenlerin yanında oyunu tarayıcıdan veren bir
  deneme seçmeni. (Planda adı `--guests 1` idi; S, pencerelerin kaç saniye uzayacağıdır.) devtool misafirin s'sini bilmez: yalnızca
  `TEST-` hesabını açar, kaydını bekler ve oyunu yayımlanan listede bulur (hiçbir sahte seçmene ait olmayan tek kayıt). Tarayıcı
  testinin indirdiği fiş bu kayıtla karşılaştırılır; `--manual` koşusunda fiş dosyası verilmezse yalnızca liste denetlenir.
  Yalnızca geliştirmede (`APP_ENV=dev`) ve ArLocal ile çalışır (2026-12-24'ten beri turbo-dev ile de); servislerde ve oy kurallarında değişiklik yoktur.
- **Doğrulama bağlantısı:** `<doğrulayıcı>/verify#e=<oylama>&n=<N_e>`. Doğrulayıcının adresi ayar dosyasında isteğe bağlı
  `verifier` alanıdır; sayfası Faz 11'de yapılır. Tanımlı değilse bağlantının yalnızca `#` sonrası gösterilir.
- **Bilinen sınır:** parmak izi onayında seçmen, cihazdaki K parmak izini e-Devlet hesabında görünenle karşılaştırır; e-Devlet
  mock'unun ekranı yoktur, yalnızca API yanıtı vardır. Cihaz, imzalı onaydaki K'yi kendisi de denetler.

### Aday resmi — soru (2026-12-16)
- **Soru:** Kurum adaylara ad ve açıklama verebiliyor; resim de koyabilsin mi?
- **Seçenekler:** resim yok · bildirgede dış adres (URL) · bildirgede resmin özeti (hash), resim oylama sunucusundan.
- **Karar (kullanıcı):** **özet bildirgede, resim oylama sunucusundan.** Faz 10'un başında, "Yeni oylama" ekranından önce
  yapılır; Faz 9'a eklenmez.
- **Gerekçe:** imzalı bildirgedeki SHA-256 özeti sayesinde resim sonradan değiştirilemez; özeti tutmayan resim gösterilmez.
  Dış adres, resmi barındıran siteye seçmenlerin IP adreslerini verirdi. Her seçmen bütün resimleri indirir; hangi adaya
  baktığı anlaşılmaz.
- **Faz 10'un planında sorulacaklar:** bildirgenin yeni biçim sürümü, resim türleri ve en büyük boyut, resmin Arweave'de de
  yayımlanıp yayımlanmayacağı.

## Faz 10 — 2026-12-16

Plan üç PR: aday resmi · yönetim çekirdeği (admin CLI, `admin-api`, sıfır oylu sonuç) · panel ekranları. Ekranlardan önceki her
karar planla birlikte soruldu (2026-12-16).

### Bildirgenin yeni biçimi — soru (2026-12-16)
- **Bağlam:** aday resminin özeti bildirgeye yeni bir alan ekliyor; ikili biçim (postcard) konuma bağlı olduğu için eski ve yeni
  bildirge aynı kodla okunamaz.
- **Seçenekler:** yalnızca sürüm 2 · sürüm 1 de okunur · sürüm 2'ye ispat profili alanı da girer.
- **Karar: yalnızca sürüm 2.** Sürüm 1 reddedilir: onunla yalnızca Anvil/ArLocal deneme verisi var, ikinci bir çözme ve imza yolu
  boşuna olurdu. Geliştirme veritabanında eski oylama varsa göç durur ve `make db-reset` ister.
- **Sonucu:** "standart-128 profili" kaydındaki profil alanı, yapılırsa, bildirge **sürüm 3** ile gelir (o kayıt düzeltildi).

### Aday resminin türü, boyutu ve yeri — soru (2026-12-16)
- **Tür ve boyut** (JPEG + PNG, 100 KB / toplam 2 MB · WebP de · 300 KB / toplam 5 MB) → **JPEG + PNG; resim başına en çok
  100.000 bayt, oylama başına en çok 2.000.000 bayt.** SVG yok (betik taşıyabilir), WebP yok (bir çözücü daha). Tür, dosyanın ilk
  baytlarından anlaşılır; bildirgede yalnızca özet durur.
- **Arweave** (yayımlanmaz · tek pakette yayımlanır) → **yayımlanmaz.** Sonucun doğrulanması resme bağlı değil; imzalı özet,
  resmin herhangi bir kopyasını sonradan da denetletir. Arweave'e yazılan fotoğraf (kişisel veri) bir daha silinemezdi. Bedeli:
  sunucu kapanınca resim kaybolur. Gerekirse sonra yeni bir öğe türüyle eklenir.
- **Resim seçilmemişse (kullanıcı)** → **yer tutucu**: uygulamanın çizdiği nötr siluet, her adayda aynı; indirilmez, bildirgeye
  girmez. Özeti tutmayan resimde ayrıca "Resim doğrulanamadı" yazar: "resim yok" ile "resim değiştirilmiş" karışmaz. Resim hiçbir
  durumda oy vermeyi engellemez.

### Panel oturumu — soru (2026-12-16)
- **Seçenekler:** oturum 8 saat / 30 dk boşta · 1 saat · sekme kapanana kadar (en çok 24 saat).
- **Karar: giriş bağlantısı 2 dakika ve tek kullanımlık; oturum en çok 8 saat, 30 dakika işlem yoksa biter.** CLI sunucunun
  sorusunu (challenge) ML-DSA ile imzalar ve bağlantıyı yazar; belirteç adresin `#` kısmındadır, sunucu günlüğüne düşmez. Çerez
  `HttpOnly`, `Secure`, `SameSite=Strict`; veritabanında yalnızca SHA-256'sı. Panel ve API tek adresten sunulur, CORS açılmaz.
  Panel hiçbir şey imzalayamaz.

### Admin CLI — soru (2026-12-16)
- **Parolayı ekranda göstermeden okumak** (`rustix` · `rpassword` · yalnızca parola dosyası) → **`rustix`**: kilit dosyasında zaten
  var, zincire yeni paket girmez. Şifreli anahtar dosyası onaylı Argon2id + AES-256-GCM ile (`crates/pq-crypto`).
- **İmzadan önce doğrulanacak sonuç klasörü** (admin-api'den indirilir · yerel klasör yolu · Arweave'den) → **admin-api'den
  indirilir**, verifier-cli'nin koduyla yerelde doğrulanır. Admin'in bilgisayarı sunucudan ayrı olabilir; sunucuya güvenilmez.

### Sıfır oylu oylama — soru (2026-12-16)
- **Bağlam:** hiç geçerli oy yoksa birleştirme `no_ballots` ile kalıyor, oylama sonuçlanmıyordu.
- **Seçenekler:** yönetimin imzaladığı sıfır sonuç, ispatsız · ayrı bir "sonuçsuz" evresi · boş grup için de ispat.
- **Karar: imzalı sıfır sonuç, ispatsız.** Ethereum paketi sürüm 1 kalır (0 grup, boş ispat); sözleşme boş N_e listesini kabul
  etmediği için liste zincire yazılmaz. Doğrulayıcı bunu yalnızca yayımlanan oy listesi boş, sayım ve fiş taahhüdü (receipt
  commitment) sıfırsa kabul eder.
- **Sınır:** bu sonuçta ispat yoktur; boş liste, bir oyun atılmadığını kanıtlamaz. Oyu sayılmış seçmenin itiraz kanıtı sunucunun
  imzaladığı fiştir.
- **Not (kullanıcı: böyle bir oylama yeniden yapılma sebebidir):** "Bu oylamada geçerli oy kullanılmadı. Oylamanın yeniden
  yapılması seçim kurumunun değerlendirmesindedir." İmzalı sonuçta geçerli oy 0 ise ekranlarda ve raporlarda sabit olarak görünür
  (seçenekler: sabit not · imzalı sonuca serbest metin alanı · sabit not + yeniden kurma kısayolu). İmzalı veri biçimi değişmez.

### Hazırlık evresinin yönetimi — soru (2026-12-16)
- **Seçenekler:** yalnızca sihirbazdaki tarihler · imzalı erken bitirme · erken bitirme ve uzatma.
- **Karar: başlangıç ve süre sihirbazda (imzalı bildirgede), yayımdan sonra imzalı erken bitirme; uzatma yok.** Yeni imzalı ileti
  (`PreparationEnd`) hem e-Devlet'e hem oylama sunucusuna gider, çünkü hazırlık penceresini ikisi ayrı ayrı uyguluyor. Oylama yine
  ilan edilen saatte başlar. Hazırlanmamış seçmen artık oy veremeyeceği için sayıları imzadan önce gösterilir. İleti Arweave'de
  de yayımlanır: takvimin kısaltıldığını herkes görebilir.
- **Oylama listesi** hem panelde hem seçmen uygulamasında; açık, yaklaşan ve sonuçlanan oylamalar ayrı başlıklarda. Aynı anda birden
  fazla oylama için bu fazda ek iş yok: sunucu oylamaları zaten kimliğe göre ayırıyor, ama eşzamanlı oylama denenmez.

### Aday resmi — teknik (2026-12-16, planla onaylandı)
- **Yayım:** resimler bildirgeyle aynı istekte gelir (`PublishElectionRequest.images`); oylama resimsiz yarım yayımlanamaz. Sunucu önce
  imzayı, sonra resimleri denetler (`zkv_api::images::check_images`): özeti olan her adaya tam bir resim, pusula sırasıyla. Yalnızca bu
  ucun gövde sınırı 3 MiB'dir, ötekiler 1 MiB kalır. e-Devlet resimleri almaz.
- **Yeni uç:** `GET /v1/elections/{id}/images`, bütün resimler tek yanıtta. Tek resim isteyen uç yok: hangi adaya bakıldığını söylerdi.
- **Cihaz:** özeti tutmayan baytlar WASM çekirdeğinden dışarı çıkmaz. Resimler oylamanın ekranı açılınca bir kez, seçim yapılmadan önce
  indirilir; yalnızca bellekte durur, kilitlenince silinir. Herkese açık okumadır, öncesinde rastgele bekleme yoktur: oylama listesi
  gibi, sunucu bu adresin oylamayı açtığını görür, oyu görmez.
- **CSP:** `img-src 'self' blob:`. `blob:` yalnızca sayfanın kendi ürettiği adreslerdir; dış adres yine kapalı.
- **Cihaz kaydı sürüm 2:** kayıt, bildirgeyi de içerir. Sürüm 1 kayıt açılmaz (yalnızca deneme verisiydi); seçmen 24 kelimeyle geri yükler.
- **Göç 0004** eski biçimli bildirge bulursa durur; yoksa sunucu her istekte hata verirdi.
- **Deneme resimleri:** proje sahibinin kedileri (`crates/api/fixtures/cat-*`), kırpılmış ve üst verisi (EXIF)
  silinmiş. Yer tutucu olarak kullanılmadılar: sevimli bir resim, resmi olmayan adayın lehine ya da aleyhine işleyebilirdi.

### "Kilitle" yerine "Oturumu kapat" — soru (2026-12-16)
- **Karar (kullanıcı):** seçmen uygulamasındaki düğme, kullanıcının gördüğü işi söylesin: Türkçe **"Oturumu kapat"**, İngilizce
  **"Log out"**; PIN ekranı "Oturum aç" / "Log in".
- **Davranış aynı:** çözülmüş gizli değer bellekten silinir, şifreli kayıt cihazda kalır. Sunucuda oturum yoktur; yanlış
  anlaşılmasın diye PIN ekranı kaydın cihazda durduğunu yazar.

### Hazırlığın erken bitirilmesi — teknik (2026-12-16, planla onaylandı)
- **İleti:** `PreparationEnd { election_id, ends_at }`, kendi imza etki alanıyla (domain). Bitiş anı ileride olmalı (CLI varsayılanı
  2 dakika sonra: o sırada ispat üreten seçmen yetişir) ve ilan edilen bitişten önce olmalı. Yalnızca süren hazırlık bitirilebilir.
- **Bir kez:** aynı ileti yeniden gelirse kabul edilir, farklı ikincisi reddedilir. CLI önce e-Devlet'e, sonra oylama sunucusuna
  gönderir. İkincisi yanıt vermezse yeniden dener, olmazsa aynı anı taşıyan komutu yazar. O arada izin kesilmiş olur, alınmış
  taahhütler kaybolmaz ve hazırlık en geç ilan edilen saatte biter.
- **Yayım:** oylama yanıtlarında ve Arweave'de (`preparation-end`). Seçmen cihazı imzayı kendisi doğrular ve gerçek bitişi gösterir.

### Yönetim API'si — teknik (2026-12-16, planla onaylandı)
- **Özel anahtar yok, geçit açmaz.** İmzalar CLI'dan doğrudan e-Devlet'e ve oylama sunucusuna gider; ikisi de imzayı kendisi
  doğrular. Admin API taslakları, canlı durumu, sonuç klasörünü, kuyruğu ve cüzdan bilgisini verir.
- **Taslak:** sihirbaz ad, adaylar, seçmen ölçütü, takvim ve ağaç derinliğini gönderir. Oylama kimliğini, ağları, sözleşmeleri, hesapları
  ve üç açık anahtarı sunucu ekler; CLI bunları kendi ayarlarıyla karşılaştırır. Taslak değiştirilmez, yenisi yapılır.
- **Sayım kapanıştan önce 403**; sonuç klasörü de öyle. Canlı durum yalnızca toplamlardır: N_e, oy satırı ve oy hiçbir yanıtta yoktur.
- **Boşta kalma:** kendini yenileyen ekran istekleri bir başlıkla (`x-zkv-background`) işaretlenir ve oturumu uzatmaz. Yoksa açık kalan
  panel 30 dakikada hiç kapanmazdı.
- **Giriş sınırı:** adres başına bir anda 30, dakikada 60 giriş isteği (CLI komutu başına üç).

### Denetim kaydı — teknik (2026-12-16, planla onaylandı)
- `audit_log`'a 12 sabit sözcükten biri yazılır. Giriş, çıkış, taslak ve kuyruk eylemlerini admin-api; kabul edilen imzaları ve evre
  geçişlerini oylama sunucusu, değişiklikle **aynı veritabanı işleminde** (transaction) yazar. İmzasız kayıt ya da kayıtsız imza olmaz.
- Kaydın zamanı vardır; bu yüzden bir seçmenin yaptığı hiçbir şey içinde yer almaz.

### Cüzdanlar — teknik (2026-12-16, planla onaylandı)
- Ethereum adresini birleştirici, Arweave adresini arweave-writer açılışta veritabanına yazar; admin-api adresi anahtardan türetmez,
  çünkü anahtarı yoktur. Zincir ayarı okuyucuya imzalayansız verilir.
- Bakiye sunucuda sorulur, 30 saniye önbellekte kalır. Yanıt ve hata metinleri RPC adresini içermez (adresin içinde sağlayıcının API
  anahtarı olabilir). Son işlemler sözleşme olaylarından bulunur: yalnızca bu sistemin yazdıkları.

### Admin CLI — teknik (2026-12-16, planla onaylandı)
- **Anahtar dosyası** (`zkv-admin-key/v1`, JSON): seed, Argon2id (64 MiB, 3 geçiş, 1 şerit) ve AES-256-GCM ile şifreli; öteki bütün
  alanlar doğrulanan veri (AAD). Dosyadan okunan maliyetin üst sınırı var (1 GiB, 16 geçiş, 8 şerit). 0600, var olanın üzerine
  yazılmaz. **Parola en az 12 karakter:** dosyayı ele geçiren, parolayı hiçbir sunucunun yavaşlatamadığı bir hızda deneyebilir.
  Açık anahtar yanına yazılır (`.pub`).
- **Güven kaynağı CLI'ın kendi ayarları:** üç açık anahtar ve iki ağ adı. Sunucudan gelen bildirge bunlardan birini farklı söylerse
  imza yok. Anahtar dosyası ayardaki yönetim anahtarı değilse hiçbir şey gönderilmez.
- **İmzadan önce:** taslakta biçim, takvim ve resim özetleri; oylama kökünde her yaprağın e-Devlet izni ve kökün yeniden hesabı; sonuçta
  klasördeki bütün ispatlar ve iki imzalı ağacın yaprak sayıları. Sonra içerik ekranda, sonra onay sözcüğü (`ONAYLA` / `SIGN`).
- **Ekran:** dışarıdan gelen metindeki denetim, görünmez ve yön değiştiren karakterler kodla yazılır. Yoksa bir aday adı, okunan satırın
  üzerine yazabilirdi.
- **Onaysız imza** yalnızca `--yes --dev-seed` ile ve `APP_ENV=dev`'de. Sır alan hiçbir seçenek yok.
- devtool'un sahte yönetimi aynı denetim işlevlerini çağırır (`apps/admin-cli/src/sign.rs`).

### Panel grafikleri — öneri (2026-12-16)
- Kullanıcı panelde tablo ve grafik olup olmadığını sordu. **Öneri (3. PR):** yeni kütüphane yok; uygun / hazırlanan / oy kullanan
  çubukları; kapanıştan sonra aday başına tablo ve yatay çubuk, resmî olmayan ile imzalı sonuç ayrı etiketli. Saate göre oy grafiği
  yok: oy verme zamanı hiçbir yere yazılmıyor.

### İmzalar panelden, anahtar `admin-cli`'da — soru (2026-12-16)
- **Bağlam (kullanıcı):** imza için panelden çıkıp komut yazmak yerine butonlar olsun; panel çok özellikli, gerçek bir yönetim paneli
  olsun.
- **Seçenekler:** imza tarayıcıda · panel yalnızca komutu gösterir (ilk plan) · paneli `admin-cli` açar, buton onun imzasını ister.
- **Karar: paneli `admin-cli` açar.** `admin-cli panel` yönetimin bilgisayarında, yalnızca yerel adreste çalışır; panelin dosyalarını
  kendisi sunar, yönetim API'sine istekleri iletir, imzaları kendi sürecinde atar. Panelde "İncele ve imzala", sonra "Onayla ve
  imzala". Özel anahtar ve parola tarayıcıya girmez: Faz 2'deki karar (imza `aws-lc-rs` ile, CLI'da) değişmez.
- **Gerekçe:** anahtar tarayıcıda dursaydı paneli sunan sunucuyu ele geçiren, sayfanın kodunu değiştirip anahtarı alabilir ya da
  gösterilenden başka bir şey imzalatabilirdi. Panelin dosyaları da yönetimin kendi bilgisayarından gelince bu yol kapanır.
- **Sınır:** kötü niyetli bir tarayıcı eklentisi ekranda gösterileni değiştirebilir. Terminaldeki `admin-cli sign …` komutları bu
  yüzden kalır; en güvenli yol onlardır.
- **Ek ekranlar:** ana sayfa (imza bekleyenler, uyarılar, sıradaki tarihler), oylama zaman çizelgesi, denetim kaydı, eski oylamadan
  kopyalama, arama ve filtre, sonucu dosya olarak indirme. Kimin oy verdiğini ya da oyların saatini gösteren ekran yok: kaydedilmiyor.
- **PR'lar:** üçüncü PR ikiye bölündü: temel ekranlar ve butonla imza; sonra ek özellikler ve baştan sona tarayıcı testi.

### Panelin yerel sunucusu — teknik (2026-12-17, planla onaylandı)
- **Hazırla, göster, onayla:** `admin-cli` içeriği indirir, denetler ve gösterir. Onay, tarayıcıya verilen tek kullanımlık bir numaradır
  (32 rastgele bayt, 5 dakika, o oturuma bağlı). Onay isteğinde başka alan yoktur: tarayıcı neyin imzalanacağını söyleyemez.
  Terminal ve panel aynı hazırlık kodunu ve aynı satırları kullanır.
- **Parola yalnızca terminalde:** panel kilidi uzaktan açtıramaz, yalnızca "terminalde Enter'a basın" der. Yoksa tarayıcıdaki bir şey
  kişiye beklemediği bir anda parola sordurabilirdi. Anahtar, 15 dakika imza atılmazsa bellekten silinir.
- **Oturum:** tek kullanımlık giriş bağlantısı (2 dakika), sonra betiklerin okuyamadığı bir çerez. Çerezde `Secure` yok, çünkü adres
  yerel `http`. Yönetim API'sinin kendi çerezi `admin-cli` sürecinde kalır.
- **Başka siteler:** `Host` ve `Origin` birebir karşılaştırılır; aynı bilgisayardaki başka bir port da başka site sayılır. Yönetim
  API'sinin yalnızca listedeki uçları iletilir.
- **Güvenlik başlıkları** derlemeyle birlikte üretilir (`out/headers.json`); dosya eksik ya da gevşekse panel başlamaz.
- **`admin-cli login` kaldırıldı:** panel kendi bağlantısını yazar; eski komutun bağlantısı artık hiçbir yeri açmazdı.

### Panel ekranları — teknik (2026-12-17)
- **Seçmen uygulamasıyla ortak:** temel parçalar, dil, renkler, başlık üretimi ve oylamayı başlığa yerleştiren modül (`groups.mjs`).
  Yeni kütüphane yok.
- **Saatler** panelde her bilgisayarda Türkiye saatidir, imza ekranındakiyle aynı: yazılan ile imzalanan karşılaştırılabilsin.
- **Resimler** tarayıcıda yeniden çizilir (en çok 512×512, JPEG, 100.000 bayttan küçük). Dosyadaki konum gibi bilgiler gitmez.
- **Erken bitirmede süre** panelde varsayılan 5 dakika (komutta 2): süre pencere açılınca başlar, içeriği okumak da zaman alır.
- **Grafikler** tabloların içinde tek renkli çubuklardır; aynı sayılar yanlarında yazılıdır. İmzalı sonuç veritabanının sayımından
  farklıysa panel uyarır ve imzalı olanı gösterir.

### Elle deneme — teknik (2026-12-17)
- `make e2e-admin ARGS=--manual` bütün servisleri ve 8 sahte seçmeni başlatır; yönetim kişinin kendisidir. devtool (`--panel`) hiçbir şey
  imzalamaz: yayımlanan oylamayı, oylama kökünü ve sonucu bekler, imzaları denetler. Son denetimler `make e2e` ile aynıdır.
- Sahte seçmenlerin katılamayacağı bir oylama (ör. başka il, çok kısa süre) nedeniyle birlikte terminalde söylenir.

### Sayılan oydan sonra ispat doğrulanmaz — kural (kullanıcı, 2026-12-17)
- **Kural:** bir N_e'nin en küçük numaralı geçerli oyu sayıldıktan sonra aynı N_e'li öteki oyların ispatı doğrulanmaz. Sonuç
  değişemeyeceği için bu yalnızca işlemci harcardı.
- **Uygulama:** işçi, oyu saydığı veritabanı işleminde (transaction) o N_e'nin bekleyen bütün oylarını `duplicate` ile reddeder.
  İşi sonradan gelen oyda da önce sayılmış oy var mı diye bakar. Yalnızca o anda sürmekte olan doğrulama biter; sonucu değiştirmez.
- **Sonuçları:** böyle bir oyun ispatı geçersiz olsa da ret nedeni `duplicate` görünür (`proof_valid` boş kalır). Bir oy sayılmışken
  aynı N_e'nin başka bir oyu artık "bekliyor" görünmez; CI'da bir testi düşüren ara durum buydu.
- **Değişmeyen:** hangi oyun sayılacağı, fiş ve geçersiz ispatın N_e'yi tüketmemesi.

### Kolay kurulum ve sahte oylama sayfası — soru (2026-12-17)
- **Bağlam (kullanıcı):** elle deneme kullanışsız bulundu: birkaç terminal, dosyadan okunan giriş bilgisi, elle yazılan beş tarih.
  İstenen: oylamayı kolayca kurmak; ondan ayrı olarak sahte oylama (mock election) yürütebilmek.
- **Karar:** 4. PR bununla başlar; zaman çizelgesi, denetim kaydı, kopyalama ve arama sonra gelir.
- **Takvim:** sihirbaz başlangıcı ve üç süreyi sorar, beş tarihi kendisi hesaplayıp gösterir. Tarihleri tek tek yazmak isteyen yine
  yazabilir. "En kısa sürede" seçeneği içeriği okuyup imzalamaya 5 dakika bırakır; bu süre geçerse tarihler ilerler ve yeniden gösterilir.
- **Sıradaki adım:** oylama ekranı ne beklendiğini en üstte, gereken imzanın butonuyla söyler. İmza bekleyenler listenin başındadır.

### Sahte oylama sayfası — teknik (2026-12-17)
- **`make demo`** tarayıcıda tek bir sayfa açar (`scripts/demo`, yalnızca 127.0.0.1). Seçmen sayısı, süre ve yönetimin işini kimin yapacağı
  seçilir. Panel ve seçmen uygulaması aynı oylama için birer butonla açılır; deneme hesabı sayfada yazılıdır. Durdurma da oradandır.
- **Gerçek oylamayla karışmaz:** yalnızca `.env.e2e`'nin açık ayarları, geliştirme anahtarları, Anvil ve ArLocal. Sayfanın üstünde
  "sahte oylama" yazar. Yeni kütüphane ve yeni servis ucu yoktur.
- **Aynı oylamada iki rol:** devtool artık panelden yayımlanan oylamada da misafir seçmene yer açar ve onu beklemez; misafir oy vermeyebilir.
  `--register S` ise oylamayı hemen yayımlayıp kaydı S saniye açık tutar.
- **Giriş bağlantısı:** `admin-cli --dev-seed --yes panel` (yalnızca `APP_ENV=dev`) her satır girdisinde yeni bir bağlantı yazar; sayfa onu
  yalnızca kendi üzerindeki tıklamaya verir (`Host`, `Origin`, `Sec-Fetch-Site`). Gerçek anahtarla panel eskisi gibi terminalden açılır.
- **Eski denemenin seçmeni:** her denemede servisler sıfırdan kurulur. Seçmen uygulamasının `/new` adresi ilk açılışta önceki denemeden
  kalan tarayıcı verisini siler (`Clear-Site-Data`), sonrakilerde dokunmaz. Bu adres yalnızca sahte oylamada vardır.
- **`make panel`** (gerçek oylamalar) paneli derler, parolayı terminalde sorar ve tarayıcıyı açar. Bağlantı tarayıcıya süreç argümanıyla değil,
  `data/panel/` altında 0600 izinli ve 30 saniye sonra silinen bir dosyayla verilir; argümanları bilgisayarın bütün kullanıcıları görebilir.
- `make e2e-admin` bu akışı tarayıcıda baştan sona sınar. `ARGS=--manual` düzeni kalktı; yerini `make demo` aldı.

### Aynı N_e'li oyların kayıt sırası — teknik (2026-12-17, planla onaylandı)
- **Sorun:** bir oy sıra numarasını (`seq`) eklenirken alır, ama ancak veritabanı işlemi (transaction) bitince görünür. 1 numaralı oy
  bitişte gecikirse işçi, aynı N_e'li 2 numaralı oyu ondan önce sayabilirdi. Çift sayım olmazdı, ama "küçük numaralı geçerli oy sayılır"
  kuralı bozulurdu.
- **Çözüm:** sunucu, numarayı almadan önce işçinin de kullandığı (oylama, N_e) danışma kilidini (advisory lock) alır ve işlem bitene
  kadar tutar. Kilit tek yerdedir (`crates/db/src/locks.rs`). İspat doğrulanırken tutulmaz; farklı N_e'ler birbirini beklemez.
- **Kalan bilinen sınır:** neredeyse aynı anda varan iki oydan hangisinin önce numara alacağı ağa bağlıdır ("Aynı N_e'li iki oy").

### Panelin ek özellikleri — teknik (2026-12-17, planla onaylandı)
- **Yeni uç yok.** `GET /v1/admin/audit` iki isteğe bağlı süzgeç alır: `election_id` ve `action`. Bilinmeyen eylem 400'dür.
- **Ana sayfa:** uyarılar, imza bekleyenler, her oylamanın sıradaki tarihi. 24 saat içindeki kayıt kesimi ve imzasız oylama kökü uyarı
  verir. Okunamayan bilgi "sorun yok" sayılmaz, okunamadığı yazılır.
- **Zaman çizelgesi:** olanlar denetim kaydından, olacaklar geçerli takvimden gelir. Seçmenin yaptığı hiçbir şey burada da yoktur.
- **Arama ve filtre** tarayıcıda çalışır. Yönetim API'si en yeni 200 oylamayı verir; liste o sınırdaysa ekranda yazar.
- **Kopyalama:** ad, adaylar, resimler, ölçüt ve en çok seçmen sayısı gelir; tarih ve süreler gelmez, yeniden seçilir. Kaynak oylamanın
  taslağıdır. Taslağı olmayan (panelden kurulmamış) oylama bildirgesinden kopyalanır; resimlerin gelmediği yazılır.
- **Sonuç dosyaları** tarayıcıda ve yalnızca sonuç imzalandıktan sonra oluşur; resmî olmayan sayım dosya olarak dolaşmasın.
  - JSON: imzalı sonucun kendisi (`Signed<ElectionResult>`), yeni bir biçim değildir.
  - CSV: sıra, seçenek, oy; UTF-8 (BOM'lu), `;` ile ayrılır, Türkçe Excel doğrudan açar. Formül gibi başlayan adın önüne `'` konur.

### Cüzdan bilgisinin panelden girilmesi — kısmi karar (kullanıcı, 2026-12-17)
- **Bağlam:** Arweave ve Ethereum için cüzdan anahtarları bugün ayar dosyasıyla verilir. Proje sahibi paneli, oylama makinesine bağlanan
  yerel bir araç olarak görüyor ve cüzdanların panelden girilmesine sıcak bakıyor. Cüzdanlar az bakiyeli deneme cüzdanlarıdır.
- **Karar:** panel anahtarı yalnızca yazar; sonra yalnızca adresini ve bakiyesini gösterir, anahtarı hiçbir zaman göstermez.
- **Açık (karar verilmedi, Faz 13 planlanırken yeniden sorulur):**
  - anahtarın ana makinede nerede duracağı (öneri: `.env` yerine kendi 0600 izinli dosyası, ayarlarda yalnızca yolu);
  - panel başka bir makinedeyken bağlantının TLS ile korunması;
  - zamanlama (öneri: Faz 13).
- **Karara bağlandı (Faz 13, 2026-12-21):** "Cüzdan anahtarlarının yeri" ve "Anahtar yalnızca kurulum arayüzünden" (Faz 13).

## Faz 11 — 2026-12-17

### Ara katman ispatları — karar (kullanıcı)
- **Bulgu:** 32'den çok oylu (birden çok gruplu) oylamada Ethereum'daki birleşik ispat dışarıdan denetlenemiyordu. Birleştirme
  devrelerinin doğrulama anahtarı (verifier key), her katta iki gerçek ara ispattan kurulur; ara ispatlar ise yalnızca birleştiricinin
  diskindeydi. Faz 7'deki "zincirdeki paket doğrulamaya tek başına yeter" notu yalnızca tek gruplu oylamada doğrudur.
- **Seçenekler:** her kattan ilk iki ispatı yayımlamak (1.024 oyda 3,8 MB); bütün ara katmanları yayımlamak (25 MB); anahtarı programla
  dağıtmak; hiçbirini yayımlamayıp sınır olarak yazmak.
- **Karar:** Ethereum'da yalnızca son birleşik ispat durur (bütün katmanlar orada çok masraflı olur). Arweave'de son birleşik ispat,
  **bütün ara katmanlar** ve oy ispatları durur.
- **Sonucu:** birleşik ispatı denetlemek isteyen yalnızca her katın ilk iki ispatını indirir; isteyen bütün ağacı denetler. Ara ispatlar
  güvenilen veri değildir: anahtar kurulurken doğrulanırlar, bozuk örnekle anahtar kurulamaz.

### Doğrulayıcının iki yolu — karar (kullanıcı)
- **Web sayfası:** seçmenin kendi oyu, bütün oy ispatları (tam yeniden sayım) ve Ethereum'daki kayıt ile imzalı sonucun karşılaştırması.
  Birleşik ispatın matematiğini web sayfası denetlemez ve bunu yazar; **CLI denetler**. task.md'den sapmadır.
- **Tek oy ispatını aktarıcı üzerinden indirmek yapılmaz** (task.md'den sapma): toplu indirme, hangi oya bakıldığını zaten gizler.
- **`#` bilgisi:** N_e hiçbir ağ isteğinde yer almaz. Oylama kimliği, kayıtları bulmak için Arweave sorgusunda zorunlu olarak görünür.

### Ankette başkasının adına yanıt — karar (kullanıcı)
- **Sorun:** N_e'ler yayımlandıktan sonra, yalnızca N_e isteyen bir ankete herkes başkasının adına yanıt verebilirdi. Fiş de sahiplik
  kanıtı değildir: oylama sunucusu onu N_e'yi soran herkese verir.
- **Karar:** cihaz, N_e'nin arkasındaki `s`'yi bildiğini mevcut oy devresiyle yeniden ispatlar. Yanıt ispatın açık girdisidir. İspatın
  Fiat–Shamir başlangıcına ayrı bir bağlam konur (domain separation); yayımlanmış oy ispatı anket yanıtı, anket ispatı da oy olamaz.
- **Maliyet:** yanıt başına ~0,7 sn ve ~120 KB. Devre, oy verme akışı ve veri biçimleri değişmez.
- **Bilinen sınır:** anket toplamlarında oylama sunucusuna güvenilir; anket sonucun parçası değildir.

### CLI
- **`verifier-cli election <oylama kimliği> --admin-key <dosya>`:** yönetimin anahtarı zorunludur; sabitlenmemiş bir anahtarla denetim
  yalnızca "birisi imzalamış" der. Varsayılan denetim birleşik ispatı içerir; `--all-layers`, `--recount` ve `--receipt` denetim ekler.
- **Üç değerli sonuç:** geçti, kaldı (kayıt yanlış), denetlenemedi (okunamadı). Okunamayan kayıt hiçbir zaman "geçerli" sayılmaz; çıkış
  kodları 0, 1, 2 (girdi hatası), 3 (tam denetlenemedi).
- **Ethereum düğümünün adresi `ETH_RPC_URL` ortam değişkeninden okunur** (adreste erişim anahtarı olabilir); hiçbir mesajda görünmez.
  Fiş dosya olarak verilir; N_e komut satırına yazılmaz.
- **HTTP için `reqwest`** (kullanıcı onayladı; alloy üzerinden zaten ağaçtaydı). `http` yalnızca bu makineye; onun dışında `https`, sistemin
  sertifikalarıyla. İçerik imza ve ispatla denetlendiği için taşıma katmanına güvenilmez.
- **Yanlış yayıncı:** aynı etiketlerle başkasının yüklediği kayıtlar sayılmaz. Yönetimin imzaladığı iki farklı bildirge çelişkidir (kaldı).
- **`make e2e` grupları 2 oyluktur** (önceden 4): 4 grup ve üç birleştirme olur, kısa yol ile bütün katmanlar farklı ispatlar okur.
- **Bilinen sınır:** düğümün yanıtının zincirin kendisi olduğu ispatlanmaz (hafif istemci (light client) yoktur); düğüm kaydı saklayabilir, ama
  yönetimin imzasını taşıyan bir sonuç uyduramaz.

### Web doğrulayıcısı — teknik (PR 2)
- **Ayrı WASM paketi (`crates/verify-wasm`):** yalnızca `crates/verify`'ı içerir. Seçmenin paketi (`crates/wasm`) bu sayfaya girmez; sayfa sır
  tutmaz, ispat üretmez, rastgelelik istemez. Her oylama ayrı bir Web Worker'da denetlenir; yeni oylamada eski worker bütün belleğiyle biter.
- **Güvenilen tek şey sayfanın ayar dosyasındaki yönetim anahtarıdır** (`verifier-config.json`: anahtar, Arweave ağ geçidi, isteğe bağlı Ethereum
  düğümü, yeniden sayım sınırı). Sayfa anahtarın SHA-256 parmak izini gösterir; okuyan onu güvendiği bir kaynakla karşılaştırır. Dosya her
  ziyaretçiye gider: düğüm adresinde erişim anahtarı olmamalıdır.
- **CSP:** bağlantı yalnızca sayfanın kendisine, ağ geçidine (https ise alt alan adlarına da: arweave.net öğeleri kendi alt alan adından verir) ve
  düğüme. İstekler çerezsiz, yönlendiren adres göndermeden ve tarayıcı önbelleğine yazmadan yapılır. HTTP kuralları verifier-cli'ınkilerle aynı
  (yalnızca 200 yanıttır, 202 "henüz hazır değil"dir; geçici hatada iki tekrar; boyut ve süre sınırı; mesajlarda adres yok).
- **`/verify#e=…&n=…`:** `#` kısmı sunucuya hiç gitmez; sayfa onu okur okumaz `history.replaceState` ile adres çubuğundan ve geçmişin o
  kaydından siler. Alana yapıştırılan bağlantı da okununca silinir. **Bilinen sınır:** tarayıcının kendi ziyaret geçmişi ilk açılan adresi
  saklayabilir; bu, sayfanın denetiminde değildir.
- **Yeniden sayım:** oy başına ~120 KB. 10 MB'a kadar (~80 oy) kendiliğinden başlar, daha büyükte indirilecek boyutu söyleyen bir düğmeyle.
  Yeniden sayım yapılmadan sayfa "geçerli" demez: "kayıtlar tutarlı, oyların ispatları henüz denetlenmedi" der.
- **Birleşik ispat sayfada denetlenmez** (anahtarı türetmek ~2,4 GB bellek ister); sayfa bunu yazar ve verifier-cli komutunu gösterir.
- **Geliştirme:** `devtool verifier-config` (yalnızca ArLocal ve Anvil) ve `devtool voter-config --verifier <adres>` (seçmen uygulamasındaki
  bağlantı). `make e2e-web` ve `make demo` sayfayı `VERIFIER_WEB_PORT`'ta (3002) sunar; servisler kapanınca sayfa açık kalır.
- **Demo sayfası 3004'e taşındı:** 3002 `.env.example`'da baştan beri doğrulayıcının portuydu.
- **Tarayıcı testleri için açık kayıtlar** (`crates/verify/examples/records_fixture.rs`): `crates/verify` testlerindeki bellek içi oylama, HTTP
  üzerinden; arkada servis yoktur.

### Anket — teknik (PR 3)
- **Anket ispatı** (`zkv_circuits::stark::prove_survey`): oy devresi aynen; Fiat–Shamir başlangıcı (transcript) boş değil,
  `ZK-PQC-VOTING-V1-SURVEY` etiketinin baytları ve yanıt (1 = onay, 2 = itiraz) ile başlar. Bu, kütüphanenin kendi `StarkConfig`
  başlangıcıyla yapılır; devre, parametreler ve güvenlik tahmini oy ispatınınkidir. Açık girdideki oy hep 0'dır: anket kimin yanıt
  verdiğini ispatlar, nasıl oy verdiğini değil.
- **Uçlar:** `POST /v1/survey` (yalnızca aktarıcıdan; ağ geçidinin izin listesine eklendi) ve `GET /v1/elections/{id}/survey`
  (yalnızca toplamlar). İkisi de sonuç `final` olunca açılır; yanıt yalnızca sayılmış N_e için kabul edilir.
- **İspatı sunucu doğrular, işçi değil** (oylama sunucusundaki "ispatları işçi doğrular" kuralının tek istisnası): anket sonucun parçası
  değildir ve ispatı doğrulanmayan yanıt hiç saklanmamalıdır. Aynı anda en çok 2 doğrulama; fazlası 5 sn'ye kadar sırasını bekler, sonra "meşgul" alır. Doğrulanan yanıt
  `INSERT … ON CONFLICT DO NOTHING` ile yazılır: ilk geçerli yanıt kesindir, sonraki geçerli yanıt hangisinin geçerli olduğunu öğrenir
  (yalnızca o N_e'nin sahibi).
- **Cihaz anketi saklamaz:** şifreli kaydın biçimi değişmez (değişseydi eski kayıtlar açılmazdı). Sayfa kapanırsa seçmen yeniden yanıt
  verir; sunucu ilk yanıtı söyler. Yanıt yalnızca kendi oyu ya da "aynı N_e ile başka oy sayıldı" durumundaki cihazdan verilebilir.
- **Panel** toplamları sonuç ekranında gösterir (`GET /v1/admin/elections/{id}/tally` yanıtında `survey`); itiraz varsa uyarır.
- **devtool:** sayılan her sahte seçmen yanıt verir (her dördüncüsü itiraz); üç hile denemesi (başkasının N_e'si, değiştirilmiş yanıt,
  yayımlanmış oy ispatı) reddedilmeli; ikinci yanıt ilkini değiştirmemeli; yayımlanan toplamlar yanıtlara eşit olmalı (misafir seçmen
  bir onay ekleyebilir).

### Ek ispat profili — karar (kullanıcı, 2026-12-18)
- **Soru:** Faz 11'in sonunda, 2026-12-16'da ertelenen ikinci ispat profili. Seçenekler: standart-128 (BabyBear⁵, 128,4 bit tahmini,
  ~64 kuantum sezgisel, ispat ~128 KiB) · yüksek (BabyBear⁸, 62 sorgu, 200,4 bit tahmini, 108,8 kanıtlanabilir, ~100 kuantum sezgisel,
  ispat ~232 KiB) · gelecek çalışma.
- **Karar: ek profil BabyBear⁸, yüksek hash biti hedefiyle.** Mevcut profil (BabyBear⁴ + birleştirme) aynen kalır.
  - **Birleşik ispat yok** (BabyBear⁸ hiding ispatları sabitlenmiş Plonky3-recursion ile birleştirilemiyor). **Ethereum'a ispat yazılmaz;
    yalnızca N_e kaydı** (`NullifierRegistry`) kullanılır.
  - **Bütün oy ispatları yine Arweave'e** yüklenir. **Sayım, ispatlar tek tek doğrulanarak** yapılır (tam yeniden sayım); bu, sayımın ve
    bağımsız doğrulamanın kendisidir.
  - **Hash'ler ispata eşlik eder:** 12 elemanlı özet (~185 bit çakışma) 200 biti keserdi; genişlik-32 Poseidon2 (sabitlenmiş
    `p3-baby-bear`'da `default_babybear_poseidon2_32` var) ve 13–16 elemanlı özet hedeflenir (~200–247 bit çakışma). STARK'ın iç katmanı
    (Merkle taahhütleri, sponge, Fiat–Shamir) da aynı kapasiteye çıkar.
- **Gerekçe:** 2026-12-16 kaydına göre evet cevabı Faz 12'den önce ayrı bir faz demektir; Faz 12 ölçümleri ve Faz 14 iki profili birlikte
  kapsar. Kuantum düzeyi yine sezgiseldir ve 128'e ulaşmaz (BabyBear⁸ ~248 bitlik alan); hedef klasik payı büyütmektir.
- **Faz başında sorulacaklar** (geri alması pahalı biçim kararları): özetin eleman sayısı ve Merkle düğümünde alan ayırma etiketi;
  N_e'nin `bytes32`'ye sığmaması (sözleşmeye SHA-256(N_e) mi); bildirge sürüm 3'teki profil alanı; imzalı sonucun nerede durduğu (Ethereum'a
  yalnızca N_e gidiyor); FRI parametreleri (sorgu sayısı, batch grinding) ve kanıtlanabilir değer; iç katman için genişlik-32 Poseidon2 mi
  Plonky3'ün SHA-256 paketi mi (yeni bağımlılık, onay ister); Poseidon2'nin 2025–2026 kriptanalizine göre tur sayılarının yeterliliği
  (o sırada bir kaynak araştırması da yapılıyor). Eski adı "standart-128" olan bu profil, o fazda adlandırılır.
- **Ethereum'un neden yalnızca N_e aldığı, sayılarla:** bütün oy ispatlarını zincire yazmak 1.024 oyda ~243 MB, Osaka'da ~53,5 milyar gas
  (1 gwei'de ~53 ETH), Amsterdam'da ~380 milyar (~380 ETH); varsayılan profilin paketinin ~650 katı. Maddi açıdan uygulanabilir değil.
  İki profilin gerekçesi ve sınırları: [`proof-profiles.md`](proof-profiles.md).
- **Kaynak araştırmasının sonucu (2026-12-18):** profilin ölçütü kanıtlanabilir bittir, tahmini değil. BabyBear⁸ bugün 108,8 kanıtlanabilir
  bit; ~75 sorguyla ~128'e ulaşılabileceği tahmin edilir (faz başında `p3-security` ile doğrulanır). Tahmini 200,4 bit, 2025–2026'da
  çürütülen yakınlık varsayımlarının yerine konan daha zayıf bir varsayıma dayanır ve ikincil göstergedir. Plonky3'ün Poseidon2 tur sayıları
  her genişlikte 128 bit içindir: geniş özet yalnızca genel çakışma sınırını yükseltir, uçtan uca iddia 128'i aşmaz. Kuantum değerini yarıya
  indirmek, QROM'da kanıtlanmış en kötü durumdur (Chiesa–Manohar–Spooner); README'deki "sezgisel" ifadesi profil fazında düzeltilir.

## Faz 11b — 2026-12-18

BabyBear⁸ ispat profili ("Ek ispat profili" kararının fazı). Faz 12'den önce gelir; Faz 12–15'in numaraları ve atıfları değişmez.
Dallar `faz-11b-<kısa-ad>`, beş PR: kararlar ve belgeler; çekirdek ve devreler; biçimler ve servisler; doğrulayıcılar ve arayüzler;
ölçüm ve kapanış. Kaynak raporlar: [`2026-12-18-babybear8-profil-karari.md`](../reports/2026-12-18-babybear8-profil-karari.md),
[`2026-12-16-sha256-ve-nist-kategorileri.md`](../reports/2026-12-16-sha256-ve-nist-kategorileri.md) (kaynak bağlantıları denetlendi;
ham notlar yerel kalır).

### Faz başı denetimleri (2026-12-18)
- main'in CI'ı yeşil (`1337134`: ci, e2e, guard).
- Plonky3-recursion PR #484 açık, birleştirilmedi; upstream'in son commit'i hâlâ sabitimiz `3a69ba6`. Yükseltilecek sürüm yok.

### Faz 11'in açık işlerinin yeri — karar (kullanıcı, 2026-12-18)
- **Dependabot #26/#27** (`services/arweave-writer`: `arweave` 1→3, `bs58` 5→6, büyük sürüm): **Faz 14'ün başında** incelenir; turbo-dev
  orada çalıştırılır. PR'lar o zamana dek açık kalır.
- **PR #484'ün belge işi:** bu fazda (aşağıda, "PR #484").
- **Recursion sabitinin yükseltilmesi:** upstream #484'ü birleştirince, proje sahibinin onayıyla; birleştirmenin yeniden ölçümü Faz 12'de.
  #484'ün durumu her faz başında denetlenir.

### Profilin adı ve başlık değeri — karar (kullanıcı)
- **Seçenekler:** "kanıtlanabilir-128" · "yüksek" · teknik ad.
- **Karar: teknik ad.** Profiller **BabyBear⁴ + birleştirme** (kodda `BabyBear4`, varsayılan) ve **BabyBear⁸** (kodda `BabyBear8`). Panelin
  profil seçiminde ve doğrulayıcıda kısa bir açıklama metni durur. Eski "standart-128" ve "yüksek" adları bırakılır.
- **Başlık değeri kanıtlanabilir bittir:** ispatlarda 128 bit kanıtlanabilir (kategori 1'e denk hedef), hash'lerde 128 bit (kategori 2'ye
  denk hedef). Tahmini değer (~225 bit) yalnızca ikincil göstergedir ve varsayımının adıyla yazılır (Diamond–Gruen "random words",
  ePrint 2025/2010). "NIST uyumlu" ya da "onaylı" denmez.

### FRI parametreleri — karar (kullanıcı)
`p3-security =0.9.0-rc.2` ile hesaplandı (`security.rs`'in `estimate` işlevi; BabyBear⁸, hiding, 8 rastgele kod sözcüğü, ρ = 1/8,
arity 8, 16 bit sorgu grinding'i). Oy (327 sütun, 380 kısıt) ve izin (334 / 409) AIR'lerinde ve genişlik-32 satırları için konan daha
geniş bir biçimde (700 / 900) aynı düşük derece testi değerleri çıktı: kanıtlanabilir değeri bu terim bağlar ve AIR biçimine bağlı değildir.

| Sorgu | Kanıtlanabilir (bağlayan: düşük derece testi) | Tahmini (bağlayan terim) |
|---|---|---|
| 62 (eski "yüksek") | 108,8 | 200,4 (sorgu) |
| 72 | 123,8 | 225,3 (batch birleştirme) |
| 75 | 128,3 | 225,3 |
| **76** | **129,8** | 225,3 |
| 80 | 135,8 | 225,3 |

- Kanıtlanabilir değer sorgu başına ~1,5 bit artar (Johnson bölgesi, ρ = 1/8). **Batch grinding** onu değiştirmez; yalnızca tahmini değeri
  232,2'ye çıkarır (bağlayan terim katlama olur). Blowup 16'da sorgu başına ~2 bit (62 sorguda 139,8), ama iki kat LDE. Sorgu grinding'ini
  20/24 bite çıkarmak 72 sorguda 127,8/131,8 verir; tarayıcıda 2^20–2^24 hash ister.
- **Karar:** ρ = 1/8, **76 sorgu**, 16 bit sorgu grinding'i, batch grinding kapalı, arity 8, 8 rastgele kod sözcüğü. Kanıtlanabilir 129,8,
  tahmini 225,3. Yarılanmış (kuantum) değerler ~65 ve ~113. Geniş devrelerin gerçek biçimiyle (PR 2) tahmini değer **224,5**
  (yarılanmış ~112); kanıtlanabilir değer biçimden bağımsız, 129,8.
- **Gerekçe:** 128'in üstünde ~2 bitlik en küçük pay; batch grinding başlık değerine bir şey katmadan ispatçıya iş ekler. İz yüksekliği
  koşulu (`2 · (sorgu + 8) ≤ 256`) 76 sorguda tutar.

### Devre içi hash — karar (kullanıcı)
- **Seçenekler:** 15 eleman + Merkle etiketi (~231,8 bit genel çakışma, 60 bayt) · 16 eleman, etiketsiz (~247,3, 64 bayt) · 13 eleman +
  etiket (~200,9, 52 bayt). Cebirsel iddia hepsinde 128 bittir.
- **Karar:** genişlik-32 Poseidon2 (`default_babybear_poseidon2_32`), **15 elemanlı özet**, **Merkle düğümünde alan ayırma etiketi**.
  Düzen: `[0..15]` birincil girdi, `[15..22]` oylama_id, `[22..31]` oy ya da sıfır, `[31]` etiket; Merkle düğümü `sol 15 ‖ sağ 15 ‖ 0 ‖
  MERKLE`. s aynı 32 baytlık tohumdan, aynı türetmeyle 8 elemandır (24 kelime değişmez). oylama_id 7 eleman kalır.
- **Tur sayıları değişmez:** Plonky3'ün (8 tam, 30 kısmi) değeri 128 bit için hesaplanmıştır. Ek tur kendi sabitlerimiz, yani kendi
  kriptografimiz olurdu; Poseidon1 BabyBear için genişlik 32'de yok. ePrint 2026/306'nın gövdesi okunamadığı için genişlik 32'de kaç tur
  atlandığı doğrulanamadı; belgelerde açıkça yazılır.
- **Gerekçe:** her hash etiketli olur ve sabit derinlik gerekçesine dayanmaz (özgün talimattaki "Merkle düğümüne etiket" isteği); 128'in
  çok üstündeki genel sınırlar arasındaki fark ispat boyutunu ölçülebilir biçimde değiştirmez.

### Tuz (salt) — bulgu ve karar (kullanıcı)
- **Bulgu:** `MerkleTreeHidingMmcs`'in belgesine göre yaprak başına tuz elemanı sayısı × eleman boyu (~30,9 bit) hedef güvenliğe ulaşmalı.
  Varsayılan profilin 4 tuzu **123,6 bit**, 128'in altında (taahhüdün gizlilik payı). Varsayılan profil değişmez; bilinen sınır olarak
  [`proof-profiles.md`](proof-profiles.md)'ye yazılır.
- **Seçenekler:** 5 (154,5 bit) · 8 (247,3 bit; ispata ~2,7 KB, ~%1) · 4.
- **Karar: 5 eleman.** 8'in pratik bir kazancı yok: sistemin tavanı 128 bittir.

### STARK'ın iç katmanı — karar (kullanıcı)
- Merkle taahhütleri, yaprak sponge'u ve Fiat–Shamir sorgucusu. Recursion olmadığı için devre dostu olması gerekmez.
- **Karar: üçü ölçülür, seçim ölçümle sorulur:** genişlik-32 Poseidon2 (oran 16 / kapasite 16), SHA-256 (`p3-sha256 =0.9.0-rc.2`,
  MIT/Apache-2.0, `sha2 0.11` zaten ağaçta; ölçüm için yeni doğrudan bağımlılık onaylandı) ve BLAKE3 (`p3-blake3`, kilit dosyasında var).
  Seçilmeyenlerin bağımlılığı çıkarılır. 256 bit çıktılı bayt hash'i genel çakışmayı 128'de keser; bu, profilin tavanıdır. Bayt hash'i
  uygulama hash'i (Poseidon2) ile transkript hash'ini de ayırır (ePrint 2025/118).
- **Ölçüm ve seçim:** aşağıda, "STARK'ın iç katmanı — ölçüm ve karar".

### Kayıt anahtarı — karar (kullanıcı)
- **Soru:** genişlik-32 hash'le K farklı çıkar; yeni profilin oylamaları için e-Devlet geniş K'yi de bilmeli. Kullanıcı, birleştirilmeyen
  kayıt tarafını bütün profillerde en yüksek düzeye çıkarmayı da sordu.
- **Değerlendirme:** 1. ispatın çıktısı C_e, 2. ispatın ağacının yaprağıdır ve iki ispatı aynı s'ye bağlar. Varsayılan profilde oy ispatı
  birleştirildiği için C_e genişlik-16 hash'le hesaplanmak zorunda. Kayıt tarafı her profilde geniş olsaydı varsayılan izin devresi iki
  genişliği birden taşırdı (~950 sütun, izin ispatı tahminen ~400–550 KB) ve varsayılan profilin toplam düzeyi yine değişmezdi (zayıf halka
  oy ve birleşik ispat).
- **Karar:** kayıt isteği aynı s'den **iki K** taşır; e-Devlet iki ayrı imzalı onay döner ve uygunluk ağacını oylamanın profiline göre kurar.
  Varsayılan onayın biçimi değişmez.

### Bildirge sürüm 3 — karar (kullanıcı)
- **Karar:** `format_version` 3, `proof_profile: BabyBear4 { group_size } | BabyBear8`; grup boyu yalnızca birleştirmeli profilde. Sürüm 2
  reddedilir (Faz 10'daki 1→2 emsali); geliştirme verisi sıfırlanır (sıfırlama önce sorulur).

### Zincir — karar (kullanıcı)
- **N_e:** `NullifierRegistry`'ye **SHA-256(N_e)** yazılır, SHA-256 değerine göre artan sıralı; sözleşme arayüzü ve gas aynı. Zincirdeki
  teklik SHA-256'nın çakışma düzeyine (128 bit, kategori 2'ye denk) iner; profilin tavanıyla tutarlı. Veritabanı ve Arweave tam N_e'yi
  tutar. Seçenek "iki bytes32" yeni sözleşme işlevi ve ~2 kat gas isterdi.
- **İmzalı sonuç:** Arweave'e ve **Ethereum'a**: ispatsız sonuç paketi (`ChainPacket` sürüm 2), mevcut `ProofRegistry`/`SSTORE2Store`
  yoluyla. Tahmini maliyet ~4 KB için ~0,9 M gas (Osaka) / ~6,2 M gas (Amsterdam), 1 gwei'de ~0,001 / ~0,006 ETH (hesap, ölçüm değil).
  Sonucun ikinci değişmez kopyası. "Ek ispat profili" kararındaki "Ethereum'a ispat yazılmaz" kuralı korunur.

### PR #484 — bulgu ve karar (kullanıcı)
- **Durum:** Plonky3-recursion'daki açık PR #484, hiding Merkle taahhüdü kullanan ispatların devre içi doğrulamasında tuzlu yaprakların
  katsayılarını yalnızca paketli toplamlarıyla kısıtlayan bir boşluğu kapatır. Sabitimiz `3a69ba6` etkilenir ve birleştirme devresi tam bu
  yolu kullanır (BabyBear⁴, tuzlu yapraklar). Birleşik ispatın 90,2 / 74,0 bitlik değerleri devrenin tam kısıtlı olduğu varsayımıyla
  hesaplandı. Somut bir sahte ispat gösterilmedi; tehdit kötü niyetli ya da ele geçirilmiş bir birleştiricidir.
- **Etkilenmeyenler:** doğrulama işçisi (her oy, doğal doğrulayıcı), `verifier-cli --recount`, web doğrulayıcısının yeniden sayımı ve
  BabyBear⁸ profili (birleştirme yok).
- **Bulgu (2026-12-18):** yönetimin sonucu imzalamadan önceki denetimi (`admin-cli` → `verify_result`) oyları tek tek değil, birleşik ispat
  zinciriyle doğruluyor; yani bu yola dayanıyor.
- **Karar:** bilinen sınır olarak belgelenir (README, [`proof-profiles.md`](proof-profiles.md), verifier-cli ve verifier-web README'leri);
  `verifier-cli --recount` önerilen yoldur ve CLI, yeniden sayım yapılmadığında bunu söyler; ayrıca **yönetimin imza öncesi denetimine
  tam yeniden sayım eklenir**, iki profilde (Faz 11b, 4. PR). Düzeltme, upstream birleştirince sürüm yükseltmesiyle alınır.

### Kuantum değerlerinin ifadesi — karar
- README'deki "sezgisel" ifadesi düzeltildi: ispatlarda kuantum değeri sağlamlık bitlerinin yarısıdır; bu, kuantum rastgele kâhin
  modelinde (QROM) Fiat–Shamir ile derlenen STARK'lar için kanıtlanmış en kötü durumdur (Chiesa–Manohar–Spooner, ePrint 2019/834).
  Grover iyi paralelleşmediği için pratikte karamsardır.

### STARK'ın iç katmanı — ölçüm ve karar (kullanıcı, 2026-12-18)
Rapor: [`2026-12-18-babybear8-ic-katman.md`](../reports/2026-12-18-babybear8-ic-katman.md). Oy ispatı, derinlik 10, ortanca:

| | WASM ispat / doğrulama | AVX2, 8 / 1 iş parçacığı | Boyut |
|---|---|---|---|
| BabyBear⁴ (karşılaştırma) | 504 / 8,4 ms | 30 / 85 ms | 122 KB |
| BabyBear⁸ + Poseidon2-32 | 1.235 / 31,8 ms | 72 / 172 ms | 443 KB |
| BabyBear⁸ + SHA-256 | 242 / 7,4 ms | 25 / 39 ms | 400 KB |
| BabyBear⁸ + BLAKE3 | 188 / 5,1 ms | 22 / 38 ms | 400 KB |

- **Karar: SHA-256.** NIST standardı (FIPS 180-4) ve kategori 2'nin referans hash'i; iç katmanda cebirsel hash kalmaz, transkript
  uygulama hash'inden ayrılır. BLAKE3'ten tarayıcıda ~55 ms yavaş, native'de eşit (SHA-NI).
- Merkle düğümü tam SHA-256'dır (`CompressionFunctionFromHasher`, dolgusuyla); `p3-sha256`'nın dolgusuz sıkıştırma işlevi
  (`Sha256Compress`) daha hızlıdır ama FIPS 180-4'teki hash değildir, kullanılmaz. Yaprak: satırın alan elemanları bayt olarak
  (`SerializingHasher`); sorgucu: transkriptin baytları üzerinde SHA-256 (`SerializingChallenger32` + `HashChallenger`).
- `p3-sha256 =0.9.0-rc.2` doğrudan bağımlılık olarak kalır (MIT OR Apache-2.0; `sha2 0.11` zaten ağaçtaydı). `p3-blake3` doğrudan
  bağımlılık değildir (kilit dosyasında başka bir paket üzerinden durur).
- Toplam düzey `min(129,8 kanıtlanabilir, 128) = 128` bit: SHA-256'nın çakışma direnci profilin tavanıdır.
- **Bulgu:** BabyBear⁸ ispatı ~400 KB; OHTTP istek kovası (320 KiB) ve BabyBear⁴'ün `MAX_PROOF_BYTES`'ı buna yetmez. BabyBear⁸ için
  `MAX_PROOF_BYTES` 512 KiB; OHTTP sınıfı PR 3'te.

### Çekirdek ve devreler — teknik (PR 2)
- **Hash takımı** (`zkv_core::suite`): `Narrow` (genişlik 16, 8 eleman, etiketsiz düğüm) ve `Wide` (genişlik 32, 15 eleman, etiketli
  düğüm). Merkle ağacı ve devrelerin satır programı takıma göre geneldir; dar takımın değerleri `poseidon2` modülünün değerleriyle aynıdır
  (test), AIR biçimleri (327/380, 334/409) ve sabitlenmiş değerler değişmedi. Her profilin değerleri kendi türündedir
  (`WideDigest`, `derive::wide`): bir profilin değeri ötekinin yerine geçemez.
- **s** her iki profilde aynı 8 elemandır (aynı tohum, aynı türetme, aynı 24 kelime); geniş takımda sıfırla doldurulur.
- **Serbest hücreler:** geniş takımın dar takımda olmayan girdi hücreleri (s'nin dolgusu, oylama kimliğinden sonraki sıfırlar, düğümün
  sıfırı ve etiketi) devrede tek tek kısıtlanır. Olumsuz test her birini, permütasyonu dürüstçe yeniden hesaplayarak dener; kısıt
  olmasaydı aynı s için ikinci bir N_e verilebilirdi.
- **Geniş devreler:** oy AIR'i 640 sütun / 732 kısıt, izin 647 / 777; derece 3, 2⁸ satır (iz yüksekliği koşulu 76 sorguda tutar).
- **İkili kodlama:** özetler `serde`'de sabit uzunlukta bayt demeti olarak yazılır (serde 32 baytın üstündeki dizileri desteklemez);
  postcard çıktısı dar özet için değişmedi (test).
- **Güvenlik hesabı:** `security::BABYBEAR8` ispatı üreten yapılandırmaya (`stark_bb8`) testle bağlıdır.
- **Ölçüm düzeneği:** `reports/2026-12-18-babybear8-ic-katman/tools/` yalnızca ölçüm içindir; ürün kodu ve workspace üyesi değildir, üç
  katmanlı `e00a4df` commit'inde derlenir.

### PR 3'ün bölünmesi — teknik (2026-12-18)
PR 3 (biçimler ve servisler) yaklaşık 45 dosyaya dokunduğu için ikiye bölündü: **3a** biçimler (`faz-11b-bicimler`), **3b** BabyBear⁸'in
servis yolu (`faz-11b-servisler`). Faz altı PR'dır; PR 4 ve 5 aynen kalır.

### Biçimler — teknik (PR 3a)
- **Bildirge sürüm 3:** `group_size` alanı kalktı, yerine `proof_profile` geldi: `BabyBear4 { group_size }` ya da `BabyBear8`. JSON'da
  `"proof_profile": {"babybear4": {"group_size": 32}}` ya da `"proof_profile": "babybear8"`. Sürüm 2 ilk bayttan reddedilir.
  Panelin taslakları profil seçimi gelene dek (PR 4) BabyBear⁴'tür; birleştirici bir BabyBear⁸ oylamasını yeniden sayım işi gelene dek
  (PR 3b) `profile_not_aggregated` ile reddeder.
- **BabyBear⁸ iletileri** (`statement::wide`): kayıt onayı, uygunluk kökü, izin, oylama kökü, fiş ve sonuç, geniş değerlerle; her biri
  kendi alan etiketiyle imzalanır (`zk-pqc-voting/v1/bb8/<amaç>`). Dar iletiler ve etiketleri değişmedi.
- **Zincir paketi sürüm 2** (`ResultPacket`): yalnızca imzalı geniş sonuç (~3,4 KB). Her profilin okuyucusu ötekinin paketini ilk
  bayttan reddeder.

### Servisler — teknik (PR 3b)
- **API:** BabyBear⁸ gövdeleri `zkv_api::wide`'dadır. Bir uç iki profilin gövdesini `Profiled<dar, geniş>` ile okur (serde
  `untagged`); 64 ve 120 karakterlik hex aynı alana uymadığından bir gövde iki türe birden uymaz. Uç, oylamanın bildirgesindeki profile
  bakar; öteki profilin gövdesi `400` ve "the request is not of this election's proof profile" ile reddedilir (taahhüt, durum, oy, anket,
  oylama kökü, e-Devlet izni).
- **Kayıt:** istek iki K taşır (`registration_key`, `registration_key_wide`); e-Devlet ikisini saklar (geniş K da tekil) ve iki imzalı
  onay döner; cihaz ikisini de denetler. Geniş K'si olmayan eski kayıt (yalnızca geliştirme verisi) BabyBear⁸ ağacına girmez.
- **Veritabanı:** `voting/0008` ve `edevlet/0004` göçleri özet sütunlarını 32 ya da 60 bayta, yaprak dizilerini 32'nin ya da 60'ın katına
  açar. Arweave'de oy ispatının `Proof-Id`'si 120 hex karakterlik geniş N_e'dir.
- **Fiş taahhüdü (BabyBear⁸):** `acc = 0`, N_e'ye göre artan sırayla her (N_e, oy) için `acc = compress₃₂(acc, fiş_yaprağı₃₂(N_e, oy))`;
  dar profilinkiyle aynı yapı (`zkv_circuits::receipts::wide_receipt_commitment`).
- **Sayım (birleştirici):** BabyBear⁸ oylamasında `aggregate` işi birleştirme yerine **yeniden sayım** yapar: saklanan her oy ispatı
  `stark_bb8` ile tek tek doğrulanır (biri tutmazsa iş `invalid_ballot` ile durur, hiçbir şey yazılmaz), sayım ve fiş taahhüdü
  hesaplanır, yeniden kurulan liste Arweave'deki `ballot-list` öğesiyle (SHA-256) karşılaştırılır. Sonuç klasörü: `manifest.bin`,
  `voting-root.bin`, `ballot-list.bin` ve oy varsa `nullifiers.bin` (her N_e'nin SHA-256'sı, artan); ispat yoktur.
- **Zincir yazımı:** klasördeki imzalı sonuç listeninkiyle (sayım, oy sayısı, fiş taahhüdü) ve `nullifiers.bin` listenin SHA-256
  kaydıyla aynı değilse hiçbir şey gönderilmez. Paket `ResultPacket` (sürüm 2); aynı sözleşmeler. Zincir okuyucusu iki sürümü de çözer
  (`AnyPacket`, ilk bayta göre). Paket Arweave'e yine `aggregate-proof` türüyle girer (tür adı korundu; bu profilde içinde ispat yoktur).
- **OHTTP kovası:** ölçülen oy ispatı ~400 KB (SHA-256 iç katmanı), JSON'da base64 ile ~535 KB; izinle bir kovayı (320 KiB) aşar.
  BabyBear⁸ oylamasında cihaz **her** isteği (durum sorgusu dahil) **2 kovaya** (640 KiB) dolgular (`BABYBEAR8_REQUEST_BUCKETS`,
  `encode_request_padded`): profil içinde bütün istekler yine aynı boydadır. Aktarıcı profili öğrenir; profil imzalı bildirgede zaten
  açıktır. Yaklaşık 485 KB'a kadar ispat iki kovaya sığar (test 450 KB ile denetler); `MAX_PROOF_BYTES` (512 KiB) sınırına yakın bir
  ispat üç kova alır ve kabul edilir, ama boyu ayırt edilir. Cihazların bu dolguyu kullanması PR 4'tedir.
- **PR 4'e kalanlar:** devtool `scenario full --profile babybear8`, `make e2e`'nin profil seçeneği ve `e2e.yml` işi, cihazın BabyBear⁸
  ispatı ve dolgusu, yönetimin geniş kökleri imzalaması (admin-cli), doğrulayıcıların BabyBear⁸ yolu. Plan bunların bir kısmını PR 3'e
  koymuştu; cihaz ve yönetim aracı olmadan senaryo kurulamadığından taşındı.

### PR 4'ün bölünmesi — teknik (2026-12-19)
PR 4 (doğrulayıcılar ve arayüzler) iki faz altı PR'a bölündü; seçmen cihazı (`crates/wasm`, ~1.100 satır) bütünüyle dar profile göre
yazılmış, devtool'un kendi cihazı ve ~1.600 satırlık senaryosu var. PR 5 aynen kalır.
- **4a, `faz-11b-dogrulama`:** `crates/verify`'ın BabyBear⁸ yolu, verifier-cli ve verifier-web, admin-cli'nin geniş kökü ve sonucu
  imzalaması, imza öncesi tam yeniden sayım (iki profilde), "NIST uyumlu" kuralının belgeleri, BabyBear⁸'de ayrı ispatların boyutu.
  Uçtan uca sınama sentetik ama gerçek imzalı ve gerçek ispatlı kayıtlarla yapılır.
- **4b, `faz-11b-arayuzler`:** cihazın ve seçmen uygulamasının BabyBear⁸ ispatı ve 2 kovalık dolgusu, admin-api taslaklarında ve
  admin-web sihirbazında profil seçimi, devtool `scenario full --profile babybear8`, `make e2e`'nin profil seçeneği, `e2e.yml` işi ve
  bunların tarayıcı testleri. Cihazın yerel kasa biçimi değişeceği için 4b'nin başında sorulur.

### "NIST uyumlu" ifadesi — kural (kullanıcı, 2026-12-19)
- **Kural:** "NIST uyumlu" yalnızca gerçekten bir NIST standardını karşılayan parça için denir ve standardın adı yazılır: ML-DSA-65 →
  FIPS 204, ML-KEM-768 → FIPS 203, SHA-256 → FIPS 180-4, SHA-3 → FIPS 202. Uyulan protokoller de yazılabilir (OHTTP RFC 9458, BHTTP
  RFC 9292, TLS 1.3 RFC 8446); bunlar IETF standardıdır, NIST'in değil.
- STARK, FRI, Poseidon2 ve BabyBear için NIST standardı yoktur; orada "NIST kategori N'ye denk hedef" ifadesi kalır.
- **Algoritma uyumu** (FIPS 203/204/180-4/202) ile **FIPS 140-3 modül doğrulaması** (CMVP) ayrı tutulur: ikincisi yalnızca FIPS kipinde
  doğrulanmış bir modül gerçekten kullanılıyorsa yazılır. NIST güvenlik kategorileri de ayrı bir kavramdır.
- Hibritlerde (TLS X25519MLKEM768, OHTTP X-Wing) yalnızca ML-KEM bileşeni FIPS 203'tür.
- Her iddia koddan ve kütüphaneden doğrulanarak yazılır (hangi kütüphane, hangi parametre seti). Liste: README "Güvenlik düzeyleri" ve
  [`proof-profiles.md`](proof-profiles.md).
- **Gerekçe:** önceki genel yasak ("NIST uyumlu deme") imza, KEM ve hash katmanlarının gerçek uyumunu gizliyordu. Faz 11b'nin ilk
  talimatındaki "NIST uyumlu deme" satırının yerini alır.
- **Koddan doğrulanan liste (PR 4a):** README "Uyulan standartlar". Doğrularken çıkan üç düzeltme: SHA3-256 kütüphanede var ama
  protokolde kullanılmıyor (README tablosundan çıkarıldı); Ethereum adreslerinin Keccak-256'sı FIPS 202 değildir; aws-lc-rs FIPS kipi
  olmadan derlenir (`aws-lc-sys`), bu yüzden FIPS 140-3 iddia edilmez.

### Doğrulayıcıda BabyBear⁸ — teknik (PR 4a, 2026-12-19)
- **`crates/verify`:** BabyBear⁸ oylamasında birleşik ispat denetimi yoktur; tam yeniden sayım zorunludur ve çalışmadan hüküm
  "tam denetlenemedi" kalır (`Report::recount_required`, `lacks_recount`). Ethereum'daki ispatsız sonuç paketi (sürüm 2) Arweave'dekiyle,
  imzalı geniş sonuç da listeyle karşılaştırılır (sayılar, oylar, listenin sırasıyla katlanan geniş fiş taahhüdü). N_e kaydı her geniş
  N_e'nin SHA-256'sıdır, artan sırada. Seçmenin kendi oyu 120 hex basamaklı N_e ile ya da geniş fişle aranır; öteki profilin uzunluğu
  "bozuk bağlantı"dır. Öteki profilin kayıtları "bozuk" sayılır.
- **verifier-cli `election`:** BabyBear⁸'de `--recount` olmadan da yeniden sayar; profil adını yazar. `--recount` uyarısı yalnızca
  BabyBear⁴'te çıkar.
- **verifier-web:** profil adı ve kısa açıklaması (Türkçe ve İngilizce); yeniden sayım çalışmadan özet "kayıtlar tutarlı, oyların
  ispatları henüz denetlenmedi"dir ve BabyBear⁸'e özgü metinle yeniden sayımın tek yol olduğunu söyler; birleşik ispat bölümü yoktur.
  İndirme tahmini profilin oy öğesi boyutundan (`crates/verify::ballot_item_bytes`, ölçümle) hesaplanır.
- **Gerekçe:** birleşik ispat yokken oyların geçerliliğini gösteren tek denetim yeniden sayımdır; onsuz "doğrulandı" demek yanlış olur.

### Yeniden sayımın klasörü — teknik (PR 4a, 2026-12-19)
- **Klasör:** birleştiricinin sonuç klasörü (iki profilde) yayımlanan oy listesini bayt bayt (`ballot-list.bin`; kapanışta kaydedilen
  SHA-256'sıyla denetlenir), her oyun yayımlanan öğesini liste sırasıyla (`ballots/ballot-<i>.bin`) ve `nullifiers.bin`'i taşır.
- **verifier-cli `verify`** (yönetimin imza öncesi denetimi) iki profilde de tam yeniden sayar: tam n öğe, her biri listedeki
  kaydıyla aynı, ispatları doğal doğrulayıcıyla bütün çekirdeklerde doğrulanır; oylar, sayı ve fiş taahhüdü (BabyBear⁴'te
  birleştiricinin grup boyuyla) birleşik ispatın söylediğiyle aynıdır; `nullifiers.bin` listeninkidir. BabyBear⁸ klasöründe geniş
  oylama kökü vardır, birleştirme dosyası yoktur; sonuç yeniden sayımın kendisidir.
- **admin-cli** oy içeren bir sonucu yalnızca yeniden sayım geçtiyse imzalar (`Report::recounted`). BabyBear⁸'in kökü ve sonucu kendi
  türleriyle ve kendi imza alanlarıyla imzalanır (`Content::WideVotingRoot`, `Content::WideResult`); ekranda profil adı görünür.
  Klasör sınırı 4.096'dan 8.192 dosyaya çıktı (1.024 oy, 2'lik gruplar: ~3.100 dosya).
- **Sınama:** admin-cli'nin BabyBear⁸ yolu birim testleriyle (`tests/sign.rs`, gerçek ispatlı klasör) sınanır. Gerçek servislerle
  ağ testi 4b'yi bekler: admin-api taslakları o zamana dek yalnızca BabyBear⁴ üretir.
- **Gerekçe:** PR #484 açıkken yönetim sonucu yalnızca birleşik ispata dayanarak imzalamamalı. Bedeli oy başına bir ispatın indirilip
  doğrulanmasıdır (boyutlar: [`proof-profiles.md`](proof-profiles.md), "Ayrı ispatların boyutu").

### PR 4b'nin bölünmesi — karar (kullanıcı, 2026-12-19)
- **Seçenekler:** önce motor, sonra ekranlar · cihaz ve seçmen uygulaması, sonra panel, devtool ve e2e · tek PR.
- **Karar: önce motor, sonra ekranlar.** İki faz altı PR; PR 5 aynen kalır.
  - **4b-i, `faz-11b-cihaz`:** `crates/wasm` cihazının BabyBear⁸ yolu (geniş K, C_e, N_e; `stark_bb8` ile izin, oy ve anket ispatı;
    geniş fiş; her istek 2 kova) ve yerel kaydın sürüm 3'ü; admin-api taslaklarında profil alanı (yalnızca API); devtool'un doğal
    cihazı, `scenario full --profile babybear8` ve imza öncesi denetimde `AnyResult::Wide`; admin-cli'nin gerçek servislerle
    BabyBear⁸ testi; `make e2e`'nin profil seçeneği ve `e2e.yml` işi; README rozetleri.
  - **4b-ii, `faz-11b-ekranlar`:** seçmen uygulaması (profil adı ve açıklaması, ilerleme metni, BabyBear⁸ tarayıcı akışı), admin-web
    sihirbazında profil seçimi ve tarayıcı testi, ilgili README'ler.
- **Gerekçe:** seçmen uygulamasının tarayıcı testi devtool senaryosunun misafir seçmeniyle çalışır; devtool bildirgeyi kendisi kurar
  (taslak kullanmaz). Böylece her PR kendi uçtan uca testini taşır. admin-cli'nin gerçek servis testi taslaktan başladığı için
  taslağın profil alanı 4b-i'dedir; panelin ekranı 4b-ii'de.

### Cihazın yerel kaydı, sürüm 3 — karar (kullanıcı, 2026-12-19)
- **Bağlam:** cihazın tek şifreli kaydında (yerel biçim, sürüm 2) profile bağlı iki imzalı değer var: e-Devlet'in izni ve sunucunun
  fişi. BabyBear⁸'de ikisinin de geniş türü var (60 baytlık C_e ve N_e); ispatlar opak bayttır. İkili biçim (postcard) konuma bağlı
  olduğu için her seçenek yeni bir sürüm ister.
- **Seçenekler:** sürüm 3, profil etiketli adımlar, sürüm 2 reddedilir · aynı biçim ve sürüm 2'den göç · sürüm 3, iki ayrı oylama
  haritası.
- **Karar: sürüm 3, profil etiketli adımlar.** Tek oylama haritası kalır; izin ve fiş "dar | geniş" etiketli birer tür olur. Etiket,
  kayıttaki imzalı bildirgenin profiliyle tutmazsa kayıt bozuk sayılır. Sürüm 2 kayıt reddedilir (Faz 10'daki 1→2 emsali); seçmen
  "bozulmuş" yerine kendi mesajını görür: kayıt eski bir sürümün, 24 kelimeyle geri yüklenir.
- **Gerekçe:** gerçek seçmen kaydı yok, yalnızca geliştirme verisi var; 3a'dan önceki sürüm 2 kayıtlar (bildirge sürüm 2) zaten
  açılmıyor. 24 kelimeyle geri yüklenen cihaz s'yi geri alır, verilmiş oyun fişini N_e ile yeniden bulur (`findBallot`). Göç kodu
  yalnızca geliştirme kayıtlarını korurdu; iki harita adım türlerini ikiye katlardı.
- **Bedel:** devam eden bir BabyBear⁸ oylaması, karar çıkana dek kayıtta ~403 KB'lık bir ispat tutar (izin ispatı kabul edilene,
  oy ispatı karar verilene dek); her kayıt yazımı bütün kaydı yeniden şifreler.

### Cihaz, panel cevapları, devtool ve uçtan uca — teknik (PR 4b-i, 2026-12-19)
- **Ortak arayüz:** cihazın her oylama adımı bir kez yazılır ve imzalı bildirgenin profiliyle çalışır. Değerler, gövdeler ve imza
  denetimleri `zkv_api::profile::VoterProfile`'dan, ispatlar `zkv_circuits::voter::VoterProofs`'tan gelir; ikisi de mevcut hash
  takımı işaretleri (`Narrow`, `Wide`) üzerinde uygulanır. `zkv_api` devrelere bağımlı olmadığı için ispat yarısı ayrı özelliktir.
  Devreler değişmedi; arayüz yalnızca profilin kendi ispatlayıcısını ve doğrulayıcısını çağırır. Seçenek "her adımda iki kollu
  eşleme"ydi: kodu ikiye katlardı ve bir kolun unutulması derleyicide görünmezdi.
- **Dolgu:** cihazın her anonim isteği oylamanın profilinin kova sayısıyla dolgulanır (`Outgoing::buckets`; BabyBear⁴ 1,
  BabyBear⁸ 2); durum sorguları da. Kayıt isteği e-Devlet'e doğrudan gider (OHTTP değil) ve iki profilin K'sini taşır; kayıt
  yalnızca BabyBear⁴ onayını saklar, geniş K gerektiğinde s'den türetilir.
- **Sonuç:** `acceptResult` iki profilin sonucunu aynı alanlarla döndürür (fiş taahhüdü 64 ya da 120 hex); oylama görünümünde
  `proof_profile` (`babybear4` | `babybear8`) var; ekranlar 4b-ii'de.
- **Taslakta ispat profili (ucuz karar):** `DraftRequest.proof_profile` yalnızca türü söyler (`babybear4` | `babybear8`), verilmezse
  `babybear4` (eski panel aynen çalışır). BabyBear⁴'ün grup boyutu sunucunun ayarıdır (`AGGREGATOR_GROUP_SIZE`, birleştiricinin
  çalıştığı boyut); panel kimsenin birleştirmediği bir boyut isteyemez. Grup boyutu nesnesi gönderen istek reddedilir.
- **Panel cevapları (testin bulduğu iki eksik):** admin-api uygunluk kökünü hep dar tür olarak çözüyordu; BabyBear⁸ oylamasında
  ayrıntı, sayım ve sonuç dosyaları uçları iç hata veriyordu. Kök artık bildirgenin profiline göre çözülür. `TallyResponse.signed`
  iki profilin imzalı sonucunu taşır (`SignedResult`, etiketsiz); BabyBear⁴'ün JSON'u değişmedi.
- **devtool:** sahte seçmenin cihazı, anket, misafir ve senaryo profil üzerinden geneldir; yalnızca devtool'a özgü parçalar
  (`ballot-proof` öğesi, oy listesi, yeniden kurulan fiş taahhüdü, ara katman öğeleri, sonuç alanları) `devtool::profile::Run`'dadır.
  - `--profile babybear8` BabyBear⁸ bildirgesi kurar; `--group-size` ile verilirse reddedilir. `--panel` ile bu, panel oylamasının
    taşıması gereken profildir: başka profilli oylama nedeniyle birlikte atlanır.
  - Oylama kökü ve sonuç bildirgenin profiline göre okunur, admin-cli'nin denetimleriyle (`check_voting_root_wide`,
    `AnyResult::Wide`) denetlenip imzalanır.
  - Gizlilik taraması iki profilin değerlerini (K, C_e, N_e) arar: her cihaz iki K'yi de kaydeder. `receipt.json` cihazın sakladığı
    imzalı fişin JSON'udur (iki profilde).
- **Uçtan uca:** `make e2e PROFILE=babybear8` (`scripts/e2e`'de `E2E_PROFILE`): aynı 8 sahte seçmen ve enjeksiyonlar, grup boyutu
  yok. CI'da ayrı iş yerine `e2e` işinin ikinci adımıdır: release derlemesi ve servis kurulumu yeniden kullanılır, eklenen süre bir
  oylamanınkidir; rapor `reports/e2e-babybear8/`. Tarayıcıdaki BabyBear⁸ akışı (`make e2e-web`) 4b-ii'de.
- **README rozetleri:** üç iş akışının (ci, e2e, guard) `main` dalındaki durumu GitHub'ın kendi rozetiyle; lisans ve Rust sürümü
  shields.io rozetiyle (yalnızca açık metin, kişisel veri yok).

### CI süresi — karar (kullanıcı, 2026-12-19)
- **Soru:** bir PR'ın CI'ı ~30 dk sürüyor ve geliştirmeyi yavaşlatıyor; testleri ve güvenliği azaltmadan ne yapılabilir?
- **Ölçüm** (PR #34, GitHub API):
  - `ci.yml`'nin işleri paralel, en uzunu ~6,5 dk; `heavy` 4,5 dk.
  - Darboğaz tek `e2e` işi (29,3 dk). Adımları sırayla koşuyordu: birleştirici döngüsü 2,4, `make e2e` 6,2,
    `make e2e-web` 5,2 ve `make e2e-admin` 13,9 dk.
  - Panel testinin süresi çoğunlukla gerçek takvim pencerelerini beklemekti: "en kısa sürede" başlangıç 5 dk,
    hazırlık 4, ara 1, oylama 3 dk.
- **Seçenekler:** üç uçtan uca seçimi paralel işlere bölmek · buna ek olarak panel testinin takvimini kısaltmak ·
  testleri main'e ya da geceye ertelemek (reddedildi: PR'da yakalanmayan hata main'e girer).
- **Karar: bölme ve kısaltma; testlerin tutarlılığı her şeyden önce.** Kullanıcının sözü: "testlerin tutarlılığı en
  önemlisi; gerekirse eski halinde tutacağız".
  - **Paralel işler:** `e2e.yml`'de `e2e` (sahte seçmenler, iki profil), `e2e-web` ve `e2e-admin` ayrı koşucularda,
    aynı anda çalışır.
    - Üçü aynı sürüm programlarını derlediği için tek bir Rust önbelleğini paylaşır (`shared-key: x86-64-v3-e2e`).
    - Önbelleği yalnızca en geniş derlemeyi yapan `e2e-admin` yazar. Böylece işler yazmak için yarışmaz ve
      deponun 10 GB'lık önbellek sınırına (dolu) yeni kopya eklenmez.
  - **Panel testinin takvimi** (`scripts/demo/demo.e2e.mjs`, yalnızca testin girdisi): kayıt seçilen bir saatte,
    2–3 dk sonra kapanır; hazırlık 3, oylama 2 dk.
    - Ara 1 dk kalır. Sihirbazın açıklaması kökün bu arada imzalanmasını ister, yoksa oylama geç açılır.
    - Ürünün sabitleri ve hazır takvimleri değişmez.
    - Test, seçmenin hazırlığı ve oyu bittiğinde pencerenin kapanmasına kaç saniye kaldığını raporuna yazar.
  - **Kabul:** kısaltma kendi commit'indedir. Yerelde 1, CI'da 3 koşunun hepsi geçmeli ve her pencerede ~60 s pay
    kalmalı. Bir koşu bile zamanlama yüzünden kırılır ya da pay incelirse takvim eski değerlerine döner;
    ara bir uzatma denenmez.
  - **Süreç:** PROGRESS.md'deki "bitti (PR #N)" ilk push'tan önce, tahmin edilen numarayla yazılır. PR açıldıktan
    sonraki her push, `pull_request` süzgeci PR'ın bütün farkına baktığı için, bütün CI'ı yeniden başlatır.
    Sonraki PR'a açık PR'ın CI'ı yeşil olunca başlanır; main'in merge sonrası koşusu beklenmez.
- **Bedel:** koşucu dakikası artar (repo açık olduğu için ücretsiz). Her e2e işi kendi kurulumunu yapar (~1 dk).
- **Kabul sonucu (PR #36):** dördü de geçti; kısaltılmış takvim kalıyor.

  | Koşu | Süre | Hazırlık payı | Oy payı |
  |---|---|---|---|
  | Yerel `make e2e-admin` | 12,8 dk (derleme dahil) | 172 s | 117 s |
  | CI 1 (PR) | 15,4 dk | 175 s | 115 s |
  | CI 2 (elle) | 13,2 dk | 171 s | 117 s |
  | CI 3 (elle) | 13,2 dk | 178 s | 117 s |

  "Süre", e2e iş akışının toplam süresidir; eskiden ~30 dk'ydı.

### PR öncesi yerel denetimler — karar (kullanıcı, 2026-12-19)
- **Soru:** Yerelde koşan her denetim CI'da da var. Buna rağmen bir PR'dan önce bütün liste mi koşmalı? Liste test, test-db,
  birleştirici, wasm, tarayıcı, iki profilde uçtan uca, heavy, deny ve licenses; yerelde 45–60 dk sürüyordu.
- **Seçenekler:** her PR'da bütün liste; ya da hızlı denetimler ve değişikliğin kendi testleri, gerisi CI'da.
- **Karar:** "ileride hızlı ve ilgili testler yeter, gerisi CI'da" (PR #37'den sonraki PR'lar için).
- **Hep koşanlar:** `make test`, `make lint`, `gitleaks git --staged`.
- **Değişikliğe göre:**
  - İş akışları değiştiyse: `make check-workflows`.
  - Ekranlar değiştiyse: `make browser-test`.
  - Bir servis ya da cihaz değiştiyse: kendi testleri ve onu kapsayan uçtan uca.
  - Birleştirme, devre ya da heavy testler değiştiyse: AVX2'li `test-heavy`.
  - Bağımlılıklar değiştiyse: `deny` ve `licenses`.
- **Gerekçe:** CI hepsini ~13 dk'da koşuyor. CI kırılırsa düzeltilip bir kez daha push edilir; hiçbir test geçsin diye gevşetilmez
  ("CI süresi" kararı).

### Ekranlar — teknik (PR 4b-ii, 2026-12-19)
- **Seçmen uygulaması:**
  - Oylamanın ayrıntısında, takvimin altında "İspat profili" satırı: ad ve tek cümlelik anlam. BabyBear⁴ için gruplar hâlinde birleşik
    ispat, BabyBear⁸ için birleşik ispat yok, her oy ispatı tek tek.
  - BabyBear⁸ oylamasında ispat üreten ya da gönderen adımlarda (izin ispatı, izin, oy ispatı, oy) ilerlemenin altında bir not: ispatlar
    daha büyük, biraz daha uzun sürebilir.
  - Sonuç sayfası BabyBear⁸'de doğrulamanın yeniden sayımla olduğunu söyler. `aggregate-proof` türündeki öğe orada ispat taşımaz, bu
    yüzden "İmzalı sonuç (ispatsız)" adıyla görünür. Aynı adlandırma panelde de kullanılır.
- **Panel:**
  - Sihirbazın "Seçmenler" adımında iki seçenekli "İspat profili" alanı var; BabyBear⁴ önceden seçili, sunucunun varsayılanıyla aynı.
    Grup boyutunu sunucu belirler (bkz. "Cihaz, panel cevapları, devtool ve uçtan uca").
  - Ayrı bir adım açılmadı: profil oylamanın büyüklüğüyle birlikte seçilir, çünkü yeniden sayımın indirmesi oy sayısıyla büyür.
  - İçerik görünümünde (taslak, özet, yayımlanmış oylama) "İspat profili" ve "Sayımın ispatı" satırları var: BabyBear⁴'te grup boyu
    (özette "sunucu belirler"), BabyBear⁸'de "her oy ispatı tek tek doğrulanır".
  - Kopyalanan oylama profilini getirir.
  - İmzalı sonucun notu BabyBear⁸'de "her oy ispatı tek tek doğrulanarak sayıldı" der.
- **Metinlerdeki sayılar** koddan ve ölçümlerden:
  - "En az 128 bitlik kanıtlanabilir ispat güvenliği": "FRI parametreleri", kanıtlanabilir 129,8; altına düşmesini
    `crates/circuits/src/security.rs`'in testi yakalar.
  - Ayrı ispat ~120 KB ve ~400 KB, 1.024 oyun yeniden sayımı ~414 MB: 4a ölçümü, [`proof-profiles.md`](proof-profiles.md).
  - "NIST uyumlu" ifadesi kullanılmadı (STARK ve Poseidon2 NIST standardı değil).
- **Test servisleri:**
  - `voter_fixture --profile babybear8` BabyBear⁸ dünyasını sunar; `GET /buckets` aktarıcıdan geçen her isteğin kova sayısını verir.
  - Tarayıcı testi, Rust'taki cihaz testinin denetlediği 2 kovalık dolguyu WebAssembly derlemesinde de görür.
- **Sahte oylama sayfası (`make demo`):**
  - "İspat profili" seçimi eklendi: sahte seçmenler bu profilde ispatlar.
  - Panel modunda sayfa, panelde de aynı profilin seçilmesini söyler.
  - devtool, sahte seçmenlerin katılamayacağı bir oylamayı (başka profil, il, yaş, kapasite) zaten reddedip bekliyordu; bunun nedeni artık
    sayfada da görünür. devtool bir oylamayı kabul ettiğinde bunu bir satırla bildirir.
  - Oylama yayımlandıktan sonra devtool'u başka profille yeniden başlatmak yerine bu sade yol seçildi.
  - devtool'un aşama adı BabyBear⁸'de "kapanış ve yeniden sayım" (birleştirme yok).
- **CI:** `e2e-web` iki profil için bir matris: iki iş aynı anda koşar, toplam süreye eklenmez.

### Oylama başına harcamaların kaydı — karar (kullanıcı, 2026-12-20)
- **Bulgu:** zincir istemcisi her Ethereum işleminin ücretini hesaplıyor (`gas_used × effective_gas_price`, wei), Arweave yazıcısı da
  Turbo'nun her yüklemede aldığı krediyi (winc) okuyor; ama ikisi de kaydedilmiyor. devtool raporu yalnızca işlem sayısını ve toplam
  gas'ı yazar; panelin `wallets` tablosu yalnızca anlık bakiyeleri tutar (oylama başına maliyet değil).
- **Karar:** Faz 12'de. Her oylamanın harcamaları veritabanına kaydedilir ("bu oylamada harcananlar": işlem başına ETH ücreti ve Turbo
  kredisi, toplamlarıyla) ve oylama raporunda gösterilir. Gerçek tutarlar Faz 14'ün Sepolia ve turbo-dev koşularında anlam kazanır
  (Anvil'in gas fiyatı yapaydır, ArLocal ücret almaz).

### 1.024 oyluk ölçümün kapsamı — karar (kullanıcı, 2026-12-20)
- **Plan:** iki profilde 1.024 oyluk uçtan uca koşu (`make e2e`, AVX-512 derlemesi) ve bağımsız doğrulayıcının ArLocal'dan yeniden sayımı.
- **Gözlem:** BabyBear⁸ koşusunun süresinin çoğu ArLocal'a yüklemedir ve ArLocal büyüdükçe yavaşlar (oy başına bir paket ve bir kazı;
  tek iş parçacıklı test düğümü). ArLocal `--persist` olmadan her açılışta veritabanını siler; koşu boş düğümle başlar.
- **Karar:** bu PR'da yalnızca BabyBear⁸ koşusu. BabyBear⁴'ün 1.024 oyluk koşusu ve yeniden sayımı **Faz 12'de**, güncel metriklerle
  ölçülür. METRICS'teki BabyBear⁴ değerleri Faz 8'inkilerdir; yeniden sayımı "ölçülmedi" diye yazılır.
- **Derleme:** 1.024 oyluk koşuların servisleri x86-64-v4 (AVX-512) ile derlenir (kullanıcı, 2026-12-20; makinede AVX-512 var ve
  Plonky3 BabyBear için ayrı AVX-512 kodu kullanır). Native ispat tablosu genel, AVX2 ve AVX-512 derlemelerini yan yana verir.

### Faz sonu ölçümleri — teknik (PR 5, 2026-12-20)
- **WASM ve tarayıcı:** seçmen paketinde BabyBear⁸ için ayrı doğrulama işlevi yok; iki profilin izin ve oy ispatı, PR 2'deki gibi
  yalnızca ölçüm için bir wasm32 düzeneğiyle (`reports/2026-12-20-faz-11b-olcumler/tools/wasmbench`, workspace üyesi değil) ölçüldü:
  uygulamanın derleme ayarlarıyla, Node'da ve tarayıcıda Web Worker içinde. Ürüne ölçüm için işlev eklenmedi.
- **Bulgu, `simd128`:** BabyBear⁸'i 1,3–1,7 kat hızlandırıyor, BabyBear⁴'ü 1,2–2,0 kat yavaşlatıyor. Uygulama Faz 9 kararıyla
  `simd128`'siz kalır; iki profilli bir derleme seçimi gerekirse Faz 12'de ölçümle sorulur.
- **Native tablo** üç derlemede (genel, AVX2, AVX-512) ve iki iş parçacığı ayarında; tepe bellek her ispat türü ayrı süreçte ölçülür
  (`bb8_metrics` örneği, `tools/native.sh`).

## Faz 12 — 2026-12-20

Metrikler ve raporlama. Dallar `faz-12-<kısa-ad>`, beş PR: canlı metrikler (`metrikler`); Prometheus ve Grafana (`izleme`);
oylama başına harcamalar ve panelin "Raporlar" sayfası (`harcamalar`); deney raporları, `make bench`, `heavy.yml`
(`raporlar`); 1.024 oyluk koşular ve BabyBear⁸ kararlarının yavaşlığı (`olcumler`).

### Faz başı denetimleri (2026-12-20)
- #38 birleştirildi (`394ee92`), kendi CI'ı yeşil.
- Plonky3-recursion PR #484 hâlâ açık (son güncelleme 2026-11-12); recursion sabiti değişmez.

### S12.1 Raporlama — soru (kullanıcı, 2026-12-20)
- **Grafana:** seçenekler: Prometheus + Grafana (önerilen) · yalnızca Prometheus · hiçbiri. **Karar: Prometheus + Grafana**,
  `metrics` profilinde, yalnızca 127.0.0.1'de, `make dev`'den ayrı bir komutla. Grafana'nın lisansı AGPL-3.0: projenin koduna
  girmez, Postgres gibi yalnızca Docker imajı olarak yerelde çalışır (dağıtılmaz, bağlanmaz); bu yüzden bağımlılık izin
  listesinin konusu değildir. Prometheus Apache-2.0.
- **Grafikler:** seçenekler: ayrı SVG dosyaları (önerilen) · SVG + PNG (yeni bağımlılık resvg; yazılar fonta bağlı) · yalnızca
  `report.html`. **Karar: ayrı SVG dosyaları**; PNG yok.

### Herkese açık oylama raporu — soru (kullanıcı, 2026-12-20)
- **Soru:** task.md 7.4'teki rapor (sayılar, zincir işlemleri, harcamalar) her oylamanın sonunda Arweave'e yazılsın mı?
- **Seçenekler:** ML-DSA imzalı yeni Arweave öğesi (önerilen) · Arweave'e değil, panelde ve dışa aktarımda · Faz 15'e ertele.
- **Karar: Arweave'e yazılmaz; panelde gösterilir ve dışa aktarılır.** Yeni bir Arweave öğe biçimi yok.

### Harcamaların USD karşılığı — soru (kullanıcı, 2026-12-20)
- **Seçenekler:** rapor üretilirken elle verilen kur (önerilen) · açık bir fiyat servisinden · USD yok.
- **Karar (kullanıcı):** kur canlı okunur; okunamazsa yerel bir değerden tahmin edilir, değer bugünkü kurlarla belirlenir.
- **Yerel değer** (2026-12-20'de okundu): ETH **1.560 USD** (CoinGecko 1.559,42; Coinbase 1.560,30); Turbo kredisi
  (10¹² winc) **3,31 USD** (Turbo ödeme servisi: 1 USD = 302.120.335.594 winc, %35 altyapı ücreti dahil; 1 GiB = 11,37 kredi
  = 37,64 USD). AR 2,16 USD (yalnızca bilgi). Yerel değerle hesaplanan USD "tahmin (yerel kur, tarih)" diye etiketlenir.
- Yapılışı ve canlı kaynaklar 3. PR'da; kullanılan kur rapora yazılır (aynı girdi aynı tabloyu verir). CI'da dışarıya istek
  yok. Yeni bağımlılık yok (`reqwest` var).

### Canlı metrikler — teknik (PR 1, 2026-12-20)
- **Biçim elle:** Prometheus metin biçimi `crates/metrics`'te yazıldı, metrik kütüphanesi eklenmedi; gizlilik kuralları tek
  yerde zorlanır (etiket değerleri `&'static str`; HTTP yolu yalnızca şablon; `check_private`). Node yazıcısı aynı biçimi
  `services/arweave-writer/src/metrics.mjs`'te yazar.
- **Dinleyici:** her servisin ayrı portu (9101–9108), yalnızca loopback; dış ağa açılmaz. Prometheus aynı makinede çalışacak
  (2. PR: Linux'ta `network_mode: host`).
- **Oylama etiketi yok** (7.2'den sapma): oylama kimliği 56 hex; oylama başına sayılar veritabanında.
- **Var olan sayaçlar** (e-Devlet, oylama sunucusu, aktarıcı, ağ geçidi) okunma anında yayımlanır; yeni sayaç tutulmaz.
- **Kararlar** işin işlemi kesinleştikten sonra sayılır (geri alınan iş yeniden sayılmaz).
- **Kuyruk yaşı** veritabanına zaman yazmadan, bellekteki örneklerden (bir örnek aralığı içinde doğru).
- **Zincir:** `Chain::send` gas, ücret ve dahil edilme süresini profil ve işlem türüyle yayımlar; ön izlemenin yerel kopyası
  `anvil-fork` etiketini alır. İstemci yeniden göndermediği için `chain_tx_retries_total` yok.
- **Uçtan uca denetim:** devtool'un son denetimlerine "metriklerde seçmen değeri ve adres yok" eklendi.


### Prometheus ve Grafana — teknik (PR 2, 2026-12-20)
- **İmajlar:** Prometheus v3.17.0 ve Grafana 13.3.3, sürüm ve digest'le sabit; `metrics` profilinde, `make metrics-up` /
  `make metrics-down` (`make dev`'den ayrı). İkisi de yalnızca 127.0.0.1'de dinler; servislerin `/metrics`'i dış ağa açılmaz.
- **Ağ (task.md'nin sorusu):** Docker Engine'de (Linux, CI) `network_mode: host`: konteyner makinenin loopback'indeki
  dinleyicilere ulaşır ve kendisi `127.0.0.1`'e bağlanır. **Docker Desktop** konteynerleri bir sanal makinede çalıştırır; orada
  host ağı sanal makinenin ağıdır. `scripts/dev` Docker Desktop'ı tanır ve `deploy/docker-compose.desktop.yml`'ı ekler: köprü ağ,
  portlar yalnızca `127.0.0.1`'de yayımlanır, makineye `host.docker.internal` ile ulaşılır (Docker Desktop bunu makinenin
  `127.0.0.1`'ine yönlendirir; denendi). Hedef listesinde loopback ya da bu ad dışında bir adres reddedilir.
- **Hedefler** ayardan üretilir (`scripts/metrics-targets.mjs` → `data/metrics/targets.json`, `*_METRICS_PORT`'lar); boş port o
  servisi kapatır. Prometheus dosyayı kendisi yeniden okur. Her hedefin `component` etiketi süreç adıdır. Toplama 5 s'de bir,
  saklama `METRICS_RETENTION_DAYS` (varsayılan 7) gün.
- **Grafana parolası dosyada:** `GRAFANA_ADMIN_PASSWORD` (`.env`'de sır) yerine `GRAFANA_ADMIN_PASSWORD_FILE`
  (`make keys-dev` 0600 dosya üretir; Docker sırrı olarak bağlanır). Grafana dosyayı okuyabilmesi için çalıştıran kullanıcıyla
  çalışır. Panoları görmek oturum açmayı gerektirmez (anonim izleyici, bu makinede); değiştirmek parola ister. Eski anahtar
  `.env`'de kalırsa `make doctor` "bilinmeyen anahtar" der; silinebilir.
- **Durum tutmaz:** veri kaynağı ve dört pano `deploy/grafana/` altında dosya; Grafana'nın veritabanı bellekte (tmpfs). Panolar
  JSON olarak doğrudan düzenlenir. Dışarıya istek yok: kullanım raporu, güncelleme denetimi ve haber akışı kapalı.
- **Panolar** (task.md 7.2): "Oylama canlı", "Birleştirme ve sayım", "Zincir ve Arweave maliyeti", "Servis sağlığı". Test her sorgunun
  yalnızca `docs/METRICS.md`'de tanımlı metrikleri okuduğunu denetler.
- **Ölçülen (bu makine, Docker Desktop):** imajlar 401 MB indirme, 2,04 GB açılmış; boşta bellek Prometheus 46 MiB, Grafana 437 MiB.
- **Canlı deneme (2026-12-20, `make e2e`, 8 sahte seçmen, BabyBear⁴, Docker Desktop):** çalışan yedi servisin hedefi `up`
  (`admin-api` düz `make e2e`'de başlatılmaz, `down` görünür). Panolardaki 48 sorgunun 38'i veri verdi; boş kalan 10'un 5'i
  olmayan olaylar (yeniden deneme, geri dönen işlem, reddedilen taahhüt, Turbo kredisi ArLocal'da yok, BabyBear⁸ sayımı yok), 5'i
  kısa koşu: seriler var (ör. 10 oy doğrulaması, 11 işlemin dahil edilmesi) ama ilk toplamada son değerleriyle göründükleri için
  `rate`/`increase` 0. Sorgular değiştirilmedi (uzun oylamada doğru); METRICS'te not. Grafana kendi veri kaynağıyla aynı
  değerleri okuyor, açılış panosu "Oylama canlı", anonim yazma 403.

### Harcamaların kaydı — soru (kullanıcı, 2026-12-21)
- **Biçim; seçenekler:** ayrı tablo + sütun (önerilen) · tek `spending` tablosu. **Karar: ayrı tablo + sütun.** Yeni
  `chain_transactions` tablosu (oylama, profil, işlem türü, hash, gas, etkin gas fiyatı, ücret wei); Arweave'de var olan
  `arweave_items` satırına yüklenen bayt ve kredi (winc). Zaman ve adres sütunu yok.
- **Elle zincir yazımı; seçenekler:** veritabanına ulaşabiliyorsa o da kaydeder (önerilen) · yalnızca döngü. **Karar: kaydeder.**
  `aggregator chain write --network sepolia|mainnet` aynı kodu kullanır; veritabanı ayarlı değilse ya da oylama orada yoksa
  yalnızca ekrana yazar (bugünkü gibi) ve uyarır, yazımı durdurmaz.
- **Canlı kur kaynakları** (ucuz seçim, 2026-12-21'de denendi): ETH için Coinbase'in açık fiyatı
  (`api.coinbase.com/v2/prices/ETH-USD/spot`), Turbo kredisi için Turbo ödeme servisi (`payment.ardrive.io/v1/price/usd/100`:
  1 USD'nin winc karşılığı, %35 altyapı ücreti dahil). İstek oylamaya dair bir şey taşımaz; yönetim API'si sorar, kısa süre
  önbellekte tutar; CI'da ve uçtan uca testte kapalıdır.

### Harcamalar ve "Raporlar" — teknik (PR 3, 2026-12-21)
- **Kayıt anı:** Ethereum işlemi makbuzu (receipt) gelir gelmez `chain_transactions`'a yazılır, işin kendi veritabanı işleminden
  (transaction) bağımsız: iş sonra geri alınsa da ödenen işlem kayıtlı kalır. Yazım yarıda kalırsa o ana kadar kazılanlar yine
  kaydedilir (`write_packet_into`, `write_nullifiers_into`). Aynı hash ikinci kez kaydedilmez. Önizlemenin yerel kopyasındaki
  (`anvil-fork`) işlemler kaydedilmez.
- **Elle yazım:** `aggregator chain write` veritabanına bağlanamazsa ya da kayıt reddedilirse (oylama o veritabanında yok) uyarı
  yazar ve yazıma devam eder.
- **Arweave:** `uploaded_bytes` ve `credits_winc` yalnızca o yüklemenin gönderdiği veri öğelerini sayar. **Bilinen sınır:**
  gönderimden sonra ama kayıttan önce çöken bir denemenin harcadığı kredi bilinmez (yeniden deneme o öğeleri göndermez, 0 yazar).
  Geri dönen (reverted) bir Ethereum işleminin ücreti de kaydedilmez (yalnızca metrikte, `chain_tx_cost_wei_total`).
- **Tutarlar** veritabanında `numeric` (wei ve winc bigint'e sığmayabilir); sqlx'e ondalık türü eklenmedi, değerler metin olarak
  geçer. Yeni bağımlılık yok; yönetim API'si `reqwest`'i alloy üzerinden kullanır.
- **Rapor ucu** `GET /v1/admin/elections/{id}/report` (oturum ister): sayılar, işlemler, öğe türüne göre yüklemeler, toplamlar ve
  kurlar. USD'yi panel kurlardan hesaplar; dışa aktarım (JSON, CSV) kurları taşır, aynı dosya aynı tabloyu verir. CSV'de serbest
  metin yok (aday ve oylama adı girmez).
- **`wallet_balance`** panel cüzdanları okudukça güncellenir (en çok 30 s'de bir); arka planda düğüm sorgulanmaz (RPC kotası).
- **Uçtan uca:** yeni son denetim "harcamalar veritabanına kaydedildi": kayıtlı işlem sayısı ve gas zincirdekiyle aynı, yüklenen
  her öğenin maliyeti kayıtlı.
- **`.env.example`'daki kredi notu:** "1.024 ispat yaklaşık 1,6 T winc tuttu" kaynaksızdı; bugünkü fiyatla tahmin olarak yeniden
  yazıldı (BabyBear⁴ ~1,3 × 10¹², BabyBear⁸ ~4,4 × 10¹² winc). Uyarı eşiği (2 × 10¹² winc) değişmedi.

### Deney raporları — teknik (PR 4, 2026-12-21)
- **Girdiler ve çıktılar:** `scenario full` koşu klasörüne `summary.json` ve `timings.csv`'nin yanına `run.json` (commit, işlemci,
  bellek, AVX2/AVX-512 işlemcide ve derlemede, konteyner, profiller, derinlik, grup, seçmen, enjeksiyon payları, seed, makinenin
  bellek kullanımı) ve `spending.json` (PR 3'ün kaydı + kullanılan kur) yazar. Raporun her dosyası (`summary.md`, CSV'ler,
  `charts/*.svg`, `report.html`) bu girdilerin işlevidir: aynı klasör bayt bayt aynı raporu verir (testli; girdiler rapora bayt
  bayt kopyalanır). `devtool report` eskiden yalnızca `report.html`'i yeniden yazıyordu; artık bütün raporu üretir.
- **Seed yok (task.md 7.3'ten sapma):** sahte seçmen sırları, oylama kimliği ve beklemeler işletim sisteminin rastgele
  kaynağından gelir; seed'li bir üreteç sırları tahmin edilebilir yapardı. Atama (kim hangi enjeksiyonu taşır, kime oy verir)
  zaten seçeneklerden belirlenir. `run.json`'da `seed: null` ve nedeni yazılır.
- **Klasör adı:** `reports/<gün>-<eth>-<arweave>-<N>oy-<bb4|bb8>/`; profil eki task.md'nin adına eklendi (aynı gün iki profilin
  koşusu aynı klasöre düşmesin). Gün koşunun başladığı gündür (UTC, `run.json`), bugün değil. Klasörde başka oylamanın raporu
  varsa yazılmaz (`--out` istenir).
- **Bellek:** `run.json` makinenin tamamının belleğini saniyede bir örnekler (`MemTotal − MemAvailable`); `heavy.yml`'de 256
  seçmenin 16 GB'a sığıp sığmadığı buradan okunur.
- **USD kuru:** devtool yönetim API'sinin fiyat kaynağını kullanır (`zk-pqc-voting-admin-api` kitaplığı, yeni dış bağımlılık
  yok); `PRICE_FEED=off`'ta (CI, `make e2e`) dışarıya istek yok.
- **`make bench` / `make bench-heavy`:** `scripts/e2e --bench N`; iki aday, her enjeksiyondan %1 (Faz 8 ve 11b'nin 1.024 oyluk
  koşularıyla aynı), konteyner içinde reddedilir. Bağımsız doğrulayıcının çıktısı yerel düğüm adresleri silinerek
  `verifier.txt`'ye girer. `bench-heavy` servisleri `-C target-cpu=x86-64-v4` ile derler (AVX-512 yoksa durur;
  `BENCH_CPU=x86-64-v3`). `make report-paper` tabloları `data/report-paper.md`'ye yazar (git dışı).
- **`heavy.yml`:** 64 ve 256 seçmen × iki profil, dört ayrı runner; elle ve haftalık (pazartesi 03:17 UTC), yalnızca `main`;
  `make bench`'in aynısı (x86-64-v3), raporlar 90 gün artifact. 256'nın 16 GB'a sığması ilk çalıştırmada ölçülür (task.md 8.1).
- **`stats::Summary`'ye p95** eklendi (`#[serde(default)]`; eski özetlerde 0 okunur, rapor yüzdelikleri `timings.csv`'den yeniden
  hesaplar).

### Turbo uyarı eşiği — karar (kullanıcı, 2026-12-21)
- **Soru:** `WALLET_WARN_TURBO_WINC` (2 × 10¹² winc) BabyBear⁴'ün 1.024 oyluk bir oylamasını (~1,3 × 10¹², tahmin) karşılıyor,
  BabyBear⁸'inkini (~4,4 × 10¹², tahmin) karşılamıyor. Seçenekler: olduğu gibi · BabyBear⁸'e göre yükselt (önerilen) · eşiği bir
  sonraki oylamanın tahmini maliyetine bağla.
- **Karar: yükseltildi, 5 × 10¹² winc** (~16,5 USD, 2026-12-20 kuru); iki profilin de bir oylamasını karşılar. `.env.example` ve
  `.env.ci`. Kendi `.env`'ini proje sahibi elle günceller. Gerçek Turbo harcaması Faz 14'te ölçülür.

### turbo-dev'de 1.024 oy — bulgu ve plan (kullanıcı, 2026-12-21)
- **Soru (kullanıcı):** ArLocal'a yükleme yavaş; 1.024 oyluk koşular proje sahibinin Solana devnet cüzdanıyla turbo-dev'e yüklenemez mi?
  Proje sahibinin cüzdanında 100'ü aşkın devnet SOL var.
- **Bulgu:** bugün yapılamaz. `make e2e-turbo-dev` yazıcıyı `--allow-paid` olmadan başlatır (`scripts/e2e`); yazıcı ilk ücretli
  yüklemede işi kaydedip durur (Faz 8 kararı). turbo-dev'in ücretsiz katmanı cüzdan (ve /24 IP bloğu) başına ömür boyu 100 MiB'tır;
  1.024 oy bunu iki profilde de aşar (bu fazın koşuları: BabyBear⁸ ~411 MB, BabyBear⁴ ~152 MB). Ayrıca `--turbo-dev` ile `--bench`
  birlikte kullanılamaz: turbo-dev koşusu `reports/` altına deney raporu yazmaz. turbo-dev'in ArLocal'dan hızlı olacağı ölçülmedi.
- **Maliyet (tahmin, Turbo'nun herkese açık fiyatı, 2026-12-21 12:27):** 1 GiB ≈ 11,4 × 10¹² winc; 1 SOL, %35 altyapı ücreti düşülünce
  ≈ 18,4 × 10¹² winc. BabyBear⁸ koşusu ~4,4 × 10¹² winc ≈ 0,24 SOL, BabyBear⁴ ~1,6 × 10¹² winc ≈ 0,09 SOL (ücretsiz 100 MiB
  kullanılmamışsa ilk koşudan ~0,06 SOL düşer). Gerçek harcama koşunun `spending.json`'ına yazılır.
- **Plan (önerilen, kullanıcı not edilmesini istedi):** Faz 14'ün ilk PR'ı. (1) turbo-dev koşusuna açıkça istenince ücretli yüklemeye
  izin veren bir seçenek (onay sorusu bunu ve tahmini SOL'u gösterir; yalnızca turbo-dev, ana ağda yok); (2) `--bench` ile
  `--turbo-dev` birlikte: aynı 1.024 ayarıyla deney raporu. Koşuları proje sahibi çalıştırır. Bu fazın 1.024 ölçümleri ArLocal'la kalır
  ("1.024 oyluk ölçümün kapsamı").

### 1.024 oyluk koşular ve BabyBear⁸ kararlarının yavaşlığı — teknik (PR 5, 2026-12-21)
- **Faz sonu denetimleri:** `heavy.yml`'in ilk çalıştırması (elle, run 50700960949) dört işte de geçti; 256 seçmen 16 GB'a sığdı
  (en çok 11,5 GB, BabyBear⁴), task.md 8.1'in sorusu gerekmedi. Plonky3-recursion PR #484 hâlâ açık; özyineleme sabiti aynı.
- **Ölçüm yöntemi:** önce metrikler, sonra neden. Oylama penceresinde servislerin `/metrics`'i saniyede bir, `pidstat` ve `vmstat`
  ile (`reports/2026-12-21-faz-12-olcumler/tools/`); örnekler `.txt` (`.gitignore` `*.log`'u dışlar). Postgres Docker Desktop'ın
  sanal makinesinde çalıştığı için CPU'su `qemu-system-x86` olarak görünür.
- **Yeni metrikler (oylama sunucusu):** `submission_record_seconds` (işleyicinin başından commit'e) ve `decision_wait_seconds`
  (`result`: `decided` | `timeout`); etiketler sabit, seçmen değeri yok. Gönderimin sunucudaki süresini kayıt ve bekleme olarak böler.
- **Bulgu:** ispat denetimi iki profilde de ~8–10 ms. BabyBear⁸'de işçinin işi ~20 ms uzun (büyük satır); işçi aynı anda 4 iş
  yaptığı için aynı gelen hızda (~36–40/s) kuyruk 24–28 işe çıkar, karar ~0,6 s'de gelir (BabyBear⁴'te ~80 ms). devtool'un ölçtüğü
  3 ve 8 s'nin çoğu devtool'un 32 isteklik sınırında sırada beklemektir (saat sıradan önce başlar). Ayrıntı METRICS'te.
- **Değiştirilmedi:** kriptografi parametreleri, işçinin eşzamanlılığı (`VERIFIER_CONCURRENCY=4`) ve devtool'un istek sınırı. Bu
  PR ölçer; gerçek kurulumun işçi ve Postgres ayarı gerçek ağ ölçümleriyle birlikte ele alınır (Faz 14).
- **devtool:** `run.json`'ın commit'i koşunun başında okunur (eskiden sonunda; uzun koşuda arada yapılan commit yazılıyordu, BabyBear⁸
  raporunda olduğu gibi). `make report-paper` varsayılan olarak yalnızca `summary.json`'ı olan klasörleri alır
  (`reports/2026-12-11-stark-profilleri` başka bir ölçümün `run.json`'ını taşır).
- **Geçersiz sayılan koşular:** işlemci güç adaptörü yüzünden kısıtlıyken (yükte ~800 MHz) yapılan iki tanı koşusu kullanılmadı.
  BabyBear⁸'in tam koşusunun sonu (makine pilde uyandıktan sonra) METRICS'te ayrıca işaretlendi. Sıcaklık METRICS'e yazılmaz.

### Raporlarda cihaz bilgisi ve okunaklılık — istek (kullanıcı, 2026-12-21)
- **İstek:** deney raporları koşulan cihazın bilgisini göstersin: işlemci, RAM, model. Boyutlar okunaklı birimlerle, oyların kapladığı
  toplam alan, test ağlarında da harcanan miktar ve USD karşılığı; rapor ekranları daha okunaklı. Faz 13'e alındı.
- **Bugün olan:** `run.json` işlemci modelini, mantıksal çekirdek sayısını, toplam belleği, mimariyi, işletim sistemini ve AVX2 /
  AVX-512'yi (işlemcide ve derlemede) kaydeder; rapor tablolarında yalnızca işlemci görünür. Cihaz modeli kaydedilmez.
- **Yapılacak:** cihaz modeli (Linux'ta `/sys/class/dmi/id/` ürün adı ve sürümü, root gerekmez; CI'da runner türü), toplam RAM ve
  işletim sistemi sürümü `run.json`'a ve raporun "Koşular" tablosuna (`summary.md`, `report.html`, `make report-paper`). Seri numarası,
  makine adı ve kullanıcı adı yazılmaz.
- **Önerilen, sorulacak:** bu fazın ölçüm sorunlarından çıkanlar: güç kaynağı (adaptör / pil) ve koşu boyunca işlemci hızı (kısılma
  sayaçları), koşunun uykuya geçip geçmediği, Postgres'in nerede çalıştığı (Docker Desktop sanal makinesinin çekirdek ve belleği).
  Sıcaklık rapora girmez.
- **Boyutlar:** ispat ve paket boyutları bayt yerine kB / MB / GB ile (ondalık, METRICS gibi: 1 kB = 1.000 B); tam bayt CSV'lerde
  kalır. Yeni satır: oyların kapladığı alan, gönderilen bütün oylar ve sayılan (geçerli) oylar için ayrı; Arweave'deki toplam yanında.
- **Harcama, test ağlarında da:** Sepolia'da harcanan ETH (gas × ücret) ve Solana devnet'te / turbo-dev'de harcanan SOL ve Turbo
  kredisi raporda gösterilir; USD karşılığı ana ağ kuruyla hesaplanır ve "test ağı, gerçek para değil; ana ağ kuruyla karşılığı
  (tahmin)" diye işaretlenir. Sepolia'nın gas fiyatı ana ağınkinden farklıdır: ana ağdaki karşılık için ayrıca o günün ana ağ gas
  fiyatıyla tahmin (karar Faz 13 planında).
- **Okunaklılık:** `report.html` ve `summary.md` ekranları gözden geçirilir (tablo düzeni, birimler, başlıklar, grafiklerin etiketleri).

## Faz 13 — 2026-12-21

Kurulum arayüzü (sırları arayüzden girme) ve deney raporlarının iyileştirilmesi. Dallar `faz-13-<kısa-ad>`, üç PR: cüzdan
anahtarlarının kendi dosyalarına taşınması ve `.env`'e yazım (`cuzdan-dosyalari`); kurulum arayüzü `apps/setup-ui`
(`kurulum`); deney raporları (`raporlar`). Önerilen efor: ilk iki PR `xhigh` (sırları işliyor), raporlar `high`.

### Faz başı denetimleri (2026-12-21)
- Faz 12'nin PR'ları (#39–#43) birleştirildi; `main` `dedee43`.
- Plonky3-recursion PR #484 hâlâ açık (son güncelleme 2026-11-12); özyineleme sabiti değişmez.

### S13.1 Kurulum arayüzünün dili — soru (kullanıcı, 2026-12-21)
- **Seçenekler:** Node (`envfile.mjs` ve `doctor.mjs`'in testli denetimleri yeniden kullanılır, yeni bağımlılık yok; önerilen) · Rust.
- **Karar: Node.**

### Cüzdan anahtarlarının yeri — soru (kullanıcı, 2026-12-21)
- **Soru (Faz 10'dan açık):** gerçek ağ cüzdanlarının anahtarları (Sepolia işlem cüzdanı, Solana devnet, Arweave JWK) ana makinede
  nerede durur?
- **Seçenekler:** her anahtar kendi 0600 dosyasında, ayarda yalnızca yolu (önerilen) · `.env`'de, bugünkü gibi.
- **Karar: kendi dosyasında.** `SEPOLIA_PRIVATE_KEY_FILE`, `SOLANA_PRIVATE_KEY_FILE`, `ARWEAVE_JWK_FILE`; dosyalar varsayılan olarak
  `secrets/wallets/` altında (dizin 0700, dosya 0600). `.env`'deki eski satırlar (`SEPOLIA_PRIVATE_KEY`, `SOLANA_PRIVATE_KEY`,
  `ARWEAVE_JWK_*`) artık okunmaz.
- **Gerekçe:** `.env` sık açılan, kopyalanan bir dosyadır; anahtar ayrı dosyada olunca `.env`'in kendisi cüzdan taşımaz, izni ve yeri
  anahtar başına denetlenir. Diğer sır dosyalarıyla (seed'ler, TLS anahtarları) aynı düzen.

### Anahtar yalnızca kurulum arayüzünden — soru (kullanıcı, 2026-12-21)
- **Soru (Faz 10'dan açık):** panel başka bir makinedeyken anahtar girilirse bağlantı TLS ile korunur mu?
- **Seçenekler:** anahtar yalnızca ana makinedeki kurulum arayüzünden (127.0.0.1) girilir, panel adres ve bakiyeyi gösterir (önerilen)
  · panel de admin-api üzerinden yazar, 127.0.0.1 dışında TLS zorunlu.
- **Karar: yalnızca kurulum arayüzü.** Ağdan hiçbir sır geçmez; TLS sorusu doğmaz. Panelin "Cüzdanlar" ekranı anahtar almaz; adresi ve
  bakiyeyi gösterir, anahtarın `make setup-ui` ile girildiğini söyler. Faz 10'un kısmi kararı ("panel yalnızca yazar") bu yolla
  karşılanır: yazan kurulum arayüzüdür.

### Rapor ekleri — soru (kullanıcı, 2026-12-21)
- **Soru (Faz 12, "Raporlarda cihaz bilgisi ve okunaklılık"):** raporlara güç kaynağı ve işlemci hızı, uyku denetimi, Postgres'in yeri,
  ana ağ gas tahmini eklensin mi?
- **Karar:** **Postgres'in yeri** (Docker Engine ya da Docker Desktop'ın sanal makinesi; sanal makinenin çekirdek sayısı ve belleği)
  ve **ana ağ gas tahmini** (Sepolia'da harcanan gas, koşu günündeki ana ağ gas fiyatıyla; "tahmin" diye işaretli; CI'da istek yok)
  eklenir. Güç kaynağı, koşu boyunca işlemci hızı ve uyku denetimi eklenmez.
- Cihaz bilgisi yalnızca: cihaz modeli (üretici + model adı), işlemci, RAM, işletim sistemi. Rapora asla yazılmaz: seri numarası, UUID,
  makine adı, kullanıcı adı, IP/MAC adresi, ev dizini yolu (testle zorlanır).

### Cüzdan dosyaları ve `.env`'e yazım — teknik (PR 1, 2026-12-21)
- **Dosya biçimleri:** Sepolia: `0x` + 64 hex (metin, sondaki satır sonu okunurken atılır). Solana: Phantom'un dışa aktardığı base58,
  64 bayt (seed ‖ açık anahtar). Arweave: cüzdanın JWK dosyası (JSON, RSA, bütün özel alanlar). Okuyucular dosyayı yalnızca düzenli
  dosya (bağlantı değil) ve grup/başkalarınca okunamıyorsa (0600) okur; hata mesajlarında değer yok.
- **Okuyucular:** `crates/chain` (`Settings`; dosya yalnızca bir Sepolia hedefi kurulurken okunur, anvil koşuları dokunmaz; yalnızca
  okuyan admin-api yolu dosyaya hiç bakmaz), `services/arweave-writer` (turbo-dev, arweave-mainnet), `scripts/deploy-contracts.mjs`,
  `make doctor` (biçim + adres). Ortak Node modülü `scripts/lib/wallets.mjs` (bağımlılıksız; yazıcı da kullanır).
- **Eski satır:** `.env`'de eski bir cüzdan satırı doluysa anahtarı kullanacak program başlamaz ve `make wallets-migrate`'i söyler;
  `make doctor` sorun sayar. Sessizce yok sayılmaz: anahtarın `.env`'de kaldığı fark edilsin.
- **`make wallets-migrate`:** eski satırları `secrets/wallets/` altındaki 0600 dosyalara taşır, ilk satırın yerine `*_FILE=` yolunu
  yazar, cüzdanın öteki eski satırlarını siler; `.env`'in başka satırına dokunmaz. Hiçbir şeyin üzerine yazmaz (var olan dosya ya da
  dolu `*_FILE` o cüzdanı durdurur), biçimi bozuk anahtarı taşımaz, değer basmaz; terminalde sorar, terminal yoksa `--yes` ister; CI'da
  çalışmaz. Proje sahibi kendi `.env`'i için kendisi çalıştırır.
- **`.env`'e yazım** (`scripts/lib/envfile.mjs`, `updateEnvFile`; task.md Faz 13): yalnızca değişen `KEY=` satırları değişir (yer,
  `export ` öneki ve satır sonu korunur), yorum, boş satır ve sıra bayt bayt kalır; olmayan anahtar sona eklenir; `.env` yoksa
  `.env.example`'ın kopyasından başlanır; aynı dizinde geçici dosyaya (O_EXCL, 0600) yazılır, diske işlenir, `.env`'in üzerine yeniden
  adlandırılır; sonuç 0600. Bağlantı olan `.env`, CI ve uçtan uca katmanları reddedilir. Değer, okuyucunun aynen geri okuyacağı biçimde
  yazılır (gerekirse tek ya da çift tırnak); satır sonu ya da iki tür tırnak içeren değer yazılamaz.

### Kurulum arayüzü — teknik (PR 2, 2026-12-21)
- **`make setup-ui`** (`apps/setup-ui`, Node, yeni bağımlılık yok): yalnızca `127.0.0.1:SETUP_UI_PORT`'ta dinler; başka adres ayarı yoktur.
  CI ve uçtan uca katmanlarında başlamaz. Terminale `http://127.0.0.1:<port>/#login=<belirteç>` yazar: belirteç parçada (fragment)
  olduğu için istek adreslerine ve Referer'a girmez; sayfa onu bir kez `/api/login`'e gönderir. Yalnızca belirtecin SHA-256'sı
  tutulur; bağlantı bir kez ve 5 dakika çalışır, Enter yenisini verir (eskisi geçersiz olur). Admin panelinin (`admin-cli panel`)
  deseni.
- **Oturum:** `zkv_setup` çerezi (`HttpOnly; SameSite=Strict; Path=/api`); 30 dakika kullanılmazsa biter. **Başka siteler:** her
  istekte `Host` bu sunucu olmalı (DNS rebinding); tarayıcının `Sec-Fetch-Site`'ı same-origin olmalı; her POST bu sunucunun `Origin`'i,
  JSON gövde ve oturumun CSRF belirtecini (`X-CSRF-Token`) ister. Gövde en çok 64 KiB. Her yanıt `no-store`, sıkı CSP, çerçeve yok,
  Referer yok.
- **Hiçbir yanıt sır taşımaz:** durum yanıtı alan başına "ayarlı / boş", sorun (değersiz neden), cüzdanlar için türetilen açık adres,
  sır olmayan ayarlar için değerin kendisi (bütçeler, imzalayıcı, keystore yolu). Bakiyeler (Sepolia ETH, devnet SOL, Turbo test
  kredisi: `payment.services.ar-io.dev/v1/account/balance/solana`) açık adresle sorulur; ayarlı RPC adresi kullanılır ama yanıta
  girmez, başarısız soru "okunamadı" olur (hata metni aktarılmaz). Hiçbir şey loglanmaz.
- **Kayıt:** bütün değerler önce denetlenir (doctor'ın adres türetmeleri, URL, ondalık, Etherscan anahtarı); biri bozuksa hiçbir şey
  yazılmaz. Cüzdan anahtarı `secrets/wallets/` altındaki 0600 dosyaya (ayarlıysa yalnızca sayfadaki onayla, geçici dosya +
  yeniden adlandırma ile değiştirilir), yolu ve öteki ayarlar `.env`'e (`updateEnvFile`). Aynı cüzdanın eski `.env` satırları
  silinir. Yalnızca listelenen anahtarlar yazılır; ana ağ özel anahtarı için alan yoktur ve keystore yolu alanı özel anahtar
  biçimindeki değeri reddeder. Yalnızca boş bırakılabilen ayarlar (RPC adresleri, Etherscan, keystore yolu) boşaltılabilir.
- **Gruplar:** Ethereum (Sepolia), Ana ağ, Solana devnet, Arweave (JWK dosyası içe aktarma), ML-DSA, OHTTP, Grafana ve Veritabanı
  (task.md'nin listesine eklendi: `make keys-dev`'in ürettiği parolalar). Geliştirme anahtarı gruplarında "Eksikleri üret" yalnızca o
  grubun eksik dosyalarını üretir, var olana dokunmaz. Eski `.env` cüzdan satırları sayfadan da taşınır (`make wallets-migrate`'in aynısı).
- **Sayfa:** sade HTML ve JS (derleme yok), Türkçe + İngilizce; veriler yalnızca `textContent` ile yazılır; sır alanları
  `type=password`, `autocomplete="off"`, gönderilir gönderilmez boşaltılır. Panelin "Cüzdanlar" ekranı anahtarların burada değil,
  `make setup-ui` ile girildiğini söyler.
- **Claude için engelli:** `make setup-ui` ve `node apps/setup-ui/src/main.mjs` (`.claude/settings.json`). Testler geçici repo
  kopyasında, sunucuyu kod içinden başlatır.


### Cihaz modeli ve makinenin adı — karar (kullanıcı, 2026-12-22)
- **Bulgu:** gizlilik testi bu makinede çakıştı: makinenin adı (hostname) `ThinkPad`, cihaz modeli `LENOVO ThinkPad X1 Carbon Gen 9
  (20XW0055UK)`. "Rapora makine adı yazılmaz" kuralı modeldeki kelimeye takılıyor; koşunun gizlilik denetimi her koşuda başarısız olurdu.
- **Seçenekler:** makinenin adını modelden silmek (`LENOVO X1 Carbon Gen 9`) · modelde izin vermek · makinenin adını değiştirmek.
- **Karar (kullanıcı):** model adı kullanılır. Makinenin adı yalnızca cihaz modeli metninin içinde kalabilir; gizlilik denetimi (koşunun
  son denetimi ve test) modeli çıkardıktan sonra dosyaların geri kalanında makinenin adını, kullanıcı adını ve ev dizinini arar. Model
  firmware'in alanlarından gelir, makinenin adından değil; adın kendisi modelden fazlasını söylemez.
- **Gerekçe:** işlemci tek başına yetmez: aynı işlemci bir dizüstünde ve masaüstünde soğutma ve güç sınırına göre çok farklı hız verir
  (Faz 12'nin güç adaptörüyle kısılan koşuları).

### Deney raporları — teknik (PR 3, 2026-12-22)
- **Cihaz** (`run.json` `hardware.device_model`, `hardware.os_version`, `postgres`; `#[serde(default)]`, biçim adı aynı): yalnızca
  `/sys/class/dmi/id/{sys_vendor,product_name,product_version}` (root gerekmez; seri numarası ve UUID dosyaları açılmaz; firmware'in yer
  tutucuları atlanır; sürüm alanı bir pazarlama adıysa `üretici ad (makine tipi)`), CI'da `GITHUB_ACTIONS` ile runner türü
  (`RUNNER_ENVIRONMENT`, `ImageOS`, `RUNNER_ARCH`); `/etc/os-release`'in `PRETTY_NAME`'i ve çekirdek sürümü. Postgres'in yeri
  `docker info --format '{{.OperatingSystem}}|{{.NCPU}}|{{.MemTotal}}'` ile (yalnızca bu üç alan; işletim sisteminin adı yalnızca motoru
  belirler, saklanmaz; en çok 10 s). `docker inspect` ve `docker compose config` kullanılmaz.
- **Birimler:** boyutlar raporun tablolarında ondalık (kB, MB, GB; aralığın iki ucu tek birimde), tam baytlar CSV'de. RAM ve Postgres'in
  belleği işletim sisteminin verdiği gibi GiB (eskiden "GB" yazıyordu, değer GiB'di: etiket düzeltildi).
- **Oyların kapladığı alan:** her oy Arweave öğesi olarak (`BallotProofItem`); `summary.json`'ın `sizes`'ına `ballots_sent`,
  `ballots_sent_bytes` (reddedilenler dahil), `ballots_counted_bytes` (misafirin oyu dahil); yanında Arweave'e yüklenen toplam.
- **Ana ağ fiyatları** (`spending.json` `mainnet`, admin-api `prices::MainnetPrices`): SOL kuru (Coinbase), 1 SOL'un winc'i (Turbo ödeme
  servisi), Ethereum ana ağının gas fiyatı (`eth_gasPrice`, anahtarsız herkese açık RPC `ethereum-rpc.publicnode.com`, önce
  `eth_chainId` = 1 denetlenir; operatörün ana ağ RPC adresi kullanılmaz: API anahtarı taşıyabilir). `PRICE_FEED=off`'ta ve okunamazsa
  2026-12-22'nin yerel değerleri ("tahmin (yerel değer, tarih)"): 0,1 gwei, 1 SOL = 18.738.207.433.997 winc, 1 SOL = 57,38 USD.
  Yeni bağımlılık yok.
- **Ana ağ gas tahmini Anvil'e de:** Sepolia'nın yanında Anvil koşularında da gösterilir: gas aynı sözleşmelerin gas'ıdır, yapay olan
  yalnızca fiyattır; ana ağ gas fiyatıyla çarpım yerel koşuda da anlamlı bir tahmindir.
- **SOL karşılığı yalnızca turbo-dev'de:** harcanan kredi, Turbo'nun SOL fiyatıyla SOL'a çevrilir (kredinin SOL olarak maliyeti); ArLocal
  ücret almadığı için satır gösterilmez. Toplam USD kredinin USD kurundan hesaplanmaya devam eder (iki kez sayılmaz).
- **Okunaklılık:** "Koşu ve cihaz" tablosu raporun başında (summary.md ve report.html aynı satır üreticisinden); boyutlar ve oyların
  alanı ayrı kartlarda, sabit sırada; kur satırındaki çift parantez kalktı; test ağının parası için açık not; süreler dakika ve saatle;
  yükleme tablosunda toplam satırı; `make report-paper`'a cihaz, RAM, işletim sistemi, Postgres, oyların alanı ve tahmin satırları.
  Grafikler aynı (tek seri, aynı palet); yüklemelerin grafiğinin başlığı birimini söylüyor.

## Faz 14 — 2026-12-22

Gerçek ağ denemeleri (Sepolia + turbo-dev). Dallar `faz-14-<kısa-ad>`. Sepolia ve turbo-dev koşularını proje sahibi çalıştırır;
Claude komutu ve tahmini hazırlar. Ana ağ komutlarını yalnızca proje sahibi çalıştırır.

### Faz başı denetimleri (2026-12-22)
- Faz 13'ün PR'ları (#44–#46) birleştirildi; `main` `b4ecda4`.
- Plonky3-recursion PR #484 hâlâ açık (son güncelleme 2026-11-12); özyineleme sabiti değişmez.
- devtool `--eth sepolia`'yı henüz kabul etmiyor ("phase 14"): Sepolia koşularından önce açılacak.

### S14.1 Sepolia işlem cüzdanı — soru (kullanıcı, 2026-12-22)
- **Seçenekler:** ana cüzdandan ayrı, deneme başına küçük miktar aktarılan bir işlem cüzdanı (önerilen) · ana Sepolia cüzdanı.
- **Karar: ana Sepolia cüzdanı** (`SEPOLIA_PRIVATE_KEY_FILE`, kurulum arayüzünden). Her Sepolia denemesinden önce `anvil-fork` tahmini
  (gas, SepoliaETH, USD karşılığı) gösterilir ve proje sahibinin onayı alınır; koşuyu proje sahibi çalıştırır.

### S7.2 N_e kaydının Sepolia ölçümü — soru (kullanıcı, 2026-12-22)
- **Bağlam:** Anvil'de 1.024 N_e: toplu kök + olay 1,69 M gas (karar), tek tek yuva 24,4 M. Bir oylamanın modu ilk yazımda sabitlenir.
- **Seçenekler:** 64 oyda iki koşu (önerilen) · yalnızca `anvil-fork` tahmini · ölçülmez.
- **Karar: 64 oyda iki koşu**, Sepolia'da bir kez toplu (`NULLIFIER_MODE=batch`), bir kez tek tek yuva (`slots`); gas, ücret ve dahil
  edilme süresi karşılaştırılır. 256 ve 1.024 için `anvil-fork` tahmini.

### PR planı — soru (kullanıcı, 2026-12-22)
- **Karar: beş PR.** (1) turbo-dev'de açıkça istenen ücretli yükleme ve `--bench` ile `--turbo-dev` (xhigh); (2) devtool'da Sepolia
  profili, her denemeden önce `anvil-fork` tahmini ve onay sorusu (xhigh); (3) 64 / 256 / 1.024 oylu koşuların raporları ve S7.2
  (high); (4) işçinin eşzamanlılığı ve Postgres'in ayarı, gerçek ağ ölçümleriyle (high); (5) `docs/mainnet-runbook.md` (xhigh).

### turbo-dev'de kredi alma ve harcama sınırı — soru (kullanıcı, 2026-12-22)
- **Bulgu:** yazıcı Turbo'ya önceden imzalanmış öğeleri anahtarsız istemciyle yükler; ücret yayıncı cüzdanının Turbo kredi bakiyesinden
  düşer. Yükleme sırasında SOL'dan otomatik kredi alma yoktur (SDK'nın `OnDemandFunding`'i yalnızca kimlikli yüklemelerde). 1.024 oyluk
  ücretli koşudan önce cüzdana devnet SOL ile kredi yüklenmelidir.
- **Kredi alma — seçenekler:** yazıcıya `topup` komutu (önerilen) · proje dışından, Turbo'nun kendi CLI'ıyla.
- **Karar: yazıcıya `topup` komutu.** Yalnızca turbo-dev; Turbo SDK'nın `topUpWithTokens`'ı ile devnet SOL'dan kredi. Önce miktarı,
  bakiyeyi ve karşılığı gösterir, terminalde yazılı onay ister, üst sınırı vardır. Proje sahibi çalıştırır (Claude'a engelli).
- **Harcama sınırı — seçenekler:** tahminin 1,5 katı (önerilen) · ayarla verilen üst sınır · sınır yok.
- **Karar (kullanıcı): tahminin 1,5 katı, ama sınıra gelince sorsun.** Koşunun başında tahmin hesaplanır; yazıcı o koşuda harcanan kredi
  sınıra ulaşınca işi kuyrukta bırakıp durur (çıkış kodu 4). `scripts/e2e` terminalde sınırı bir o kadar artırmak isteyip istemediğini
  sorar; "evet" derse yazıcı yeni sınırla yeniden başlar, demezse koşu durur.

### turbo-dev'de ücretli yükleme ve ölçüm — teknik (PR 1, 2026-12-22)
- **Yazıcı:** `estimate --voters N --profile P` (salt okunur): tahmini bayt = 4 MB + N × seçmen başına bayt (BabyBear⁴ 150 kB,
  BabyBear⁸ 405 kB; Faz 12'nin 1.024 oyluk koşularından, yukarı yuvarlanmış), Turbo'nun bu bayt ve 1 SOL için fiyatı
  (`payment.services.ar-io.dev/v1/price/bytes/…`, `/v1/price/solana/…`), SOL karşılığı ve 1,5 kat sınır. Ücretsiz 100 MiB
  düşülmez. `run --allow-paid --max-winc N`: çalışmada harcanan kredi N'ye ulaşınca iş bitince durur (çıkış kodu 4).
- **`topup --sol X`** (`src/funding.mjs`, `make turbo-dev-topup SOL=X`): Turbo SDK'nın `TurboAuthenticatedPaymentService.topUpWithTokens`'ı
  ve `SolanaToken`'ı (yeni bağımlılık yok). İşlem imzası Node'un Ed25519'u ile (`transactionSignerFromSeed`): arbundles'ın
  `HexSolanaSigner`'ı mesajın hex metnini imzalar, Solana işlemi için olmaz. Denetimler: yalnızca turbo-dev; Solana RPC'nin genesis
  hash'i devnet'inki (`SOLANA_RPC_URL`, boşsa `api.devnet.solana.com`); bir seferde en çok 1 SOL; bakiye miktar + ücretten az değil;
  terminalde "topup". `.claude/settings.json` hedefi ve komutu yapay zekâ araçlarına yasaklar.
- **`scripts/e2e --turbo-dev [--bench N] [--allow-paid]`** (`make e2e-turbo-dev VOTERS=N PAID=1 PROFILE=…`): `--bench` ile ölçümün
  oylaması ve deney raporu. Servisler durunca bağımsız doğrulayıcı Anvil'den ve turbo-dev ağ geçidinden okur; ağ geçidi öğeleri
  hemen bulmayabilir, kısa denetim dakikada bir en çok on kez denenir. `--allow-paid`: tahmin onay sorusundan önce gösterilir;
  yazıcı sınırda durursa betik "evet" ile yeni bir yazıcıyı aynı sınırla başlatır (bir sınır daha harcanabilir).
- **Denenmedi:** gerçek turbo-dev koşusu ve gerçek `topup` (proje sahibi çalıştırır). Testler sahte servislerle.

### Açık issue'lar ve Dependabot'un iki güncellemesi — soru (kullanıcı, 2026-12-22)
- **Issue #2 (admin CLI) ve #4 (Raporlar sayfası) — seçenekler:** kısa notla kapat (önerilen) · kalan işe göre güncelle · dokunma.
- **Karar: kısa notla kapatıldı.** #2'nin işi PR #20 ve #21'de bitti; admin-api'nin okuma uçları için terminal komutu yok, panelden okunur.
  #4'ün sayfası PR #41 ile geldi; devtool'un deney raporları panelde değil, `reports/` altında kalır.
- **Dependabot #26 (`bs58` 5 → 6) ve #27 (`arweave` 1.15.7 → 3.1.0) — seçenekler:** 2. PR'dan önce ayrı küçük bir PR (önerilen) ·
  Dependabot yeniden temellendirsin · Faz 15'e bırak.
- **Karar: ayrı küçük PR** (#48, dal `faz-14-writer-deps`), sürümler tam sabit. İkisi de MIT; yeni kopyalar yalnızca `services/arweave-writer`
  altında, Turbo SDK ve arbundles kendi eski sürümlerini kullanmayı sürdürür.
- **İnceleme:** `bs58` 6 yalnızca paket biçimini değiştirir (ES modülü, `base-x` 5); çözdüğü baytlar zaten `Buffer.from` ile sarılıydı.
  `arweave` 3 WebCrypto'ya geçti: kripto sonuçları `Buffer` değil `Uint8Array`, `timeout` (20 s) yeniden işliyor. Yazıcı bu paketi yalnızca
  ArLocal taşıyıcısında kullanır (geçici anahtar, işlem imzası, gönderme); turbo-dev yolu ve oylama öğelerinin imzası etkilenmez. Kod
  değişmedi.

### Sepolia harcama sınırı — soru (kullanıcı, 2026-12-22)
- **Bağlam:** `SEPOLIA_BUDGET_ETH` (0,1) tek yazımın sınırıydı; birleştiricinin döngüsü Sepolia'ya yazmıyordu. Paket Sepolia'da ~575 M
  gas'tır: 0,1 SepoliaETH ancak ~0,14 gwei'e kadar yeter.
- **Seçenekler:** koşunun bütün yazımları `SEPOLIA_BUDGET_ETH` ile sınırlı, sınırda yazıcı durur ve betik terminalde sorar (önerilen) ·
  her işlemden önce sormak · yalnızca gas fiyatı tavanı.
- **Karar (kullanıcı): birincisi, ama yönetim panelinden de denetlenebilsin.**
- **Sınır oylamanındır** (göç `0010`, `spending_limits`): izin verilen toplam ve beklerken kalan yazımların tahmini. Harcanan ayrıca
  tutulmaz, `chain_transactions`'taki Sepolia ücretlerinin toplamıdır; yarıda kalan yazım sayılır. Her onay bir adım
  (`SEPOLIA_BUDGET_ETH`) ekler. `SEPOLIA_MAX_GAS_GWEI` ayrıca geçerlidir ve onayla artmaz.
- **Kim izin verir:** `aggregator run --allow-sepolia` (`scripts/e2e`, sahibin yazdığı "sepolia" sözcüğünden sonra) ilk adımı baştan verir.
  Bu bayrak olmadan sınır 0'dır: yazım hemen bekler. Sınırda iş `spending_limit` sözcüğüyle durur; devamı için ya terminalde
  `aggregator allow-more` ("evet") ya da panelde oylamanın "Sepolia harcaması" bölümündeki düğme
  (`POST /v1/admin/elections/{id}/allow-spending`, denetim kaydında `allow_spending`). Panel ilk adımı da verebilir.
- **Bir onay bir kez sayılır:** onay, kişinin ekranda gördüğü sınırı taşır; sınır o arada değiştiyse ya da yazım beklemiyorsa hiçbir şey
  olmaz (panelde 409). İki yerden aynı anda verilen onay iki adım eklemez.
- **Panel para harcamaz:** yönetim API'sinde cüzdan anahtarı yoktur; yalnızca sınırı yükseltir ve işi kuyruğa geri koyar. Ana ağa döngü
  hiç yazmaz.

### Sepolia koşusu ve `anvil-fork` tahmini — teknik (PR 2, 2026-12-22)
- **`devtool estimate`** (`make estimate-sepolia VOTERS=64,256,1024 PROFILE=babybear4,babybear8 NULLIFIERS=batch,slots`): Sepolia'nın o
  anki bloğundan yerel kopya (Amsterdam kuralları) ve boş bir Osaka zinciri; aynı yazım (paket, kayıt, N_e listesi) ikisinde de çalışır.
  Kaleme göre işlem, gas, SepoliaETH (%20 payla), USD karşılığı, ana ağ bugün (Osaka gas'ı) ve Glamsterdam sonrası. Anahtar okumaz, ağa bir
  şey göndermez. Paket boyutu ölçülen en büyük değerlerdir (en az iki grup 369.772 B, tek grup 432.380 B, BabyBear⁸ 3.413 B), baytlar rastgele.
- **`make e2e-sepolia VOTERS=64 NULLIFIERS=batch|slots`** (yalnızca proje sahibi; `ETH_PROFILE=sepolia`, `APP_ENV=dev`, `public` dışı
  şemalar): tahmin, cüzdanın bakiyesi ve sözleşmeler (`aggregator preflight`, salt okunur), sonra "sepolia" sözcüğü. `TURBO=1` öğeleri
  turbo-dev'e yükler. Servisler durunca bağımsız doğrulayıcı sonucu sahibin düğümünden değil, herkese açık bir düğümden okur.
- **S7.2 koşuları BabyBear⁴ iledir** (kullanıcı): paket Sepolia'da yalnızca bu profilde büyüktür; BabyBear⁸ için tahmin yeter.
- **Bulgu, fiyat:** bütçe denetimleri `eth_gasPrice`'a bakıyordu; gönderilen işlemin bahşişi (priority fee) ise ücret geçmişinden gelir.
  Sepolia'da taban ücret çoğu zaman sıfıra yakındır ve bahşiş ücretin çoğudur: aynı anda `eth_gasPrice` 12.880 wei iken bahşiş 1.309 wei ile
  0,05 gwei arasındaydı. Denetim gerçek harcamayı küçük görebilirdi. **Düzeltildi:** tahmin, tavan ve sınır taban ücret + bahşişle hesaplanır;
  işlemin azami ücreti (max fee) de kalan sınıra göre kısılır, yani ücret × gas sınırı onaylananı aşamaz. Sözleşme dağıtımı da böyledir.
- **Bulgu, eski olaylar:** herkese açık Sepolia düğümü (publicnode) olayları (`eth_getLogs`) yalnızca son ~10.000 blok için tutar. Yazıcı ve
  panelin son işlemler listesi artık yeniden eskiye arar ve düğümün silmiş olduğu yerde durur; süren bir yazım kendi parçalarını bulur.
- **Bekleyen işlem varken yazım başlamaz:** cüzdanın onaylanmamış bir işlemi varsa (yarıda kesilen koşu) yeni işlem gönderilmez, iş sonra yeniden
  denenir; aynı parça iki kez ödenmez.
- **Rapor:** `summary.md`, `report.html` ve `spending_items.csv` harcamayı kaleme göre verir (paket, kayıt, N_e listesi), birim SepoliaETH'dir,
  her kalemin ortalama dahil edilme süresi (gönderimden makbuza) yanındadır.
- **Prova:** bütün akış, zincir kimliği 11155111 olan yerel bir Anvil'e karşı Anvil'in açık test anahtarıyla koşuldu (8 seçmen, `slots`, sınır
  bilerek küçük): yazım sınırda durdu, onaydan sonra sürdü, bağımsız doğrulayıcı VALID dedi. Gerçek Sepolia'ya işlem gönderilmedi.

### PR sırası: işçi ve Postgres, raporlardan önce — karar (kullanıcı, 2026-12-22)
- **Bağlam:** 3. PR (64 / 256 / 1.024 oylu koşuların raporları ve S7.2) proje sahibinin Sepolia ve turbo-dev koşularını bekliyor.
- **Karar: 4. PR (işçinin eşzamanlılığı ve Postgres'in ayarı) önce yapılır.** Değerler yerelde, Anvil ve ArLocal'la ölçülerek seçilir ve
  proje sahibinin gerçek ağ koşularıyla 3. PR'da doğrulanır; o zamana kadar geçicidir.

### Çelişen dört kural — soru (kullanıcı, 2026-12-22)
- **`target/debug` 30 GB'ı aşınca** (CLAUDE.md "önce sorulur" diyordu, 2026-12-17'deki istek birikmesine izin vermemekti) — seçenekler:
  sormadan temizle ve haber ver (önerilen) · her seferinde sor. **Karar: sormadan temizle, haber ver.** Yalnızca `target/debug`, derleme
  yokken.
- **BlueOak-1.0.0** (Faz 0'dan beri `scripts/licenses.mjs` ve `deny.toml`'da izinli, belgelerde eksikti) — seçenekler: belgelere ekle
  (önerilen) · ekleme. **Karar: CLAUDE.md ve CONTRIBUTING.md'ye eklendi.** Denetimler değişmedi.
- **`.env.ci` ve `.env.e2e`'nin okunması** (proje sahibinin genel kuralı `.env.*`'ı yasaklıyor, projenin kuralı `.env.ci`'ye izin
  veriyordu) — seçenekler: bu projede ikisi de serbest (önerilen) · genel kurala da yaz · her seferinde sor. **Karar: bu projede ikisi de
  serbest.** Repodadırlar ve sır içermezler (`scripts/test/env-files.test.mjs`); genel kural dosyası değişmez.
- **`make doctor`** — seçenekler: her seferinde sor (önerilen) · yalnızca ilk seferde · her oturumda bir kez. **Karar: her seferinde
  sorulur.** Değer basmaz, ama `.env`'i ve sır dosyalarını açar.

### İşçinin eşzamanlılığı ve Postgres ayarı — teknik (PR 4, 2026-12-22)
Tablolar: [`METRICS.md`](METRICS.md), "Faz 14 ölçümleri — işçinin eşzamanlılığı ve Postgres ayarı".
- **Karar: `VERIFIER_CONCURRENCY=8`** (`.env.example`, `.env.ci`; önceden 4; artırılmasını proje sahibi onayladı) — denenenler: 4 · 8 · 16 · 32.
  Kural ölçümden önce kondu: iki profilde de p90'ı %10'dan fazla iyileştirmeyi bıraktığı yerdeki en küçük değer. 1.024 seçmende
  BabyBear⁸'de p90 oylarda 1.494 → 783 ms, taahhütlerde 1.176 → 555 ms; 16 ek kazanç getirmez. BabyBear⁴ değişmez (243 → 226 ms).
- **Karar: Postgres'te yalnızca `max_connections=150`** (`deploy/docker-compose.yml`). `shared_buffers`, `wal_buffers` ve `max_wal_size` tek tek
  denendi, 256 seçmende fark çıkmadı. `fsync`, `synchronous_commit` ve `full_page_writes` kapatılmaz: seçmene verilen fiş çökmede
  kaybolmamalıdır; bir test bunu ve bağlantı sayısını denetler.
- **Geçici:** değerler proje sahibinin gerçek ağ koşularıyla (3. PR) doğrulanır.
- **Neden yavaş:** işçinin işi altı adıma bölündü (`job_phase_seconds`: alma, okuma, denetim, imza, karar yazma, commit). Süre Postgres'le
  gidiş gelişlerde geçer, ispat denetiminde değil; işlemci doluyken bir gidiş geliş 0,24 ms'den 4–10 ms'ye çıkar. `NOTIFY`'lı commit'lerin
  sırası (Postgres 18, `async.c`) görünür ama küçüktür; kuyruk protokolüne dokunulmadı.
- **Açık öneri, yapılmadı:** kalan süreyi kısaltmanın yolu bir işin Postgres'le daha az konuşmasıdır (sorguları birleştirmek). Karar zincirine
  dokunduğu için ayrıca sorulur.
- **devtool'un saati:** karar süresi artık istek gönderilirken başlar; devtool'un kendi istek sırası ayrı bir aşamadır (`request_wait`). Önceki
  raporlar sırayı içerir ve öyle işaretlenir.
- **`--voting-only`:** oylama son kararla biter; zincire yazım, birleştirme ve deney raporu yoktur. Yalnızca Anvil ve ArLocal ile. Pencereleri
  bir dakika uzundur: takvim, boş makinede üretilen tek ispattan hesaplanır ve yük altında kısa kaldığı görüldü (1.006/1.024 taahhüt).
- **Ölçümün koşulları:** adaptör takılı, tek güç modu, koşular arasında soğuma; koşu sırasında değişen güç modu koşuyu geçersiz kılar. İlk
  1.024'lük tur bu yüzden sayılmadı.

### Kurulum sayfası daha anlaşılır — istek (kullanıcı, 2026-12-22)
- **Sorun:** proje sahibi Sepolia anahtarını girerken takıldı. Sayfa MetaMask'ın verdiği biçimi (`0x`'siz) reddediyor, yalnızca "0x + 64 hex"
  diyordu; kurtarma kelimeleriyle özel anahtarın farkı yazmıyordu. Ağ seçimi için `.env`'de dört satır elle değiştirilmeliydi.
- **Karar: sayfa yapıştırılanı tanır** (`public/key-check.js`, sayfa ve sunucu aynı işlevi kullanır): kurtarma kelimeleri, adres, öteki
  zincirin anahtarı, eksik anahtar adıyla söylenir ve gönderilmez. `0x` yoksa eklenir; dosyadaki biçim değişmedi (`0x` + 64 hex).
- **Kurtarma kelimeleri için alan yok** (kullanıcı sordu): onlar cüzdanın bütün hesaplarını açar, projeye tek bir deneme hesabının anahtarı
  yeter. Yapıştırılırsa alan hemen boşaltılır.
- **Ağ seçimi bir düğme:** "Deneme ağlarını kullan" `ETH_PROFILE=sepolia`, `ARWEAVE_PROFILE=turbo-dev` ve iki veritabanı için `sepolia` şemasını
  yazar; geri dönüş düğmesi yerel değerleri. Ana ağ burada seçilemez. Sayfa sonra çalıştırılacak komutları gösterir.
- **Düzen (kullanıcı: "çok doğrusal, sekmeler iyi olur"):** üç sekme: deneme koşusu, ana ağ, geliştirme anahtarları. İlk sekme dört adımdır (Sepolia
  cüzdanı, Solana cüzdanı, ağ, koşunun komutları); biten adım katlanır, sıradaki açıktır. Varsayılanı yeterli ayarlar katlanır, cüzdan
  alanlarında adım adım kılavuz vardır, hata ve onay alanın yanında görünür.
- **Düzeltilen iki hata:** bakiyeler gelince yazılmakta olan alan boşalıyordu; değiştirilen cüzdan için "Değişiklik yok" yazıyordu.

### İlk gerçek ağ koşusunun takıldığı yer — düzeltme (2026-12-22)
- **Bulgu (kullanıcının ilk Sepolia + turbo-dev koşusu):** yeni `sepolia` şemasında yazıcının koşudan önceki bakışı (`preflight`) "the voting
  database is not migrated" deyip durdu: tablolar ancak onaydan sonra kuruluyor. Seçim başlamamıştı, ağa bir şey gönderilmedi.
- **Düzeltme:** tablosu olmayan şemada bekleyen öğe yoktur, bakış bunu söyler ve sürer; `scripts/e2e` bakıştan önce Postgres'i başlatır.

### Koşunun soruları — düzeltme (kullanıcı planı onayladı, 2026-12-23)
- **Bulgu:** kullanıcı `sepolia` yazdığı halde koşu iptal oldu. Betik çalışırken basılan tuşlar terminalde bekleyip cevabın başına eklenmişti
  (sahte terminalde yinelendi: önceden basılan `jl`, cevabı `jlsepolia` yapıyor). Bir önceki deneme de `turbo-dev --allow-paid` yazıldığı için,
  nedeni söylenmeden iptal olmuştu.
- **Karar** (`scripts/lib/confirm.sh`): sorudan önce basılan tuşlar atılır; yanlış cevap gösterilir ve en çok üç kez sorulur; boş Enter iptaldir.
  Onay hâlâ yalnızca kelimenin kendisidir. Soru görünmeden yazılan onay da sayılmaz, harcama sınırındaki `evet` dahil.
- **Aynı anda iki koşu:** port denetimi sorulardan sonra yinelenir. Önceden, soruda bekleyen ikinci koşu ilkinin seçim verisini silebilirdi
  (`reset-schema`).
- **Kapsam dışı:** `deploy-contracts`, `turbo-dev-topup` ve ana ağ sorusu; orada da fazladan tuş yalnızca iptal ettirir.

### S7.2 sonucu: `batch` kalır, mimari değişmez — karar (kullanıcı, 2026-12-23)
- **Ölçüm** (Sepolia, 63 kayıt): `batch` 476.758 gas, `slots` 7.414.029 gas (15,6 kat). 1.024 kayıtta yerel ölçüm: Osaka'da 14, Amsterdam'da 53
  kat. Tablo: `docs/METRICS.md`, "Sepolia ve turbo-dev'de 64 seçmen".
- **Seçenekler:** `batch` kalsın (önerilen) · `slots` · `batch` ve ona eklenen bir Merkle kökü.
- **Karar: `batch` kalır; sözleşme ve mimari bu noktada değişmez.**
- **Gerekçe:** iki yöntemde de aynı N_e'nin ikinci yazımını sözleşme reddeder. `slots`'un tek fazlası, başka bir sözleşmenin tek bir kaydı
  sorabilmesidir; böyle bir sözleşme yok. Sözleşme iki modu da taşır, yani ileride yeni bir oylama `slots` ile açılabilir.
- **Kalıcılık:** `batch`'te listenin kendisi olay kaydıdır (event log) ve düğümler onu silebilir. Sayı, son değer ve SHA-256 zinciri sözleşmenin
  deposunda kalır; doğrulayıcı Arweave'deki listeyi bunlarla karşılaştırır, olaylara ihtiyaç duymaz. Özet, kaybolan listeyi geri getirmez:
  bağımsız kopyaların tutulması ana ağ kılavuzuna (5. PR) yazılacak.
- **Bakılan öteki yollar:** SSTORE2 listesi kalıcıdır, ama Amsterdam'da `batch`'in ~24 katıdır (hesap). Blob'lar ~18 gün sunulur ve KZG'ye (eliptik
  eğri) dayanır. L2 ve öteki veri katmanları ek güven ister. Merkle kökü tek kayıt sorgusu için en ucuz ek görünür, ama ölçülmedi.
- **Bilinen sınır:** `batch` canlı denetimde kullanılamaz (sıra hep artar). Canlı kayıt ayrı bir iştir; oyların zamanını da herkese gösterir.

### 256 ve 1.024 seçmen, ve ana ağın yeni kuralları — teknik (PR 3, 2026-12-23)
- **Kapsam:** Sepolia'da yalnızca 64 seçmenli iki koşu yapıldı (S7.2 sorusunun kararı). 256 ve 1.024 için zincir maliyeti `anvil-fork` tahminidir.
- **İki koşu arasındaki derleme farkı:** `slots` koşusu AVX'siz derlenmişti. Karşılaştırılan gas olduğu için yinelenmedi; süreler raporda ayrıca
  işaretli.
- **Ana ağ tarihi:** Amsterdam kuralları ana ağ için 26 Ocak 2027 14:40 UTC'ye ayarlandı (consensus-specs `mainnet.yaml`, dönem 505.600; 17
  Aralık'ta birleştirildi; ertelenebilir). BabyBear⁴ paketinin gas'ı o günden sonra ~7 kattır. 5. PR'daki kılavuz iki kural setinin maliyetini
  de verecek.

### Ham ölçüm dosyaları git'te arşivde durur — karar (kullanıcı, 2026-12-23)
- **Sorun:** deponun 675.000 satırının 529.000'i `reports/`'taydı; ~516.000'i kimsenin satır satır okumadığı ham ölçümdü (tek tek süreler,
  saniyelik örnekler).
- **Seçenekler:** bütün `reports/` git dışında · yalnızca ham dosyalar arşivde (önerilen) · olduğu gibi.
- **Karar:** her rapor klasörünün ham dosyaları `raw.tar.gz`'ye girer, açık hâlleri `.gitignore`'dadır. Özetler, tablolar, grafikler,
  `report.html` ve ölçüm araçları açık kalır.
- **Gerekçe:** belgeler raporlara bağlantı verir ve sayıların dayanağı depoda kalmalıdır; arşiv ikisini de korur.
- **Denetim:** 216 dosyanın arşivdeki hâli git'teki blob'uyla aynıdır. Aynı dosyalar hep aynı arşivi verir; arşivde kullanıcı adı ve tarih yoktur.
- **Geçmiş değişmedi:** eski commit'lerdeki satırlar GitHub'ın grafiğinde görünür; geçmişi yeniden yazmak önerilmedi.

### Ana ağ kılavuzunun kapsamı — soru (kullanıcı, 2026-12-23)
- **Bulgu (koddan):** uçtan uca bir ana ağ seçimi var olan komutlarla mümkün değil: bildirge üretilemiyor, imzalı sonuç klasöre konmuyor, seçim
  kapanmıyor, Arweave'e ücretli yükleme yok. Sözleşme dağıtımı, okuma ve elle yazım komutları var.
- **Seçenekler:** yalnızca bugün çalışanlar, eksikler listede (önerilen) · önce eksikleri kapatan bir kod PR'ı, sonra uçtan uca kılavuz ·
  yalnızca hazırlık ve maliyet.
- **Karar: yalnızca bugün çalışanlar.** Kod değişmez; eksikler `docs/mainnet-runbook.md`'nin son bölümündedir.
- **Yerel prova (kullanıcı onayladı):** ana ağ komutları, `.env`'i olmayan ayrı bir çalışma kopyasında, zincir kimliği 1 olan yerel Anvil'e karşı,
  Anvil'in açık test anahtarından yapılmış geçici bir keystore ile çalıştırıldı.

### Ana ağ provasının bulguları — teknik (PR 5, 2026-12-23)
- **Amsterdam tarihi yeniden denetlendi:** consensus-specs `mainnet.yaml`, `GLOAS_FORK_EPOCH: 505600`, 26 Ocak 2027 14:40:23 UTC.
- **BabyBear⁴ o günden sonra yazılamaz:** `Fork::of_chain(1)` sabit olarak Osaka'dır. Amsterdam kurallı yerel zincirde `DeployFailed`, gönderilen
  işlem 0. BabyBear⁸ ve sözleşme dağıtımı çalıştı. Düzeltmesi kapsam dışı; eksikler listesinde.
- **`chain preview` ana ağı hep Osaka kurallarıyla çalıştırır:** o tarihten sonra maliyeti düşük gösterir. Ayar yalnızca `.env`'den okunur.
- **`MAINNET_KEYSTORE_PATH`'te `~` açılmıyor:** `.env.example`'daki ve kurulum sayfasındaki örnek tam yola çevrildi. `doctor` `~`'yi açtığı
  için "file present" der; davranışı değiştirilmedi.
- **`1.json` işlemler onaylanmadan önce yazılır:** kılavuz, dağıtımı zincirdeki kodu yerel derlemeyle karşılaştırarak denetler.
- **Arweave ana ağının ücretsiz sınırı** (öğe başına 107.520 B) tek bir oy ispatından küçüktür. (Yanlış çıktı: kayıtlar parçalara bölünür, bağlayıcı olan 10 MiB'lık toplamdır; bkz. "Faz 15".) `ARWEAVE_MAINNET_MAX_AR` harcama sınırı değildir.
- **Osaka'da dağıtım:** 1.390.389 gas (yerel).

## Faz 15 — 2026-12-23

Uçtan uca testler, belgeler, sürüm. Dallar `faz-15-<kısa-ad>`.

### Faz başı denetimleri (2026-12-23)
- Faz 14'ün PR'ları (#47–#56) birleştirildi; `main` `7ba9e48`, `ci`, `e2e` ve `guard` geçti. Birleşen `faz-14-mainnet-runbook` dalı
  proje sahibinin onayıyla silindi.
- Plonky3-recursion PR #484 hâlâ açık (son güncelleme 2026-11-12); özyineleme sabiti değişmez.
- 64 açık Dependabot uyarısı: 62'si `tools/arlocal`, 2'si kök `package-lock.json` (`bigint-buffer`, `elliptic`; ikisinin de düzeltilmiş
  sürümü yok).

### PR planı — soru (kullanıcı, 2026-12-23)
- **Seçenekler:** belgeler tek PR'da · belgeler ikiye bölünür, 5 PR (önerilen).
- **Karar: 5 PR, belgeler ikiye bölünür.** Güvenlik incelemesi ve `SECURITY.md`; ArLocal uyarıları ve Turbo SDK zinciri; `api.md`, port
  tablosu, `database.md` ve koddan sapmayı yakalayan test; `architecture.md`, akışlar, `USER_GUIDE.md`, README; CHANGELOG ve sürüm.
  Aşağıdaki iki kararla bunlara Arweave ana ağı ve arayüz PR'ları, incelemenin bulgularıyla da bir düzeltme PR'ı eklendi.

### Ana ağ denemesi — soru (kullanıcı, 2026-12-23)
- **Ethereum:** ana ağ için ayrılmış para yok; Ethereum Sepolia'da kalır. Kılavuzdaki beş eksik açık kalır.
- **Arweave — bulgu (2026-12-23, `https://upload.ardrive.io/info` ve ar.io belgesi):** ücretsiz sınır öğe başına 107.520 B ve cüzdan
  başına, ayrıca IP aralığı başına ömür boyu toplam 10 MiB. Oy ispatları en çok 100.000 baytlık parçalara bölünür
  (`crates/api/src/publication.rs`), yani öğe sınırına sığar; bağlayıcı olan toplamdır. 64 seçmenli BabyBear⁴ koşuları 9,21 ve 9,24 MB
  yükledi. Faz 14'teki "tek bir oy ispatından küçüktür" notu ve kılavuzdaki karşılığı bu bakımdan yanlıştı.
- **Seçenekler:** bu fazda, belgelerden önce (önerilen) · sürümden sonra · hiç.
- **Karar: bu fazda, belgelerden önce.** Ayrı PR: devtool'da `arweave-mainnet` + Sepolia, yüklemeden önce toplam boyut denetimi ve yazılı
  onay. 64 oyluk tek bir BabyBear⁴ seçimi; koşuyu proje sahibi çalıştırır.

### Arayüzün görünümü — soru (kullanıcı, 2026-12-23)
- **Karar: bu fazda, kullanıcı kılavuzundan önce.** Önce ekranlar proje sahibiyle tek tek gezilir. Renkler morumsu ve siyahımsı
  (`#3d2c6b`, `#5e5190`, `#1e1a2b`, açık zemin `#f6f5fa`); zeytin ve kahverengi yok.

### Oylama sırasında canlı N_e denetimi — soru (kullanıcı, 2026-12-23)
- **Karar: bilinen sınır ve gelecek çalışma olarak kalır;** faz ayrılmadı.

### Güvenlik incelemesinin bulguları — karar (kullanıcı, 2026-12-23)
Kod katman katman okundu (kalan küçük bölümler `SECURITY.md` PR'ında: doğrulayıcının Ethereum ve son ispat kısımları, Arweave yükleme
kuyruğu, taslak uçları, imza panelinin bir bölümü). Oy sahteciliğine, çift oya ya da sır sızıntısına yol açan bir şey bulunmadı. Bulgular:

| # | Önem | Bulgu | Dayanak | Karar |
|---|---|---|---|---|
| 1 | yüksek | Doğrulayıcılar ispatın satır sayısını (trace height) denetlemiyordu: tek bir seçmen birleştirmeyi durdurabilirdi | denendi; servislerdeki etki koddan | düzeltildi (aşağıda) |
| 2 | orta | N_e'nin sıralama anahtarı 62 bit: anlaşan iki seçmen ~2³¹ hash ile çakışan iki N_e bulup birleştirmeyi durdurabilir. Yalnızca BabyBear⁴; çift oy doğmaz | koddan | bilinen sınır; düzeltmesi devre değişikliği ister |
| 3 | orta | Servislerde eşzamanlı bağlantı ve gövde okuma süresi sınırı yoktu; büyük adres tabloları her istekte taranıyordu; aktarıcı ve ağ geçidi gövdeyi kimin sorduğuna bakmadan okuyordu | koddan | düzeltildi (aşağıda) |
| 4 | düşük | Prometheus açıkken 5 s'de bir okunan sayaçlar ve veritabanındaki oy sırası (`seq`) birlikte her oyun zamanını ~5 s'lik aralıkla verir | koddan | bilinen sınır; belgede yazılacak |
| 5 | düşük | Oylama sunucusu fiş imzalama anahtarını yalnızca açık anahtarı türetmek için okuyordu | koddan | düzeltildi (aşağıda) |
| 6 | düşük | İki kod yorumu yanlıştı (hiding PCS'in satır kuralı, aktarıcının bellek sınırı) | koddan | düzeltildi |

- **Seçenekler:** düzeltmeler ayrı PR'da, `SECURITY.md`'den önce (önerilen) · hepsi bilinen sınır olarak yazılır.
- **Karar: 1, 3 ve 5 ayrı PR'da, önce.** Böylece `SECURITY.md` düzeltilmiş hâli anlatır.

### İz yüksekliği — teknik (düzeltme PR'ı, 2026-12-23)
- **Sorun:** satır sayısını ispat taşır (`degree_bits`), yani ispatlayıcı seçer. 128, 512, 1.024, 4.096 ve 16.384 satırlı BabyBear⁴ oy
  ispatları kabul ediliyordu. Birleştirme devresi tek bir ispat şekli için kurulur: dört oydan biri 128 ya da 512 satırlı olunca
  birleştirme 8 denemenin 8'inde başarısız oldu. Böyle bir oy sayılır ve fiş alır, oylama kapandıktan sonra seçim sonuçsuz kalırdı.
  Yayımlanan güvenlik bitleri de yalnızca 2⁸ satır için hesaplanmıştır (BabyBear⁴ oy ispatı tahmini: 2⁸'de 101,5, 2¹⁶'da 93,5).
- **Düzeltme:** iki profilin izin, oy ve anket doğrulayıcıları ilk iş olarak `degree_bits`'in 2⁸ satırınki olmasını ister
  (`rows::check_height`, `CircuitError::Height`). e-Devlet, doğrulama işçisi, birleştirici, yönetimin imza öncesi denetimi ve
  bağımsız doğrulayıcı aynı işlevleri kullanır. Devre, FRI parametreleri ve veri biçimi değişmedi; dürüst ispatlar etkilenmez.
- **Test:** `crates/circuits/tests/trace_height.rs`, önce Plonky3'ün kendi doğrulayıcısının ispatı kabul ettiğini gösterir.

### Bağlantı sınırları — teknik (düzeltme PR'ı, 2026-12-23)
- **Dinleyici başına** (`crates/net/src/limits.rs`): aynı anda 1.024 bağlantı (fazlası sistemin kuyruğunda bekler, reddedilmez); istek
  gövdesi 60 s içinde gelmeli (en büyük istek 1,25 MiB için ~175 kbit/s); `accept` hatasından sonra 50 ms bekleme.
- **Bağlantının ömrü 5 dakika**, sürmekte olan son istek için 60 s daha. Onaylanan listede yoktu: bağlantı sayısı sınırlanınca, cevabını
  okumayan bir istemci yerini süresiz tutabilirdi. En uzun meşru istek yönetimin imza öncesi yeniden sayımıdır (bağımsız doğrulayıcı
  1.014 oyu 7,4–7,6 s'de sayar).
- **Adres ve kimlik tabloları** 100.000 kaydın üstünde en çok 10 s'de bir taranır (`limiter::Pruning`).
- **Aktarıcı ve ağ geçidi** adresi, gövdeyi okumadan önce denetler. `MAX_IN_FLIGHT` (64) gövde geldikten sonra sayılır; önce sayılsaydı
  yavaş gönderen 64 istemci aktarıcıyı kapatırdı. Gelmekte olan gövdeler en çok 1.024 × 1,25 MiB = 1,25 GiB.
- **Kalan sınır:** sınır dinleyici başınadır, adres başına değil. Tek adresten gelen bağlantı seli başkalarını bekletebilir; adres başına
  bağlantı sınırı öndeki güvenlik duvarının ya da ters vekilin işidir. Açık dosya sınırı (`ulimit -n`) 1.024'ün rahatça üstünde olmalıdır.

### Oylama sunucusunun anahtarı — teknik (düzeltme PR'ı, 2026-12-23)
- Oylama sunucusu `SERVER_MLDSA_PUBLIC_KEY_FILE`'ı okur; özel seed yalnızca doğrulama işçisinde kalır. `APP_ENV=dev` iken dosya yoksa
  öteki açık anahtarlar gibi geliştirme seed'inden türetilir.

### Güvenlik belgesi — teknik (`SECURITY.md` PR'ı, 2026-12-23)
- **İnceleme tamamlandı.** Kalan bölümler (doğrulayıcının Ethereum ve son ispat kısımları, Arweave yükleme kuyruğu, taslak uçları, imza paneli)
  okundu; oy sahteciliğine, çift oya ya da sır sızıntısına yol açan bir şey bulunmadı. Belge yazılırken üç bulgu eklendi, üçü de koddan:

| # | Önem | Bulgu | Öneri |
|---|---|---|---|
| 7 | düşük | Oylama sunucusu, doğrulama işçisi, birleştirici, yönetim API'si ve `arweave-writer` veritabanına aynı `voting` rolüyle bağlanır; rol şemanın sahibidir. Biri ele geçirilirse oyları okuyabilir, satırları değiştirebilir. Yanlış sonucu imza öncesi yeniden sayım engeller | Servis başına en az yetkili rol, önce `arweave-writer` için |
| 8 | düşük | Bağımsız doğrulayıcı yalnızca yönetimin anahtarını sabitler; e-Devlet'inkini imzalı bildirgeden alır ve parmak izini göstermez. Yönetim kendi anahtarını e-Devlet diye yazarsa doğrulayıcı fark etmez (seçmen cihazları reddeder) | Parmak izini göstermek ve isteğe bağlı bir `--edevlet-key` |
| 9 | orta | Seçmen uygulaması oylama ağacını oy vermeden hemen önce doğrudan oylama sunucusundan indirir (IP görünür), oyu 0–10 s sonra aktarıcıdan gönderir. Az kişi oy verirken ele geçirilmiş bir sunucu ikisini zamanla eşleştirebilir; e-Devlet'te uygunluk ağacı ile izin isteği arasında aynı bağ vardır (IP ↔ C_e) | Ağacı oy vermeden çok önce indirip saklamak ya da sunucudan bağımsız bir yerden (Arweave) almak; içerik zaten imzayla denetlenir |

- Üçünün düzeltmesi de davranışı değiştirir; şimdilik bilinen sınır olarak yazıldı (`SECURITY.md` L20, L14, L5), düzeltilip düzeltilmeyeceği proje sahibine soruldu (cevap: aşağıda, "Bulgu 7 ve 9").
- **Belgenin biçimi:** her önlemin dayanağı yazılı (T: test dosyası, K: koddan okundu); sınırlar L1–L30 diye numaralı, raporlarda bu
  numaralarla anılabilir.
- **Düzeltilen yanlış ifadeler:** ana ağ kılavuzundaki "her oy ücretlidir" (Arweave) ve `METRICS.md`'deki koşulsuz "zamanlama yok".

### ArLocal uyarıları ve Turbo SDK zinciri — teknik (2026-12-23)
Karar: 2026-12-13, "Dependabot uyarıları". Başlangıç: 64 açık uyarı (62'si `tools/arlocal`, 2'si kök kilit dosyası).
- **ArLocal'ın yeni sürümü yok** (1.1.66, 2024). Bağımlılıkları npm `overrides` ile yamalı sürümlere zorlandı. En az 7 günlük sürümler
  seçildi (Dependabot'taki bekleme kuralı):

| Paket | Önce | Sonra | Not |
|---|---|---|---|
| `tar` | 6.2.1 | 8.1.9 | tek kritik uyarı; yalnızca `sqlite3` kaynaktan derlenirse kullanılır |
| `axios` | 0.21.4 | 0.36.0 | `arbundles`'ın yükleme yolu; ArLocal kullanmaz |
| `knex` | 0.95.15 | 2.5.1 | veritabanı sorguları |
| `@koa/cors` | 3.4.3 | 5.0.0 | cevap artık isteğin kaynağını yinelemez, `*` der |
| `@graphql-tools/{mock,schema,utils}` | 8.7.20, 8.5.1, 8.9.0 ve 9.2.1 | 10.1.5, 11.0.10, 13.2.3 | üçü birlikte |
| `jayson` | 4.3.0 | 5.1.0 | `stream-json` ve `uuid` 8 ağaçtan çıktı (kökteki gibi) |
| `ws` 8 · `uuid` 9 · `node-gyp` | 8.18.0 · 9.0.1 · 8.4.1 | 8.23.2 · 11.1.1 · 13.2.0 | `node-gyp` ile `@tootallnate/once` çıktı |

- **Sonuç:** 62 uyarıdan 3'ü kalır, üçünün de ArLocal'ın kullandığı ana sürümde yaması yok: `apollo-server-core` (orta), `koa` ve `elliptic`
  (düşük). ArLocal dağıtılmaz ve yalnızca `127.0.0.1`'i dinler. Paket sayısı 555'ten 500'e indi.
- **Kurulum betikleri — bulgu (denendi):** kök `package.json`'da `allowScripts` yoktu. npm 12 kararsız betiği engeller, npm 11.19 (Node 24
  ile gelir; CI da onu kullanır) yalnızca uyarır ve çalıştırır. Bu yüzden `bigint-buffer`'ın açık içeren C kodu (GHSA-3gc7-fjrx-p6mg) CI'da
  ve npm 11 kullanan bilgisayarda derleniyordu. Beş paketin betiği artık adıyla kapalı; npm 11.19.1 ile denendi, derlenmiyor.
  `scripts/test/install-scripts.test.mjs` yeni bir kararsız betiği yakalar.
- **Turbo SDK zinciri:** `@ardrive/turbo-sdk` 2.2.0 en yeni sürüm. Yaması olmayan iki uyarı kalır. `bigint-buffer` yüklenir, ama açık
  derlenmeyen C kodundadır ve Solana token yoluna aittir. `elliptic` yüklenir, ama uyarı ECDSA imzasıyla ilgilidir; yazıcı yalnızca
  Ed25519 kullanır. `@dha-team/arbundles` 2.0.0 aynı bağımlılıkları taşıdığı için yükseltilmedi.

- **Birleştikten sonra (2026-12-23):** GitHub'daki açık uyarılar beklendiği gibi 64'ten 5'e indi.

### Arweave ana ağı koşusu — teknik (2026-12-23)
Karar: "Ana ağ denemesi — soru". Koşu kodu hazır; **koşunun kendisi henüz yapılmadı** (proje sahibi çalıştırır).
- **Komut:** `make e2e-arweave-mainnet` (`scripts/e2e --sepolia --arweave-mainnet --bench 64`). Sonuç Sepolia'ya, öğeler Arweave ana ağına
  yazılır. En çok 64 sahte seçmen, yalnızca BabyBear⁴, devtool seçeneği alınmaz: boyut denetimi başka bir seçim için geçerli olmazdı.
- **Boyut denetimi (yüklemeden önce, salt okunur):** tahmin 1.600.000 + N × 125.000 bayt; 64 oy için 9,60 MB. Ölçülen iki koşu 9.206.125 ve
  9.235.372 bayttı; tahmin bilerek onların üstünde. Cüzdanın kalan ücretsiz baytı Turbo'ya sorulur
  (`payment.ardrive.io/v1/account/free`); seçim sığmıyorsa hiçbir şey gönderilmez.
- **SDK'nın `getFreeStatus`'u kullanılmadı:** cevapsız kalan alanı `null` yapar, `null` ise "sınırsız" demektir. Yazıcı yalnızca açık bir
  sayıyı kabul eder.
- **Para harcanamaz:** Turbo kredisi olan cüzdan reddedilir; kredisiz cüzdanda ücretli yükleme HTTP 402 ile döner. Yazıcı her öğeden önce
  kalan sınıra bakar ve sığmayacaksa hiçbir parçasını göndermeden durur (çıkış kodu 5); 402'de de durur.
- **Onay:** `.env`'de `ARWEAVE_PROFILE=arweave-mainnet` ve `ARWEAVE_MAINNET_MAX_AR` > 0 (açma anahtarı, harcama sınırı değil), sonra terminalde
  "sepolia" ve "arweave-mainnet" sözcükleri. Yazıcı arka planda terminalsiz çalıştığı için betik ona sorunun cevaplandığını
  `--owner-confirmed` ile bildirir (birleştiricinin `--allow-sepolia`'sı gibi). devtool ayarı tek başına kabul etmez, `--arweave
  arweave-mainnet` ister. Komutlar `.claude/settings.json`'da yapay zekâ araçlarına yasaktır.
- **Kalıcı olarak yayımlanan:** yalnızca sahte seçimin kayıtları. Bildirgede oylamanın adı ("devtool sahte seçmen senaryosu"), "Aday 1", …
  ve iki cüzdanın (Solana, Sepolia) açık adresleri vardır.
- **Doğrulama:** servisler durunca `verifier-cli` `arweave.net`'ten okur, dakikada bir en çok 30 kez dener. Rapor klasörüne yönetimin açık
  anahtarı (`admin.pub`) konur: seçimi sonradan herkes doğrulayabilir.
- **Kalan riskler:** Turbo'nun IP aralığı başına da 10 MiB sınırı vardır ve sorgulanamaz; başkaları doldurduysa seçim yarıda kalır ve gönderilen
  kısım Arweave'de kalır. Cüzdan başına sınır ikinci bir denemeye yetmez.
- **Denenen:** sahte Turbo sunucusu ve ArLocal ile sınırlar, betiğin reddettiği durumlar; ana ağ uçlarına yalnızca okuma istekleri.

### API ve veritabanı belgeleri — teknik (2026-12-23)
- **Bulunan hata (düzeltildi):** panelin rapor sayfası eklendiği günden (2026-12-21) beri açılmıyordu. Sayfa ve `admin-api` `/report` yolunu tanıyordu, panelin
  yerel sunucusundaki sabit iletme listesi tanımıyordu (404). Eski testler sayfayı sahte bir sunucuyla, `admin-api`'yi panelsiz denediği için
  görmedi. Artık panel testi raporu gerçek `admin-api`'den okur; ayrıca sayfanın istediği her yol panelin listesiyle karşılaştırılır.
- **Belgeyi üretmek yerine denetlemek:** `docs/api.md` elle yazılır, test listeleri kodla karşılaştırır. OpenAPI üretimi yeni bir bağımlılık ve
  her işleyicide ek işaret isterdi. Test kaynak metni okur; tanımadığı bir yazım biçiminde atlamaz, kalır.
- **Testin sınırı:** uç nokta, hata kodu, port, ayarlanabilir sınır, tablo, sütun ve diyagramlar denetlenir. İstek ve cevap alanları ile
  açıklamalar denetlenmez; bu PR'da koddan okunarak yazıldı.
- **Denendi:** kod ya da belge 19 ayrı yerde bilerek bozuldu, test hepsinde kaldı (panelin hatası dahil).
- **Belgelenirken görülenler (değiştirilmedi):** `ADMIN_WEB_PORT` ayarını ve `results.aggregate_proof` sütununu hiçbir program kullanmıyor;
  e-Devlet'in `counts` ucunu yalnızca testler çağırıyor.

### Bulgu 8 (doğrulayıcı ve e-Devlet anahtarı) — karar (2026-12-23)
- **Karar (proje sahibi):** şimdi düzeltilmez, çünkü bu deneysel koddur; bilinen sınır (L14) olarak kalır.
- **Geliştirilirse:** doğrulayıcı e-Devlet anahtarının parmak izini raporda gösterir; isteğe bağlı `--edevlet-key` ile sabitlenebilir.
- Bulgu 7 ve 9: aşağıda, "Bulgu 7 ve 9".

### Arayüzün görünümü — karar (2026-12-23)
Eski ekranlar (geniş ve dar) proje sahibine tek tek gösterildi; öneriler ve yeni ekranlar ayrı ayrı onaylandı.

| Soru | Karar |
|---|---|
| Ana renkler | mor ve siyaha yakın tonlar: `#3d2c6b`, `#5e5190`, `#1e1a2b`, açık zemin `#f6f5fa`; zeytin ve kahverengi yok |
| Başarı ve hata | yeşil `#2e6b47`, kırmızı `#a8261e` (koyu temada açık karşılıkları) |
| Uyarı | sarı `#ffd21f`, koyu yazıyla; mor bir sayfada mor uyarı göze çarpmaz (dört seçenek çizilip gösterildi) |
| Koyu tema | kalır, mor tonlarda; kurulum sayfasına da eklendi |
| Panelin geniş tabloları | kendi kutusunda yana kayar |
| Panelin menüsü | üstte sekmeler; anahtarın durumu ve çıkış ayrı, sağda |
| Anket cevapları | iki düğme aynı görünür: sayfa bir cevabı öne çıkarmaz |
| Doğrulayıcının İngilizce ayrıntıları | bu PR'da değil, açık iş |

### Arayüzün görünümü — teknik (2026-12-23)
- **Yalnızca görünüm:** adımlar, metinler, istekler ve güvenlik davranışı aynı. Yeni bağımlılık, yazı tipi ya da dış kaynak yok.
- **Renk tek başına anlam taşımaz:** kutuların ve durumların işareti (i, !, ✕, ✓) var. İşaretler karakterdir, resim değil: sayfaların
  Content-Security-Policy'si stil dosyasından resim yüklenmesine izin vermez ve gevşetilmedi.
- **Ortak renk bloğu:** panel ve doğrulayıcı, seçmen uygulamasının `globals.css` dosyasını içe aktarır. Demo ve kurulum sayfası derlenmeden
  sunulduğu için bloğu kopya olarak taşır; `scripts/test/ui-colors.test.mjs` üçünü eşit tutar.
- **Karşıtlık:** yazı taşıyan çiftler en az 4,5 : 1, alan kenarları en az 3 : 1 (WCAG 2.2), iki temada; aynı test hesaplar.
- **Denendi:** tarayıcı testleri iki genişlikte ve iki temada görüntü alınarak çalıştırıldı. Önce panelin 11 telefon görüntüsü taşıyordu
  (en çok 78 piksel), şimdi hiçbiri taşmıyor.

### Bulgu 7 ve 9 — karar (kullanıcı, 2026-12-23)
- **Bulgu 9 (L5; oylama ağacı oydan hemen önce doğrudan indiriliyor).** Seçenekler: belgelerden önce ayrı bir PR'da düzeltmek
  (ağaç liste açılınca indirilip saklanır; bağ zayıflar, kapanmaz; önerilen) · bilinen sınır kalsın. **Karar: bilinen sınır kalır.** Mimari belgesi bağı açıkça yazar.
- Bağ yalnızca ağaçta değildir: oylama listesi (uygulama açılınca) ve aday resimleri (oylama açılınca) da oylama sunucusundan doğrudan
  indirilir. Ağaç isteği, aynı N_e'yi taşıyan iki aktarıcı isteğinin arasındadır.
- **Bulgu 7 (L20; beş servis tek veritabanı rolü).** Seçenekler: bilinen sınır kalsın (önerilen) · yalnızca
  `arweave-writer` ayrılsın · beş servis de ayrılsın. **Karar: bilinen sınır kalır.**

### Mimari, kılavuz, ekranlar, README — karar (kullanıcı, 2026-12-23)
- **Kılavuzun okuru:** dördü de (seçmen, yönetici, doğrulayan, kuran kişi). İki belgenin içindekiler listesi yazılmadan önce onaylandı.
- **Ekranlar:** 16 seçmen ekranı aynı adlarla yenilendi, 10 ekran eklendi. Panelin üç görüntüsü, testin zararlı metin denemeleri yerine sade
  uydurma verilerle çekildi. 256 renge indirilen 26 dosya, eski 16'sından küçüktür.
- **Mermaid denetimi:** seçenekler: npm'den sabit sürümü geçici klasöre kurup yerel tarayıcıda çizmek (önerilen) · projeye geliştirme
  bağımlılığı · yalnızca GitHub'da bakmak. **Karar: geçici klasör** (Mermaid 13.0.0, MIT). Projeye bağımlılık eklenmedi, diyagramlar dışarı gönderilmedi. GitHub'ın kullandığı sürüm farklı
  olabilir; bu yüzden yalnızca temel söz dizimi kullanıldı.
- **README:** seçenekler: tabloları taşımak (önerilen) · tablolar kalsın. **Karar: README baştan yazılsın**, çünkü proje çok gelişti. Güvenlik
  düzeyi ve standart tabloları değiştirilmeden `docs/security-levels.md`'ye taşındı,
  `SECURITY.md`, `proof-profiles.md` ve `TESTS.md`'deki bağlantılar düzeltildi. Eski kararlardaki "README" sözleri bu tabloları anlatır.
- **Belgelerin koddan sapmasını yakalayan ek test:** önerildi, **eklenmedi**.

### Sürüm — karar (kullanıcı, 2026-12-23)
| Soru | Seçenekler | Karar |
|---|---|---|
| Sürüm numarası | 0.1.0 ön sürüm (önerilen) · 0.1.0 normal · 1.0.0 | **0.1.0**, GitHub'da ön sürüm (pre-release): denetlenmemiş araştırma kodudur |
| Arweave ana ağı koşusu | sonraya (önerilen) · sürümden önce · yapıldı | **Sonraya kalır**, sürüm onu beklemez |
| Yaması olmayan beş Dependabot uyarısı | açık kalsın (önerilen) · gerekçesiyle kapatılsın | **Açık kalır:** yama çıkınca Dependabot haber verir; kapatılan uyarı kendiliğinden geri açılmaz |
| Doğrulayıcının İngilizce ayrıntıları | sonraya (önerilen) · bu sürümde | **Sonraya kalır** |

- Etiket (`v0.1.0`) ve GitHub sürümü, PR birleştikten ve `main`'in `ci`, `guard`, `e2e` koşuları geçtikten sonra proje sahibinin onayıyla oluşturulur.

### Sürüm — teknik (2026-12-23)
- **Numara:** 22 Rust paketi (çalışma alanının ortak sürümü), 7 `package.json` ve iki npm kilit dosyası zaten 0.1.0'dı; yalnızca `CITATION.cff`'ye
  sürüm ve tarih eklendi. Yazar listesi değişmedi.
- **Düzeltilen ifadeler:** `CITATION.cff`'nin özeti "eliptik eğri yok" diyordu, oysa hibrit anahtar değişiminde ve dış hesaplarda vardır; artık "eliptik
  eğriye güvenmeden". `SECURITY.md` L30 1.024'ü sistemin üst sınırı gibi yazıyordu; bu, denenen en büyük sayıdır.
- **Bulunan boşluk:** düşük güçlü cihazda ispat süresi Faz 9'da Faz 12'ye bırakılmış, ama ölçülmemişti. `METRICS.md` artık bunu söylüyor.
- **Açık işler** artık yalnızca `PROGRESS.md`'nin başındaki listededir.

### Sahte oylama sayfasında deneme ağları — karar (kullanıcı, 2026-12-23)
- **İstek:** `make demo`'da, ispat profilini seçerek, Arweave'e ve Ethereum'a gerçekten yazabilmek; yalnızca deneme ağlarında (turbo-dev, Sepolia).
  Sayfa cüzdanların bakiyesini de göstersin.

| Soru | Seçenekler | Karar |
|---|---|---|
| `.env` ve cüzdanlar ne zaman açılsın | deneme ağı seçilince (önerilen) · sayfa açılınca | **Seçilince.** Yerel oylama eskisi gibi hiçbirini açmaz |
| Göndermeden önceki onay nerede | demo sayfasında (önerilen) · terminalde | **Sayfada:** maliyet, adres ve bakiye görünür, ağın adı yazılır |
| turbo-dev'in ücretsiz sınırı dolunca | dursun ve söylesin (önerilen) · ücretli yüklemeye baştan izin | **Dursun, ama ücretli yükleme için sorsun; 10 dakika cevap gelmezse oylama kendiliğinden dursun** |

### Sahte oylama sayfasında deneme ağları — teknik (2026-12-23)
- **Değişen kural:** "Sahte oylama sayfası — teknik (2026-12-17)" yalnızca `.env.e2e`, Anvil ve ArLocal diyordu. Bu artık varsayılandır; kişi sayfada
  deneme ağı seçerse geçerli değildir.
- **Ağ seçimi:** iki ayar yükleyicisine de üç katman eklendi (`ZKV_CONFIG=demo-sepolia`, `demo-turbo-dev`, `demo-sepolia-turbo-dev`). `.env` okunur, ama
  ağ satırlarının yerine katmanınki geçer: `.env`'de ana ağ yazsa bile koşu ana ağa çıkamaz (Arweave için değişti: "Arweave ana ağı `make demo`'da"). Liste kapalıdır, CI'da reddedilir, bu
  katmandayken `.env` yazılmaz. Veritabanı şeması `demo`'dur; `make e2e-sepolia`'nın verisi silinmez.
- **Onay:** soruyu yine `scripts/e2e` sorar, sayfa terminalin yerini tutar (`confirm_page`). Soru numaralıdır; sunucu yalnızca açık sorunun
  kelimesini ya da "hayır"ı iletir. Bakiye ve cevap istekleri, başlatma gibi, yalnızca sayfanın kendisinden kabul edilir (`Host`, `Origin`).
- **Ücretsiz sınır:** yazıcının yeni `--free-only` seçeneği cüzdanın kalan ücretsiz hakkını Turbo'ya sorar ve aşacak öğeyi **göndermeden** durur (çıkış
  kodu 5); önceki davranış ilk ücretli yüklemeden sonra durmaktı. İzin verilirse yeni yazıcı tahminin 1,5 katına kadar harcar.
  Ağın (IP aralığının) ücretsiz hakkı sorulamaz: o önce biterse tek bir öğenin ücreti sorudan önce kesilebilir.
- **Sepolia sınırı:** ilk adım sayfadaki onayla verilir. Sınırda birleştirici onay bayrağı olmadan yeniden başlar ve bekler; devamına paneldeki var
  olan "Sepolia harcaması" bölümünden izin verilir. Bu bekleyişte süre sınırı yoktur, çünkü beklerken para harcanmaz.
- **Doğrulayıcı sayfası** herkese açık ağ geçidini (`ar-io.dev`) ve Sepolia düğümünü (publicnode) okur. Proje sahibinin sağlayıcı URL'si anahtar
  içerebileceği için bu dosyaya hiç yazılmaz.
- **Bekleme göstergesi (kullanıcı isteği, 2026-12-24):** başlangıçta sayfa adımları (derleme, maliyet, servisler), geçen süreyi ve programların son
  satırını gösterir. Bir milyonda birden küçük tutar 0 değil `<0,000001` yazılır.
- **Değişen karar (kullanıcı, 2026-12-24):** onay için ağın adı yazılmaz; sayfa "Kabul ediyor musunuz?" diye sorar, **Evet, kabul ediyorum** ya da
  **Hayır, durdur** düğmesine basılır. Her soru ayrıca onaylanır, süre yine 10 dakikadır. Terminaldeki komutlarda kelime yazmak sürer.
- **İlk canlı denemede bulunan hata (2026-12-24):** devtool misafirli koşuyu yalnızca ArLocal ile kabul ediyordu; demo her koşuda misafir açtığı için
  turbo-dev seçilince oylama kurulmadan duruyordu (hiçbir şey gönderilmedi). Sahte devtool kullanan test bunu göremedi. Artık misafirin oyu, yazıcının
  yüklediği kaydın veritabanındaki kopyasından bulunur; ağ geçidi yeni öğeleri geç gösterdiği için oradan beklenmez. ArLocal'da bütün öğeler yine
  geri okunup karşılaştırılır. Arweave ana ağında misafir reddedilir (aynı gün değişti: "Arweave ana ağı `make demo`'da").
- **Hata nedeni sayfada:** servis günlükleri basılmadan önceki son satırlar da gösterilir; önce günlükler asıl hatayı listeden itiyordu.
- **Sınama:** betiğin bütün akışı sahte programlarla sınandı (`scripts/test/e2e-demo.test.mjs`); canlı koşuları proje sahibi yapar.

### İlk canlı koşulardan sonra — karar ve teknik (kullanıcı, 2026-12-24)
- **Koşular:** BabyBear⁸, Sepolia ve ArLocal ile bir oylama tamamlandı (`a3928317…`, 44 oy); `verifier-cli --recount` sonucu `VALID` verdi. **turbo-dev'de
  tamamlanmış bir koşu henüz yok:** servis bazı yüklemelerin bütün baytlarını alıp cevap vermedi. Her biri kuyruğu yaklaşık 300 s bekletti (Node'un kendi
  sınırı olduğu sanılıyor); 37/44'te vazgeçildi, kredi harcanmadı.
- **Karar:** proje sahibi bulunan altı sorunun hepsinin düzeltilmesini seçti; doğrulayıcı sayfasındaki fiş sorunu sonradan eklendi.
- **Cevapsız istek (aynı gün değişti, bkz. "turbo-dev'in cevapsız yüklemeleri"):** turbo-dev'de 30 s sonra kesilir, yeni bağlantıyla yeniden denenir;
  göndermeden önce Turbo'ya öğeyi alıp almadığı sorulur. Olağan yükleme 1 s'den kısadır. **Ana ağda sınır yoktur:** yeniden gönderilen öğe gerçek para
  harcayabilir. Bilinen sınır: ücretli bir turbo-dev yüklemesi ulaşıp cevabı
  gelmezse ücreti harcama sınırına yazılmaz (test kredisi).
- **Deneme anahtarı düşürülmez:** 15 dakika kuralı parolayla açılan anahtar içindir. `keys-dev` anahtarı diskte şifresiz durur ve yalnızca `APP_ENV=dev` ile
  kullanılır; bellekten silmek bir şey korumuyor, olmayan bir parola istiyordu. Gerçek anahtar dosyasında kural aynıdır.
- **İmza uyarısı ve sayaç:** uyarı herkese açık uçlardan (imzasız taslak var, imzalısı yok), sayaç servislerin günlük satırlarından gelir; yeni uç ya da
  metrik eklenmedi. Yüklemeleri aynı anda göndermek ücretsiz ve ücretli sınırları karmaşıklaştıracağı için eklenmedi.
- **Doğrulayıcı sayfası:** fişin cevabı sayfanın başında, görünmeyen yerdeydi; artık dosya alanının altındadır. Dosya adı (`receipt.json`) hangi oylamanın
  olduğunu bilerek söylemez.
- **Sonraki PR (kullanıcı, 2026-12-24):** panele canlı bir bölüm (yükleme, birleştirme, Ethereum yazımı ve imzalar için ilerleme, altında saatli olaylar;
  servislerin ham günlükleri değil) ve seçmen sayfasına daha çok ilerleme göstergesi. Bu düzeltmelerin PR'ına (#66) girmez.

### turbo-dev'in cevapsız yüklemeleri — bulgu ve karar (kullanıcı, 2026-12-24)
- **Olay:** BabyBear⁴, Sepolia ve turbo-dev ile bir oylama (`e8ef7906…`, 40 oy) iptal edildi. Yüklemeler dört kez 5–8 dakika durdu, **makbuzu gelen iki
  parça da Turbo'da yoktu** (durum sorusu 404, ağ geçidi bulamıyor); oylama `VALID` sonucuna ulaşamazdı. Kredi harcanmadı.
- **Ölçüm** (atılabilir anahtarlarla, 100 kB'lık yeni parçalar, 6 s bekleme): Turbo bazı yüklemelerin bütün baytlarını alıp hiç cevap vermiyor. Bunlar çoğunlukla
  sessiz bir aradan sonraki ilk bir iki yükleme; ardından gelen geçiyor:

| Önceki sessizlik | 1 s | 5 s | 10 s | 30 s | 60 s |
|---|---|---|---|---|---|
| Takılan / denenen | 1 / 8 | 1 / 6 | 3 / 6 | 5 / 6 | 4 / 4 |

- **Bizden değil:** aynı şey `curl` ile de oldu, yani SDK, Node ya da paketlerimiz değil. `bs58` ve `arweave` güncellemesi (2026-12-22, 04:35) turbo-dev'de
  tamamlanan iki koşudan (2026-12-23, 00:08 ve 01:01) öncedir. Cüzdan ve istek sınırı da değil: yeni anahtarda da oluyor, sık gönderince azalıyor. Turbo'nun içindeki
  neden bilinmiyor.
- **Bizim payımız:** yazıcı 30 s bekleyip **aynı kimliği** yeniden gönderiyordu. (1) Her deneme yine sessiz bir aradan sonra geliyor, yine takılıyordu. (2) Turbo cevapsız
  kopyayı elinde tutarken aynı kimlikli ikinci kopyaya imzalı makbuz verip **ikisini de saklamıyor** (birkaç kez yinelendi; işaret kesildikten 46 ile 67 s arasında
  kalktı). Kayıplar buradan.
- **Karar:** turbo-dev'de cevap en çok 8 s beklenir (sonraki denemeler 8, 16, 30, 30, 30 s; yavaş hatlar için), aynı içerik **hemen ve yeni bir kimlikle** gönderilir
  (ANS-104 `anchor` alanı). Bir parça ancak Turbo'nun durum cevabı onu gösterince yüklenmiş sayılır. Index en son gider ve gerçekten saklanan kimlikleri yazar.
  Veri biçimi ve doğrulayıcılar değişmedi: kimlikler zaten index'ten okunur, aynı baytların ikinci kopyası tek kayıt sayılır.
- **Seçilmeyenler:** işaret kalkana dek (90 s) bekleyip aynı kimliği göndermek (yine sessiz aradan sonra gelir, yine takılır) · 100 kB'lık parçalar yerine öğeyi bütün
  göndermek (kullanıcının sorusu: yükleme sayısı azalır ama ilk yükleme yine takılabilir; ana ağın ücretsiz sınırı öğe başına 107.520 B'tır ve veri biçimi değişirdi).
- **Ana ağda davranış değişmedi:** istek kesilmez, ikinci kimlik kullanılmaz, imzalı makbuz yeterlidir. Oradaki durum cevabının yeni öğeleri ne zaman gösterdiği
  bilinmiyor; koşunun sonundaki denetim her şeyi geri okur.
- **Bilinen sınırlar:** cevapsız bir kopya sonradan saklanırsa turbo-dev'de aynı içerik iki kez durur (yaklaşık üç gün) ve yüklenen baytlara ikisi de yazılır. Ücretli
  yüklemenin cevabı gelmezse ücreti harcama sınırına yazılmaz (test kredisi).

### turbo-dev'in kesintisi ve önceden yoklama — bulgu ve karar (kullanıcı, 2026-12-24)
- **Olay:** `make demo` (Sepolia ve turbo-dev), derleme ve Sepolia sorusundan sonra yükleme fiyatında durdu: "Turbo byte price: HTTP 504". Bir şey gönderilmedi.
- **Ölçüm (18.53–19.07, salt okunur):** bayt fiyatı isteyen altı sorunun hiçbiri 11 s içinde cevap almadı; aynı anda, aynı sunucuya dolar ve SOL fiyatı
  0,3 s'de cevaplandı. `ar-io.dev` geçidi HTTP 503 verdi. Turbo'nun ana ağdaki servisi ve `arweave.net` çalışıyordu. 19.16'da üçü de geri gelmişti.
- **Nedeni bizde değil:** IP sınırı da değil (aynı adresin öteki soruları cevap aldı), paketlerimiz de (varsayılan bağımlılıklarla ayrı kurulan SDK 2.2.0 ve
  `curl` da cevapsız kaldı). Aynı günkü cevapsız yüklemelerin nedeni de bu olabilir; kanıtlanmadı.
- **Karar:** (1) turbo-dev'e sorulan her küçük soru (fiyat, bakiye, durum) 8 s'de kesilip yeniden sorulur; fiyat ve bakiye önceden bir kez soruluyordu.
  (2) turbo-dev'li koşu derlemeden ve ilk sorudan **önce** üç parçayı yoklar: yükleme servisi, bayt fiyatı, geçit. Biri cevap vermiyorsa koşu başlamaz ve sayfa
  nedenini tek cümleyle yazar. Geçit de sayılır, çünkü doğrulayıcı kayıtları oradan okur.
- **Çıkış kodu 6** (yazıcı): turbo-dev şu an çalışmıyor. `scripts/e2e` yalnızca bunu görünce böyle der; başka bir hata eskisi gibi satırlarıyla gösterilir.
- **Sınır:** yoklama o anı gösterir; koşu sürerken başlayan bir kesintide yazıcı eskisi gibi yeniden dener. Ana ağın davranışı değişmedi: istekleri kesilmez.

### Arweave ana ağı `make demo`'da — karar ve teknik (kullanıcı, 2026-12-24)
- **İstek:** Arweave ana ağında koşu yapmak arayüze eklensin. **Değişen karar:** "Sahte oylama sayfasında deneme ağları" (2026-12-23) sayfadan hiçbir ana ağın
  kullanılamayacağını söylüyordu. Bu artık yalnızca Ethereum ana ağı için geçerlidir.

| Soru | Seçenekler | Karar |
|---|---|---|
| Oylamayı kim kursun | kendiliğinden (önerilen) · panelde kişi de kurabilsin | **Kendiliğinden:** adlar hazırdır; yanlışlıkla kalıcı bir ad ya da resim yazılamaz. Kişi seçmen olarak oy verebilir |
| Sonuç nereye | hep Sepolia'ya (önerilen) · bu bilgisayarda da olabilsin | **Hep Sepolia'ya:** yerel zincir silinince kalıcı kayıtları kimse doğrulayamazdı |
| `.env`'deki `ARWEAVE_MAINNET_MAX_AR` da gereksin mi | sayfadaki onay yetsin (önerilen) · ayar da gereksin | **Sayfadaki onay yeter.** Terminaldeki `make e2e-arweave-mainnet` için ayar gerekmeyi sürdürür |
| Anket oylamanın sayfasında da olsun mu | olsun (önerilen) · yalnızca düğme · olduğu gibi | **Olsun:** kişi "Sonucu gör" ekranındaki anketi bulamamıştı; oradaki yeri de kalır |

- **Katman:** iki ayar yükleyicisine `demo-sepolia-arweave-mainnet` eklendi. Ana ağın anahtarını yalnızca bu katman açar; öteki katmanlar `.env`'de açık olsa
  bile kapatır. Liste kapalıdır, CI'da reddedilir.
- **Kurallar aynı kaldı** ("Arweave ana ağı koşusu — teknik"): Sepolia, BabyBear⁴, en çok 64 seçmen (kişi de sayılır, yani en çok 63 sahte seçmen), yalnızca ücretsiz
  sınır, kredili cüzdan reddi, yazıcıda bayt sınırı. Sınır dolunca ücretli yükleme sorulmaz, koşu biter. devtool artık misafiri kabul eder, paneli reddeder.
- **Boyut denetimi grup boyuna bağlıdır (bulgu):** demo 8'lik gruplar kullanır. 2026-12-24 koşusu 40 oyla 8.522.807 bayt yükledi; denetim bu koşuya 7,35 MB
  derdi, çünkü ölçülen koşular 32'lik gruplarlaydı. Fark ara ispatlardadır (8 öğe, 3,1 MB; 32'lik grupla 2 öğe, 0,9 MB). Ana ağda sayfa grup boyu vermez,
  devtool'un varsayılanı (32) kullanılır; devtool başkasını zaten reddeder.
- **Sıra:** ücretsiz hak ve boyut (derlemeden önce) → derleme → Sepolia tahmini ve sorusu → boyut denetimi yeniden → ana ağ sorusu ("Evet, kalıcı olarak yaz")
  → servisler. İki evetten önce hiçbir şey gönderilmez; 10 dakika cevapsızlık hayırdır.
- **Sayfa:** kalan ücretsiz hakkı ve ona sığan seçmen sayısını gösterir; yer yoksa ya da cüzdanda kredi varsa başlatmaz. Oylama sürerken "Durdur" bir kez daha
  sorar: yüklenen kısım kalır, kullanılan hak geri gelmez.
- **Rapor:** oylama bitince `reports/<gün>-arweave-mainnet-<numaranın ilk 8 karakteri>/` klasörüne yazılır; yanında doğrulamak için gereken açık anahtar (`admin.pub`) durur.
- **Doğrulayıcı sayfası** `arweave.net`'ten okur. Sunucunun tarayıcılara izin verdiği (CORS) ve öğeyi kendi alt alan adına yönlendirdiği salt okunur isteklerle görüldü.
- **Denenmeyen:** ana ağda hiçbir koşu yapılmadı. Akış sahte programlarla, sayfa uydurma cüzdanlarla sınandı. İlk koşuyu proje sahibi başlatır; yapay zekâ araçları
  bu seçeneği başlatmaz (`CLAUDE.md`, bölüm 2).
- **Kalan riskler:** IP aralığının ücretsiz sınırı sorulamaz. Sepolia'daki harcama sınırına gelinirse yazım panelde izin bekler; izin verilmezse Arweave'deki
  kayıtlar sonuçsuz kalır. Cüzdanın bakiyesi ilk sorudan önce tahminle karşılaştırılır; yetmezse koşu bir şey göndermeden biter.

### Panelde canlı izleme — karar ve teknik (kullanıcı, 2026-12-24)
- **Soru:** oylama kapandıktan sonra (yükleme, birleştirme, Ethereum yazımı) panel dakikalarca hiçbir şey göstermiyordu. Seçenekler: adımlar ve olay
  akışı · servislerin ham günlükleri · yalnızca ilerleme çubukları. **Karar:** adımlar ve olay akışı.
- **Oylamanın sayfasında iki bölüm:** kayıttan ilana kadar bütün adımlar (durumu, "n / toplam" çubuğu, geçen süre, varsa kalan süre tahmini) ve altında
  saatli olaylar (servislerin notları ile denetim kaydı birlikte). Kapanıştan ilana kadar 2 saniyede bir yenilenir, öteki zamanlarda 5 saniyede bir.
- **Durum notlardan gelmez:** bir adımın bitip bitmediği oylamanın kendi kaydından ve başarısız işler listesinden okunur; notlar yalnızca süren adımın nerede
  olduğunu ekler. Yazılamayan bir not kaybolur, ne işi durdurur ne yanlış durum gösterir.
- **Notlar yeni bir tabloda** (`progress`, göç 0011): sabit sözcükler ve toplamlar. Birleştirici ve yazıcı işin açık veritabanı işleminden değil, ayrı bir
  bağlantıdan yazar; yoksa not ancak iş bitince görünürdü. Hiçbir servis bu tabloyu okuyup karar vermez.
- **Gizlilik:** yönetim tabloları dışında zaman tutan ilk tablodur. İçinde seçmenin yaptığı hiçbir şey yoktur: notlar bütün oylamanın işidir, oy ispatları
  kapanıştan sonra ve N_e sırasıyla yüklenir ve yalnızca "n / toplam" yazılır. Yükleme zamanları Arweave'de zaten açıktır.
- **Kalan süre** o ana kadar biten parçaların ortalamasından bulunur. İlk parça bitmeden, sıradaki parça ortalamayı aşınca ve bir deneme yarıda kalınca gösterilmez.
- **Seçilmeyenler:** ham günlükler (içlerinde ne olacağı sınırlanamaz) · sürekli açık bağlantı (SSE, WebSocket; panelin yerel sunucusuna yeni bir yol gerekir,
  2 saniyelik soru yetiyor) · Prometheus metrikleri (oylamayı ayırmaz, geçmişi yalnızca Prometheus açıksa vardır).
- **Sınırlar:** 2026-12-24'ten önceki oylamaların notu yoktur, adımları yine doğru görünür. Notlar silinmez; panel son 200'ünü gösterir.
- **Sonraki PR:** seçmen sayfasına da adımlar ve sayım sırasında ilerleme (kullanıcının isteği, 2026-12-24).
- **Düzeltme (PR #69): imza penceresi düğmeden ayrıldı.** Pencere, onu açan düğmenin parçasıydı. İmza ulaşınca yenilenen sayfada düğmeye gerek
  kalmıyor, pencere de onunla birlikte, "İmzalandı" yazısı okunmadan kapanıyordu. Kusur eskiydi; 2 saniyelik yenileme onu sıklaştırdı ve #68
  birleşince `main`'in tarayıcı testi düştü. Pencere artık ekrana bağlıdır ve kişi kapatana kadar durur.

### Seçmen sayfasında adımlar ve kendini yenileme — karar ve teknik (kullanıcı, 2026-12-24)
- **İstek:** seçmen sayfasında da daha çok ilerleme göstergesi. Sayfa sayım boyunca yalnızca "oylar sayılıyor" diyordu ve ancak **Yenile**'ye basınca
  değişiyordu.
- **Oylamanın sayfasında beş adım** (takvim listesinin yerine): kayıt, hazırlık, oy verme, sayım, sonuç; saatleri ve bu cihazın her birinde ne yaptığıyla.
  Süren işlem bölümlerini ve her bölümün kaç saniye sürdüğünü gösterir. Sayımda oylamanın ne kadar önce kapandığı, yüklenen oy ispatları
  ("n / toplam") ve sıradaki iş görünür. Oylama saatinde açılmazsa bunu da yazar.
- **Sunucuya yeni uç eklenmedi:** sayılar zaten açık olan `GET …/publication` cevabından gelir. Panelin gördüğü "kaç oy grubu ispatlandı" bilgisi
  herkese açık değildir, seçmene gösterilmez.
- **Yeni davranış: sayfa sunucuya kendiliğinden soruyor.** Sayım sürerken, bir de takvimin bir saati geçip sunucu yeni aşamaya geçene kadar; 10–15 saniyede
  bir. Cevap gelmezse aralık her seferinde iki katına çıkar (en çok 160 s).
- **Gizlilik kuralı:** açık verileri sunan sunucu kimin, ne zaman sorduğunu görür (L5). Bu yüzden ne zaman sorulacağını yalnızca herkesin bildiği şey
  belirler: aşama ve takvim. Cihazın yaptığı hiçbir şey bunu değiştirmez. İlk taslak cihaz bir şey gönderirken susuyordu; vazgeçildi, çünkü tam o
  andaki suskunluk gönderme anını gösterirdi. Bir oylama sürerken o oylama için hiçbir şey sorulmaz.
- **Kilit aynı:** sayfanın kendi soruları cihazı açık tutmaz; 10 dakika dokunulmayan cihaz yine kilitlenir.
- **Seçilmeyenler:** sonucun imzalanıp imzalanmadığını sormak (imza gelene kadar her soru reddedilen bir istektir) · herkese açık bir ilerleme ucu
  (yeni API; istenirse ayrı karar) · sürekli açık bağlantı (SSE, WebSocket).

### Üst çubukta tema ve dil — karar ve teknik (kullanıcı, 2026-12-25)
- **İstek:** açık ve koyu tema için üstte bir düğme; dil seçimi de alttan üste taşınsın.
- **Beş sayfada da:** seçmen uygulaması, panel ve doğrulayıcı aynı üst çubuğu kullanır (`apps/voter-web/src/ui/top.jsx`): ortada uyarı, sağda dil ve
  tema. Demo sayfasının çubuğu aynı düzendedir. Kurulum sayfasında dil zaten üstteydi, yanına tema geldi. Altta yalnızca projenin adı kaldı.
- **Seçim yapılmadıkça sayfa cihazın temasına uyar**, cihaz akşam temasını değiştirirse sayfa da değişir. Düğme bunu geçersiz kılar. Yeniden cihazın
  temasına dönülünce seçim silinir; üçüncü bir "otomatik" seçeneği bu yüzden yok.
- **Tarayıcıda saklanan:** `localStorage`'da `theme` (`light` ya da `dark`), yalnızca seçim cihazdan farklıysa. Dil ile birlikte şifresiz duran tek ekran
  verisidir; oylama ya da seçmen hakkında bir şey söylemez, hiçbir isteğe girmez. Her sayfanın adresi ayrı olduğundan seçim sayfadan sayfaya geçmez.
- **İlk çizimden önce:** seçimi `<head>`'deki kısa bir betik uygular, yoksa sayfa önce öteki temada görünürdü. Content-Security-Policy gevşetilmedi:
  betiğe öteki satır içi betikler gibi SHA-256 özetiyle izin verilir; derlemesiz iki sayfada ise kendi dosyasıdır (`theme.js`, iki kopya, testle eşit).
- **Renkler aynı:** yeni renk yok; `light-dark()` renkleri seçilen `color-scheme`'e göre gelir. Yeni bağımlılık yok.
