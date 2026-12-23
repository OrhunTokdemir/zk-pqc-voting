# zk-pqc-voting

[![ci](https://github.com/OrhunTokdemir/zk-pqc-voting/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/OrhunTokdemir/zk-pqc-voting/actions/workflows/ci.yml)
[![e2e](https://github.com/OrhunTokdemir/zk-pqc-voting/actions/workflows/e2e.yml/badge.svg?branch=main)](https://github.com/OrhunTokdemir/zk-pqc-voting/actions/workflows/e2e.yml)
[![guard](https://github.com/OrhunTokdemir/zk-pqc-voting/actions/workflows/guard.yml/badge.svg?branch=main)](https://github.com/OrhunTokdemir/zk-pqc-voting/actions/workflows/guard.yml)
[![Lisans: MIT OR Apache-2.0](https://img.shields.io/badge/lisans-MIT%20OR%20Apache--2.0-blue.svg)](#lisans)
[![Rust 1.100](https://img.shields.io/badge/rust-1.100-orange.svg)](rust-toolchain.toml)

**Blok Zincir Tabanlı Kuantum Sonrası Sıfır Bilgi İspatlı Elektronik Oylama Sistemi**

> ⚠️ **Denetlenmemiş araştırma kodudur. Gerçek bir seçimde kullanılmamalıdır.**
> Araştırma ve bitirme projesi kapsamında geliştirilen bir kavram kanıtıdır (proof of concept).

Seçmen, kim olduğunu söylemeden seçmen olduğunu ispatlar ve oyunu tarayıcıdan verir. Oylar kimliksiz yayımlanır; sonucu ve kendi
oyunun sayıldığını herkes, sistemin hiçbir servisine güvenmeden, Ethereum ve Arweave'deki kayıtlardan denetler. İspatlar yalnızca hash tabanlı
zk-STARK'tır (Plonky3), imzalar ML-DSA-65'tir (FIPS 204). SNARK kaplaması yoktur; eliptik eğri yalnızca dış sistemlerde (TLS, blokzincir hesapları) ve
hibrit anahtar değişiminin klasik yarısında bulunur, tek başına ona güvenilmez.

<img src="docs/screens/08-choose.png" alt="Seçmen uygulaması: adaylar ve boş oy" width="400"> <img src="docs/screens/panel-result.png" alt="Yönetim paneli: resmî sonuç" width="440">

## Nasıl çalışır

1. **Kayıt:** cihaz bir gizli değer üretir; e-Devlet'e (bu projede bir taklit) yalnızca ondan türeyen anahtar, kimlikle birlikte gider.
2. **Hazırlık:** cihaz "uygun seçmenlerden biriyim" ispatını verir ve kimliksiz bir taahhüt bırakır. İstekler, IP adresini içerikten ayıran bir
   aktarıcıdan (Oblivious HTTP) geçer.
3. **Oy:** cihaz "hazırlananlardan biriyim, oyum geçerli" ispatını üretir. Aynı seçmenin ikinci oyu, kimliği bilinmeden elenir.
4. **Sayım:** oy ispatları tek bir birleşik ispatta toplanır (BabyBear⁴) ya da tek tek yeniden doğrulanır (BabyBear⁸). Yönetim sonucu, kendi
   bilgisayarında yeniden saydıktan sonra imzalar.
5. **Doğrulama:** herkes tarayıcıda ya da komut satırında bütün oyları yeniden sayabilir.

Diyagramlarla ayrıntısı: [`docs/architecture.md`](docs/architecture.md).

## Denemek

Linux (x86-64), Docker, Node.js 24, Rust ve Foundry gerekir ([ayrıntı](docs/USER_GUIDE.md#61-gerekenler)).

```sh
make install-tools                              # sabit sürümlü araçlar
npm ci && npm --prefix tools/arlocal ci --allow-git=all
make demo                                       # tarayıcıda sahte bir oylama: yönetici, seçmen ya da ikisi birden olun
```

Her şey bu bilgisayarda, uydurma seçmenlerle çalışır; sır ve para gerekmez. Bütün komutlar: `make help`.

## Belgeler

| Belge | İçerik |
|---|---|
| [`USER_GUIDE.md`](docs/USER_GUIDE.md) | Seçmen, yönetici, doğrulayan ve kuran kişi için adım adım kullanım |
| [`architecture.md`](docs/architecture.md) | Bileşenler, güven sınırları, aşamalar, akış diyagramları |
| [`SECURITY.md`](docs/SECURITY.md) | Tehdit modeli, bilinen sınırlar, açık bildirmek |
| [`security-levels.md`](docs/security-levels.md) | Her bileşenin bit değeri ve uyulan standartlar |
| [`proof-profiles.md`](docs/proof-profiles.md) | İki ispat profili ve aralarındaki seçim |
| [`api.md`](docs/api.md) · [`database.md`](docs/database.md) | Uç noktalar ve portlar · tablolar ve ER diyagramları |
| [`METRICS.md`](docs/METRICS.md) · [`TESTS.md`](docs/TESTS.md) | Ölçümler · test kataloğu |
| [`mainnet-runbook.md`](docs/mainnet-runbook.md) | Ethereum ana ağında bugün yapılabilenler ve maliyetleri |
| [`CHANGELOG.md`](CHANGELOG.md) | Sürüm notları |
| [`decisions.md`](docs/decisions.md) · [`PROGRESS.md`](PROGRESS.md) | Karar kaydı · ilerleme ve açık işler |

## Durum

| | |
|---|---|
| Yerelde uçtan uca | Çalışıyor: iki profilde 1.024 sahte seçmene kadar ölçüldü |
| Deneme ağları (Sepolia, turbo-dev) | 64 sahte seçmenle, BabyBear⁴ profilinde ölçüldü |
| Ana ağ | Uçtan uca seçim henüz mümkün değil |
| Bağımsız güvenlik denetimi | Yapılmadı |

Son sürüm: 0.1.0, ön sürüm ([sürüm notları](CHANGELOG.md)).

**Öne çıkan sınırlar** (tamamı: [`SECURITY.md`](docs/SECURITY.md#5-bilinen-sınırlar)):

- İmzalı fiş oyu gösterir; rüşvete ve baskıya karşı koruma yoktur (L1).
- Oylama sunucusu oyları görür. Kimliği bilmez, ama kötü niyetliyse oylama ağacını indiren IP adresini zamana bakarak oyla eşleştirebilir (L2, L5).
- Varsayılan profilin ispatları 128 bitin altındadır: oy ispatı 101,5, birleşik ispat 90,2 bit (tahmini). BabyBear⁸ en az 128 bit
  kanıtlanabilir sağlamlık verir.
- Birleşik ispatın devre içi doğrulayıcısında upstream'de açık bir düzeltme var. Önerilen denetim, bundan etkilenmeyen tam yeniden
  sayımdır (L17).

## Repo yapısı

```
crates/     Rust kütüphaneleri: core, pq-crypto, circuits, ohttp, api, net, config, db, chain, metrics, verify, wasm, verify-wasm
services/   voting-server, verifier-worker, aggregator, arweave-writer, admin-api, edevlet-mock, relay-mock
apps/       voter-web, admin-web, admin-cli, verifier-web, verifier-cli, setup-ui, devtool
contracts/  Solidity sözleşmeleri (Foundry)
deploy/     docker-compose: PostgreSQL, isteğe bağlı Prometheus ve Grafana
docs/       belgeler ve ekran görüntüleri
reports/    ölçüm raporları
scripts/    geliştirme, denetim ve kurulum betikleri
```

Geliştirmeye başlamak ve katkı kuralları: [`CONTRIBUTING.md`](CONTRIBUTING.md).

## Yazar ve katkılar

- **Yazar:** Doğan Orhun Tokdemir ([ORCID 0009-0003-2541-0794](https://orcid.org/0009-0003-2541-0794))
- **Araştırma ve test aşamalarına katkı:** Muhammed Emin Özkan, Eray Tuna
- **Danışman:** Dr. Öğr. Üyesi Derya Alsancak Arda

Atıf için [`CITATION.cff`](CITATION.cff).

## Lisans

İsteğinize göre [MIT](LICENSE-MIT) ya da [Apache-2.0](LICENSE-APACHE) lisansı (`MIT OR Apache-2.0`).
`services/arweave-writer`'ın bağımlılıklarıyla birlikte dağıtılan paketi, içerdiği GPL-3.0 bağımlılık nedeniyle
bütün olarak GPL-3.0'dır; servisin kendi kaynak kodu `MIT OR Apache-2.0` kalır.

---

## English summary

> ⚠️ **Unaudited research code. Do not use it in a real election.**

**zk-pqc-voting** is a research and graduation project: a blockchain-backed, post-quantum, anonymous and end-to-end verifiable e-voting proof
of concept. Voters prove in the browser that they are eligible, without saying who they are, and cast a ballot with a zero-knowledge proof.
Anyone can recount every ballot from the public records on Arweave and Ethereum without trusting the system's servers. Proofs are hash-based
zk-STARKs (Plonky3, Poseidon2 over BabyBear) and signatures are ML-DSA-65 (FIPS 204); elliptic curves appear only in outside systems (TLS,
blockchain accounts) and as the classical half of hybrid key exchange, and are not relied on alone.

- **Two proof profiles.** BabyBear⁴ (default) aggregates all ballots into one proof small enough for Ethereum, at 101.5 (ballot) and 90.2
  (aggregate) conjectured bits, a known limit. BabyBear⁸ has at least 128 provable bits and no aggregation: every ballot proof is recounted.
- **Status.** Runs end to end on one machine (measured with up to 1,024 fake voters in both profiles) and on the Sepolia and turbo-dev test
  networks (64 fake voters, BabyBear⁴). An end-to-end mainnet election is not possible yet. Release notes: [`CHANGELOG.md`](CHANGELOG.md#english-summary).
- **Try it.** `make demo` plays a mock election in the browser. The applications are in Turkish and English; the documents are in Turkish.
- **Read more.** English summaries: [`docs/SECURITY.md`](docs/SECURITY.md#english-summary) (threat model and known limits) and
  [`docs/security-levels.md`](docs/security-levels.md#english-summary) (security levels and standards).

Author: Doğan Orhun Tokdemir. Research and testing contributions: Muhammed Emin Özkan, Eray Tuna. Advisor: Dr. Derya Alsancak Arda. Licensed
under `MIT OR Apache-2.0`.
