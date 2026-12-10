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

## Durum

Geliştirme aşamalar hâlinde sürüyor; ilerleme için [`PROGRESS.md`](PROGRESS.md), kararlar için
[`docs/decisions.md`](docs/decisions.md).

## Repo yapısı

```
crates/     Rust kütüphaneleri: core, pq-crypto, circuits, api, db, chain, metrics, wasm
services/   voting-server, verifier-worker, aggregator, edevlet-mock, relay-mock, admin-api, arweave-writer
apps/       voter-web, admin-web, verifier-web, verifier-cli, devtool, setup-ui
contracts/  Foundry sözleşmeleri
deploy/     docker-compose (yalnızca PostgreSQL; isteğe bağlı metrik profili)
docs/       karar kaydı ve belgeler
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
make help           # bütün hedefler
```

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

> ⚠️ **Unaudited research code. Do not use it in a real election.**

Author: Doğan Orhun Tokdemir. Research and testing contributions: Muhammed Emin Özkan, Eray Tuna.
Advisor: Dr. Derya Alsancak Arda. Licensed under `MIT OR Apache-2.0`.
