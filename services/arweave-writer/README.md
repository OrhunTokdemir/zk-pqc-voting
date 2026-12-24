# arweave-writer

*English summary: uploads the voting database's queued Arweave items (each split into ≤100 000-byte chunks
plus a JSON index, every data item signed by the publisher's Solana key) to ArLocal (local) or Turbo
(turbo-dev, arweave-mainnet), one queued job at a time, and records the data item ids. Node ≥ 24. The
distributed bundle of this service is GPL-3.0 as a whole (see "Lisans").*

Oylama veritabanındaki `arweave_upload` işlerini sırayla alır ve `arweave_items` satırlarını Arweave'e
yükler. Baytları Rust servisleri (oylama sunucusu, birleştirici) hazırlar; yazıcı yalnızca denetler, böler,
imzalar, yükler ve veri öğesi (data item) kimliklerini yazar. Oy ispatları N_e sırasıyla kuyruğa girdiği
için yükleme sırası oy verme sırasını göstermez.

## Öğe biçimi

Her mantıksal öğe (bildirge, ağaçlar, her oy ispatı, (N_e, oy) listesi, birleşik ispat) şöyle yayımlanır
(`docs/decisions.md`, "Faz 8"):

- en çok 100.000 baytlık **parça** (chunk) veri öğeleri, sırayla;
- bir **index** veri öğesi: parça kimlikleri, boyutları, SHA-256 özetleri ve bütün öğenin boyutu ve SHA-256'sı
  (JSON; Rust'taki `zkv_api::publication::ItemIndex` ile aynı alanlar).

Etiketler (tag) yalnızca bulmak içindir: `App-Name`, `Format`, `Election-Id`, `Kind`, oy ispatında
`Proof-Id` (N_e), `Type` (`index`/`chunk`), `Sha256`, parçalarda `Chunk-Index`/`Chunk-Count`. Zaman, sıra
numarası, adres yoktur. Ortak sabitler `crates/api/fixtures/publication.json`'dadır.

Okuyucu öğeleri yayıncının owner adresiyle bulur: `base64url(SHA-256(Solana açık anahtarı))`. Yayıncının
Solana adresi bildirgede yazılıdır; yazıcı, bildirgedeki profil ya da adres kendisininkinden farklıysa
yüklemez (`wrong_profile`, `wrong_publisher`). Owner yalnızca süzgeçtir: güven içerikteki ML-DSA
imzalarından, özetlerden ve ispatlardan gelir.

## Tekrar yükleme yok

Veri öğeleri çapasız (anchor) imzalanır; Ed25519 imzası belirlenimci (deterministic) olduğu için aynı bayt
ve etiketler hep aynı kimliği verir. Yazıcı her veri öğesini göndermeden önce orada olup olmadığına bakar:
yarıda kalmış bir işin gönderilmiş parçaları yeniden gönderilmez, aynı iş iki kez çalışınca hiçbir şey
yeniden yüklenmez.

## Komutlar

Depo kökünden; ayarlar `.env` katmanlarından (`scripts/lib/envfile.mjs`):

```bash
node services/arweave-writer/src/main.mjs run [--once] [--free-only | --allow-paid [--max-winc N]] [--max-bytes N [--owner-confirmed]]
node services/arweave-writer/src/main.mjs address     # bildirgeye yazılacak yayıncı adresi
node services/arweave-writer/src/main.mjs reachable   # turbo-dev şu an çalışıyor mu (yükleme, fiyat, geçit); anahtar gerekmez
node services/arweave-writer/src/main.mjs preflight   # salt okunur: kredi, ücretsiz katman, bekleyen öğeler
node services/arweave-writer/src/main.mjs estimate --voters N --profile babybear4|babybear8   # salt okunur, turbo-dev ve arweave-mainnet
node services/arweave-writer/src/main.mjs topup --sol X   # yalnızca turbo-dev, proje sahibi: make turbo-dev-topup SOL=X
```

Çıkış kodları: 0 tamam, 1 çalışma hatası, 2 ayar ya da kullanım hatası, 3 ücretli yüklemeden sonra durdu,
4 harcama sınırına (`--max-winc`) geldi,
5 ücretsiz sınır bitti (`--free-only`, `--max-bytes` ya da Turbo'nun HTTP 402'si),
6 turbo-dev şu an cevap vermiyor (`reachable`, `preflight`, `estimate`).

## Profiller ve güvenlik

| Profil | Uçlar | Anahtar | Not |
|---|---|---|---|
| `arlocal` | `http://127.0.0.1:$ARLOCAL_PORT` | `DEV_SOLANA_SEED_FILE` (`make keys-dev`) | Testler ve ölçümler; ArLocal paketteki öğe imzalarını doğrulamaz (bilinen sınır). |
| `turbo-dev` | `upload.services.ar-io.dev`, `ar-io.dev` | `SOLANA_PRIVATE_KEY_FILE` (0600 dosya, `make setup-ui`) | Veri ~3 gün kalır; ücretsiz katman öğe başına ≤5 MiB, cüzdan başına 100 MiB. Yalnızca proje sahibi çalıştırır (`make e2e-turbo-dev`). |
| `arweave-mainnet` | `upload.ardrive.io`, `arweave.net` | `SOLANA_PRIVATE_KEY_FILE` | Kalıcı. `ARWEAVE_MAINNET_MAX_AR > 0`, `--max-bytes` ve terminalde profil adını yazmak gerekir. Ücretli yükleme yapılmaz: kredili cüzdan reddedilir. Yalnızca proje sahibi çalıştırır (`make e2e-arweave-mainnet`). |

- Her profilin URL'leri sabittir; yalnızca okuma ağ geçidi aynı profilin listesindeki başka bir adrese
  değiştirilebilir. CI ve uçtan uca test katmanları yalnızca `arlocal`'ı kabul eder.
- `--free-only` (turbo-dev; `make demo` kullanır): yazıcı, cüzdanın kalan ücretsiz hakkını aşacak öğeyi göndermeden durur.
- Turbo'da ücret alınan bir yüklemeden sonra yazıcı durur; `--allow-paid` yalnızca turbo-dev'de (devnet
  kredisi) kabul edilir. `--max-winc N` ile yazıcı o çalışmada harcanan kredi N winc'e ulaşınca durur; iş
  kuyrukta kalır. `make e2e-turbo-dev PAID=1` sınırı tahminin 1,5 katı verir ve sınırda sorar.
- **arweave-mainnet** ücretsiz sınırın içinde kalır: yazıcı başlarken Turbo'ya cüzdanın kalan ücretsiz baytını sorar ve her öğeden önce bakar;
  öğe sığmıyorsa hiçbir parçası gönderilmez, iş kuyrukta kalır, yazıcı durur. `estimate` orada seçimin tahmini boyutunu kalanla karşılaştırır.
- Yükleme anahtarsız istemciyle yapılır; ücret cüzdanın Turbo kredi bakiyesinden düşer, yükleme sırasında SOL
  ödenmez. Kredi `topup` ile alınır (`src/funding.mjs`): yalnızca turbo-dev, Solana RPC'nin devnet olduğu
  doğrulanır, bir seferde en çok 1 SOL, bakiyeler gösterilir ve terminalde "topup" yazılması beklenir.
- Anahtar, parola, N_e ve oy ispatlarının veri öğesi kimlikleri loglanmaz; hata iletileri ayar anahtarının
  adını söyler, değerini söylemez. İş hataları `jobs.last_error`'a sabit bir sözcük olarak yazılır.

## Testler

```bash
npm test --workspace services/arweave-writer   # çevrimdışı: biçim, etiket, ayar, imza, sahte Turbo sunucusu
make test-arweave                               # PostgreSQL + kendi başlattığı ArLocal
```

Testler ve ölçümler sahte seçmenlerle ve geliştirme anahtarlarıyla yapılır; gerçek Solana anahtarı (`SOLANA_PRIVATE_KEY_FILE`)
hiçbir testte kullanılmaz.

## Lisans

Kaynak kod `MIT OR Apache-2.0`. Turbo SDK zinciri `arweave-stream-tx` (GPL-3.0) ve `rpc-websockets`
(LGPL-3.0) içerir; bu paketler yalnızca bu servisten erişilir (`scripts/licenses.mjs` bunu denetler). Bu
servisin bağımlılıklarıyla birlikte dağıtılan paketi bir bütün olarak GPL-3.0 koşullarına tabidir.
