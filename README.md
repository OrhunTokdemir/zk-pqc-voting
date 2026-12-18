# zk-pqc-voting

**Blok Zincir Tabanlı Kuantum Sonrası Sıfır Bilgi İspatlı Elektronik Oylama Sistemi**

> ⚠️ **Denetlenmemiş araştırma kodudur. Gerçek bir seçimde kullanılmamalıdır.**
> Araştırma ve bitirme projesi kapsamında geliştirilen bir kavram kanıtıdır (proof of concept).

Bu proje, eliptik eğri ve SNARK kaplaması kullanmadan, yalnızca hash fonksiyonları, zk-STARK ispatları
(Plonky3) ve NIST standardı ML-DSA (FIPS 204) imzaları üzerine kurulu, seçmen anonimliğini koruyan ve uçtan
uca doğrulanabilen blokzincir destekli bir elektronik oylama sistemidir.

## Nasıl çalışır (özet)

1. **Kayıt:** Seçmenin cihazı bir sır üretir; e-Devlet benzeri kayıt servisine (bu projede bir mock) yalnızca
   bu sırdan türetilen kayıt anahtarı gider.
2. **Uygunluk:** Kayıt servisi uygun seçmenlerin yapraklarından bir Merkle ağacı kurar ve kökü imzalar. Cihaz,
   kimliğini açmadan "bu ağaçtayım" ispatını (1. ispat) üretir ve oylama taahhüdü için imza alır.
3. **Oy:** Hazırlık sonunda taahhütlerden oylama ağacı kurulur. Cihaz "taahhüdüm bu ağaçta, iptal değerim
   doğru, oyum geçerli" ispatını (2. ispat) tarayıcıda, WebAssembly ile üretir.
4. **Sayım:** Oylar iptal değerine göre sıralanır, gruplar hâlinde özyinelemeli olarak birleştirilir; tek bir
   birleşik ispat sayımı ve çift oy olmadığını kanıtlar. İspat Ethereum'a (SSTORE2) ve Arweave'e yazılır.
5. **Doğrulama:** Herkes, sistemin hiçbir servisine bağlanmadan, yalnızca Ethereum ve Arweave'deki açık
   veriyle sonucu ve kendi oyunun sayıldığını doğrulayabilir.

Kriptografi: Poseidon2 (BabyBear), Plonky3 STARK (hiding FRI, sıfır bilgi), ML-DSA-65, ML-KEM, Argon2id,
AES-256-GCM. Eliptik eğri yalnızca sistem dışından gelen yerlerde (TLS, Ethereum ve Solana hesapları) bulunur
ve bunlara güvenilmez.

## Güvenlik düzeyleri

Hedef: her bileşen en az 128 bit klasik güvenlik (NIST kategori 1'e denk hedef). İspatlarda kuantum sütunu sağlamlık
bitlerinin yarısıdır: kuantum rastgele kâhin modelinde (QROM) Fiat–Shamir ile derlenen STARK'lar için kanıtlanmış en kötü durum
(Chiesa–Manohar–Spooner, 2019); Grover iyi paralelleşmediği için pratikte karamsardır. Ayrıntı ve kaynaklar:
[`docs/decisions.md`](docs/decisions.md) (Faz 1, Faz 11b).

| Bileşen | Klasik | Kuantum | Not |
|---|---|---|---|
| Poseidon2 özeti (8 BabyBear elemanı), ön görüntü | ~247 | ~124 | |
| Poseidon2 özeti, çakışma | ~123,6 | ~123,6 | Doğum günü sınırı, NIST görüşü (256 bit hash çakışması = kat. 2); BHT ~82 yalnızca kuramsal alt sınır |
| oylama_id (7 rastgele eleman) | ~216 | — | Gizli değil; tekrar olasılığı ihmal edilebilir |
| Seçmen sırrı s (32 bayt) | 256 | 128 | Alan elemanlarına RFC 9380 hash_to_field ile |
| ML-DSA-65 | kat. 3 | kat. 3 | FIPS 204 |
| AES-256-GCM | 256 | 128 | kat. 5 |
| SHA-256 / SHA3-256 | 128 çakışma, 256 ön görüntü | 128 | kat. 2 |
| Oturum belirteci (256 bit) | 256 | 128 | |
| Argon2id | parolaya bağlı | parolaya bağlı | OWASP alt sınırı m=19 MiB, t=2, p=1 |
| Oy ve izin ispatı (STARK) | **101,5 tahmini** | 50,7 (yarılanmış) | **Bilinen sınır.** Mevcut profil (BabyBear⁴); 72,9 kanıtlanabilir. 128 bitlik BabyBear⁵ ispatları sabitlenmiş Plonky3-recursion ile birleştirilemedi (Faz 2 denemesi) |
| Birleştirme ispatı (STARK) | **90,2 tahmini** | 45,1 (yarılanmış) | **Bilinen sınır**, yalnızca birleşik ispatı doğrulayan için. 32'lik grup ispatı; birleştirme 93,2; 74,0 kanıtlanabilir. Arweave'deki oy ispatlarından tam yeniden sayım birleştirme ispatına güvenmez, oy ispatının sınırına (101,5) dayanır |

İspatların genel düzeyi, taahhüt hash'inin çakışma sınırıyla (~123,6 bit) sınırlıdır.

Bu değerler varsayılan profilin (BabyBear⁴ + birleştirme) değerleridir: oyları Ethereum'a yazılabilecek tek bir ispatta birleştirmek
için seçildi ve bitleri bu yüzden düşüktür. İkinci profil (BabyBear⁸, Faz 11b'de yapılıyor) birleştirmesizdir ve 128 bit kanıtlanabilir
sağlamlığı hedefler (76 sorguyla 129,8); geniş hash'ler kullanır. Ethereum'a ispat yazmaz, yalnızca N_e kaydını ve ispatsız imzalı sonucu
yazar, çünkü bütün oy ispatlarını zincire yazmak ~650 kat pahalıdır. Ayrıntı: [`docs/proof-profiles.md`](docs/proof-profiles.md).

## Bilinen sınırlar

- **N_e kaydı zincire oylama sonunda yazılır.** Oylama sürerken aynı N_e'li ikinci oyu sunucu eler; çift sayımı
  birleşik ispat ve `NullifierRegistry` engeller. Sunucu bir oyu düşürürse seçmen bunu, liste yayımlanınca imzalı
  fişiyle kanıtlar. Gelecek hedefi canlı akıllı sözleşme denetimidir
  ([`docs/decisions.md`](docs/decisions.md), "Oylama sırasında N_e denetimi").
- **Birleşik ispatın devre içi doğrulayıcısında upstream'de açık bir düzeltme var** (Plonky3-recursion PR #484; sabitlenen sürüm
  etkileniyor). Yalnızca birleşik ispata dayanan denetimi ilgilendirir. Tam yeniden sayım (`verifier-cli election … --recount`, web
  doğrulayıcısı) her oy ispatını doğal doğrulayıcıyla denetler, etkilenmez ve önerilen yoldur
  ([`docs/proof-profiles.md`](docs/proof-profiles.md)).

## Durum

Geliştirme aşamalar hâlinde sürüyor; ilerleme için [`PROGRESS.md`](PROGRESS.md), kararlar için
[`docs/decisions.md`](docs/decisions.md).

## Repo yapısı

```
crates/     Rust kütüphaneleri: core, pq-crypto, circuits, api, db, chain, verify, metrics, wasm
services/   voting-server, verifier-worker, aggregator, edevlet-mock, relay-mock, admin-api, arweave-writer
apps/       voter-web, admin-web, verifier-web, verifier-cli, devtool, setup-ui
contracts/  Foundry sözleşmeleri
deploy/     docker-compose (yalnızca PostgreSQL; isteğe bağlı metrik profili)
docs/       karar kaydı ve belgeler (veritabanı şeması: docs/database.md)
scripts/    geliştirme, denetim ve kurulum betikleri
```

## Başlangıç

Gerekenler: Rust 1.100 (`rust-toolchain.toml`), Node.js ≥ 24, Docker (yalnızca PostgreSQL için),
Foundry 1.8.6. Araç sürümleri [`scripts/tool-versions`](scripts/tool-versions) dosyasında sabittir.

```sh
make hooks          # git kancaları (sır taraması, yazarlık kuralı)
make install-tools  # gitleaks, actionlint, zizmor (sabit sürüm, SHA-256 doğrulamalı)
make keys-dev       # geliştirme anahtarları ve veritabanı parolaları (secrets/dev/, 0600)
make dev            # PostgreSQL (Docker) + Anvil + ArLocal; Ctrl+C hepsini kapatır
make test           # testler
make test-db        # PostgreSQL testleri (göçler, iş kuyruğu, erişim ayrımı; Postgres'i başlatır)
make e2e            # 8 sahte seçmenle bütün bir oylama (Anvil + ArLocal); rapor: reports/e2e/report.html
make demo           # sahte oylama: tek sayfadan yönetici, seçmen ya da ikisi birden olun
make e2e-web        # aynı oylama, bir seçmen de tarayıcıdaki uygulamayla (ARGS=--manual: tarayıcıyı siz kullanırsınız)
make help           # bütün hedefler
```

Testler ve ölçümler sahte seçmenlerle yapılır; sistem gerçek seçmenler içindir. Araçların kullanımı:
[`apps/voter-web`](apps/voter-web/README.md) (seçmen uygulaması),
[`apps/devtool`](apps/devtool/README.md) (sahte seçmenlerle oylama ve rapor),
[`apps/verifier-cli`](apps/verifier-cli/README.md) ve [`apps/verifier-web`](apps/verifier-web/README.md) (sonucu bağımsız doğrulama),
[`services/aggregator`](services/aggregator/README.md) (birleştirme ve zincir komutları),
[`services/arweave-writer`](services/arweave-writer/README.md) (Arweave yüklemesi).

Gerçek sırlar (Sepolia, Solana devnet, Arweave cüzdanları) yalnızca gerçek ağ denemelerinde gerekir ve
yalnızca yerel `.env` dosyasına girilir; şablon [`.env.example`](.env.example). `.env` asla commit edilmez.
GitHub Actions'a hiçbir sır verilmez.

## Yazar ve katkılar

- **Yazar:** Doğan Orhun Tokdemir ([ORCID 0009-0003-2541-0794](https://orcid.org/0009-0003-2541-0794))
- **Araştırma ve test aşamalarına katkı:** Muhammed Emin Özkan, Eray Tuna
- **Danışman:** Dr. Öğr. Üyesi Derya Alsancak Arda

Atıf için [`CITATION.cff`](CITATION.cff). Katkı kuralları için [`CONTRIBUTING.md`](CONTRIBUTING.md).

## Lisans

İsteğinize göre [MIT](LICENSE-MIT) ya da [Apache-2.0](LICENSE-APACHE) lisansı (`MIT OR Apache-2.0`).
`services/arweave-writer`'ın bağımlılıklarıyla birlikte dağıtılan paketi, içerdiği GPL-3.0 bağımlılık nedeniyle
bütün olarak GPL-3.0'dır; servisin kendi kaynak kodu `MIT OR Apache-2.0` kalır.

---

## English summary

**zk-pqc-voting** is a research and graduation project: a blockchain-backed, post-quantum, anonymous and
end-to-end verifiable e-voting proof of concept. It uses only hash-based cryptography (Poseidon2 over
BabyBear), Plonky3 zk-STARKs with hiding FRI, and ML-DSA-65 (FIPS 204) signatures — no elliptic curves and no
STARK-to-SNARK wrapping. Voters prove eligibility and cast ballots in the browser (Rust → WebAssembly);
ballots are aggregated into one recursive proof that is stored on Ethereum (SSTORE2) and Arweave, so anyone
can verify the tally and their own ballot without trusting the system's servers.

Security levels: the target is at least 128 classical bits per component (a target comparable to NIST category 1). Poseidon2
digests give ~247-bit preimage and ~123.6-bit collision resistance (birthday bound, the NIST view);
ML-DSA-65 is category 3. STARK soundness depends on the parameter profile and is computed with Plonky3's
own calculator: the voter proofs use the current parameters (BabyBear⁴): **101.5 conjectured bits, a known limit**
(72.9 provable). BabyBear⁵ proofs would reach 128.4 bits, but the pinned Plonky3-recursion cannot aggregate
them (phase 2 trial). A verifier that checks only the aggregated proof relies on **90.2 conjectured bits** (a
group of 32; 74.0 provable); a full recount from the ballot proofs on Arweave relies on the ballot proofs'
101.5. Quantum figures for proofs halve the soundness bits, the proven worst case for Fiat–Shamir STARKs in the quantum
random oracle model (Chiesa–Manohar–Spooner 2019). These low figures are the price of aggregating every
ballot into one proof small enough for Ethereum; they can rise once Plonky3-recursion supports higher
extensions. The pinned Plonky3-recursion has an open upstream fix for its in-circuit verifier (PR #484); a full recount
(`verifier-cli election … --recount`) does not depend on it and is the recommended check. A second profile (BabyBear⁸,
wide hashes, 128 provable bits with 76 queries; in progress) has no aggregation: it writes no proof to Ethereum, only the
nullifier record and the signed result, since writing every ballot proof there would cost ~650 times more. See
`docs/proof-profiles.md` and `docs/decisions.md`.

> ⚠️ **Unaudited research code. Do not use it in a real election.**

Author: Doğan Orhun Tokdemir. Research and testing contributions: Muhammed Emin Özkan, Eray Tuna.
Advisor: Dr. Derya Alsancak Arda. Licensed under `MIT OR Apache-2.0`.
