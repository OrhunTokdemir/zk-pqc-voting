# CLAUDE.md — zk-pqc-voting

Yapay zekâ kodlama araçları (Claude Code dahil) için kurallar. **Her oturumda önce bunu, sonra
`PROGRESS.md`'nin ve `docs/decisions.md`'nin üzerinde çalışılan faza ait bölümlerini oku** (karar kaydının tamamını
değil). Kriptografi, bağımlılık, veri biçimi, sözleşme, güvenlik ya da para ile ilgili bir işten önce karar
kaydında o konunun eski kararlarını da ara (`grep -n '^##' docs/decisions.md` başlıkları verir). Ayrıntılı
inşa planı proje sahibinin makinesindeki yerel `task.md` dosyasıdır (repoda yoktur, `.gitignore`'dadır): varsa
önce Bölüm 1'ini, sonra yalnızca üzerinde çalışılan fazın bölümünü oku. Bir kural ile bir görev çelişirse
kural kazanır; durumu kullanıcıya söyle.

## 1. Sırlar (en önemli kural)

- **Sır içeren dosyaları kullanıcıya o anda sorup "evet" almadan OKUMA:** `.env`, `.env.local`,
  `.env.*.local`, `secrets/**`, `*.jwk.json`, `*keystore*`, `~/.foundry/keystores/**`, cüzdan dışa aktarımları.
  Read aracı, `cat`, `head`, `tail`, `less`, `grep`, `rg`, `sed`, `awk`, `source`, `xxd`, `strings` ve
  benzerleri dahil. Bir izin bir sonrakine geçmez.
- **Dolaylı yoldan da açığa çıkarma:** `env`, `printenv`, `set`, `export -p`, `docker compose config`,
  `docker inspect`, `set -x` içeren betikler, `.env`'i yükleyip değer yazdıran her komut yasak.
- Bir sırrın ayarlı olup olmadığını yalnızca `make doctor` ile öğren (değer basmaz, ama sır dosyalarını açar). Her
  çalıştırmadan önce sor.
- Kullanıcıdan sohbette sır isteme. Sohbete sır yapıştırılırsa kullanma, uyar, anahtarı değiştirmesini öner.
- Sırları koda, teste, loga, commit'e, Docker imajına, CI'a, komut satırı argümanına koyma (argümanlar `ps`
  ve kabuk geçmişinde görünür). Sırlar ortam değişkeni ya da dosya yolu ile verilir.
- Testler gerçek sır istemez: Anvil'in açık test anahtarları, ArLocal, `make keys-dev` ile üretilen
  geliştirme anahtarları kullanılır.
- Serbestçe okunabilir: ispatlar, test vektörleri, açık anahtarlar, adresler, raporlar, `.env.example`,
  `.env.ci`, `.env.e2e`, kaynak kod. `.env.ci` ve `.env.e2e` repodadır ve sır içermez (testle denetlenir); proje
  sahibi bu ikisine, kendi genel kuralındaki `.env.*` yasağından açıkça istisna tanıdı.

## 2. Para harcayan ve geri alınamayan işlemler

- **Ana ağ işlemlerini (`mainnet`, `arweave-mainnet`) asla kendin çalıştırma.** Komutu ve tahmini maliyeti
  hazırla; kullanıcı çalıştırır.
- Sepolia ve `turbo-dev` denemelerinin her birinden önce sor.
- Dosya silme, var olan kodun üzerine yazma, dal silme, veritabanı sıfırlama, `git push` (her seferinde),
  `main`'e merge, repo/issue/PR/sürüm oluşturma: önce sor. Faz dallarında (`faz-N-kisa-ad`) yerel commit serbest.
- **GitHub'a sır eklenmez** (`gh secret set`, `gh variable set` yok). Projenin tek GitHub sırrı `GITHUB_TOKEN`.

## 3. Yazarlık ve tanıtım

- **Claude hiçbir yerde yazar, ortak yazar ya da katkıcı olarak geçmez:** commit mesajlarında
  `Co-Authored-By: Claude …` yok; PR, sürüm notu, CHANGELOG'da "Generated with Claude Code" yok;
  `CITATION.cff`, README, `package.json`, `Cargo.toml`, lisans telif satırları Claude'u içermez; kod
  yorumlarında "Claude tarafından yazıldı" yok. `commit-msg` kancası bunu zorlar (`make hooks`).
  Yanlışlıkla çiğnenirse kullanıcıya hemen söyle; push edilmiş geçmişi değiştirmek için önce sor.
- Yazar ve katkı listesini yalnızca proje sahibi belirler; ekleme ya da çıkarma yapma.
- **Proje yalnızca "araştırma ve bitirme projesi" olarak tanıtılır.** Hiçbir yayımlanan dosyada, commit
  mesajında, issue'da, PR'da ya da açıklamada başka bir kurum, fon programı ya da başvurudan söz edilmez.
  Kişisel veriler (ör. öğrenci numaraları) hiçbir yere yazılmaz.

## 4. Kod ve süreç

- Lisans `MIT OR Apache-2.0`; her kaynak dosyada `SPDX-License-Identifier: MIT OR Apache-2.0`.
- Kod, tanımlayıcılar, commit mesajları İngilizce; belgeler Türkçe (README'de İngilizce özet); arayüz
  metinleri Türkçe + İngilizce.
- **Kriptografi:** eliptik eğri ve Groth16 yok. Hash (Poseidon2, SHA-256, SHA-3, BLAKE3), STARK (Plonky3),
  ML-DSA, ML-KEM. İstisnalar yalnızca dışarıdan gelenler: TLS sertifikaları, Ethereum hesapları (secp256k1),
  Solana hesapları (Ed25519); bunlara güvenilmez, içerik ML-DSA ile imzalanır. Bir istisna daha: hibrit
  KEM'lerin klasik bileşeni (TLS X25519MLKEM768, OHTTP X-Wing); tek başına güvenilmez.
- **Kendi kriptografini yazma.** Yalnızca `docs/decisions.md`'de onaylı kütüphaneler. RustCrypto `ml-dsa`
  kullanılmaz. Listede olmayan bir kriptografi kütüphanesi gerekirse sor.
- Her faz kendi dalında; küçük commit'ler; faz bitince testler geçer, `PROGRESS.md` ve `docs/decisions.md`
  güncellenir, kullanıcıya özet verilir.
- Her soru cevabı ve önemli teknik seçim `docs/decisions.md`'ye yazılır (tarih, soru, seçenekler, karar,
  gerekçe). Geri alması pahalı kararları (veri biçimi, devre, sözleşme arayüzü, güvenlik, para) sor; ucuz
  olanlarda en sade seçeneği seç ve kayda yaz.
- Doğrulamadan "çalışıyor" deme. Bir API'nin varlığını, sürümünü ya da davranışını bilmiyorsan belgesine ya
  da koduna bak.
- Bağımlılık lisans izin listesi: MIT, Apache-2.0, BSD-2/3-Clause, ISC, 0BSD, Unlicense, CC0-1.0, Zlib,
  Unicode-3.0, MPL-2.0, BlueOak-1.0.0. GPL/LGPL yalnızca `services/arweave-writer` içinde, Turbo SDK zinciri
  üzerinden. Adıyla iki istisna (Next.js ile gelir, yayımlanan çıktıda yoktur): `caniuse-lite` (CC-BY-4.0) ve `sharp`'ın
  libvips dosyaları (LGPL-3.0-or-later).

## 5. Komutlar

`make help` bütün hedefleri listeler. Sık kullanılanlar: `make hooks` (git kancaları), `make keys-dev`
(geliştirme anahtarları), `make dev` (Postgres + Anvil + ArLocal), `make test`, `make test-db` (Postgres
testleri), `make ci-local`, `make check-workflows`. `make doctor` ve `make db-reset` her seferinde önce sorulur.
Ağır derlemeden önce `make disk-check` ile boş yere bakılır. `target/debug` 30 GB'ı aşarsa, derleme yokken,
sormadan silinir (`cargo clean --profile dev`; `make clean-debug`'ın yaptığı) ve kullanıcıya ne kadar yer açıldığı
söylenir. `target/` altındaki başka her şey için önce sorulur.
