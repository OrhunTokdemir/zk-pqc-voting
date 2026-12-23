# devtool

*English summary: runs a whole election on this machine with fake voters, for tests and measurements.
Each fake voter's device sends the voter application's own requests, proofs and checks, through the OHTTP
relay by default; devtool also plays the administration (development keys). At the end it checks the
proven tally, the chain read-back, the Arweave items and the receipts, and writes a downloadable
`report.html`. There is no main-network profile. The system is for real voters; tests and measurements use
fake voters.*

Sistem gerçek seçmenler içindir; testler ve ölçümler devtool'un ürettiği sahte seçmenlerle (8, 64, 1.024)
tek makineden yapılır. devtool sisteme bir seçmen cihazı gibi bağlanır: aynı uçlar, aynı ispatlar, aynı
istemci denetimleri; seçmen istekleri varsayılan olarak aktarıcı (OHTTP relay) üzerinden gider. Yönetimin
işini (bildirge, oylama kökünün ve sonucun imzası) geliştirme admin anahtarıyla kendisi yapar.

## En kolay yol: `make e2e`

```bash
make keys-dev        # geliştirme anahtarları (secrets/dev/); make e2e eksik olanları kendisi de üretir
npm ci               # bir kez: yazıcının Node paketleri
npm --prefix tools/arlocal ci --allow-git=all   # bir kez: ArLocal
make e2e             # 8 sahte seçmenle bütün bir oylama; rapor: reports/e2e/report.html
```

`make e2e` ([`scripts/e2e`](../../scripts/e2e)) şunları yapar:

1. PostgreSQL'i (Docker) başlatır; Anvil'i ve ArLocal'ı `.env.e2e`'deki ayrı portlarda başlatır (çalışan bir
   `make dev` ile çakışmaz).
2. Sözleşmeleri Anvil'e dağıtır; veritabanlarının `e2e` şemalarını sıfırlar (geliştirme verisi `public`'te
   kalır).
3. Bütün servisleri release derlemesiyle başlatır: e-Devlet mock, oylama sunucusu, doğrulama işçisi, OHTTP ağ
   geçidi, aktarıcı, birleştirici (`aggregator run`), Arweave yazıcı (`arweave-writer run`).
4. `devtool scenario full`'u çalıştırır, sonra başlattığı her şeyi kapatır (Postgres açık kalır).

Yalnızca `.env.e2e`'nin açık değerleri kullanılır; `.env` hiç açılmaz. Başka seçenekler `ARGS` ile verilir:

```bash
make e2e ARGS="--voters 64 --group-size 32"
make e2e ARGS="--voters 1024 --group-size 32 --invalid 1% --double 1% --race 1%"
```

AVX2'li bir makinede ispatlar yaklaşık beş kat hızlıdır: `RUSTFLAGS="-C target-cpu=x86-64-v3" make e2e`
(CI böyle çalıştırır). Bellek 32 GB ise `CARGO_BUILD_JOBS=4` önerilir.

## Doğrudan çalıştırma

Servisler zaten çalışıyorsa (aynı ayar katmanıyla), depo kökünden çalıştırılabilir. e-Devlet kesimde uygunluk
ağacını kriterlere uyan **her** etkin kayıttan kurar; önceki koşuların `TEST-` hesapları da aynı ildedir ve
ağaca girer. Bu yüzden devtool her koşudan önce sıfırlanan bir şemada çalıştırılmalıdır (`make e2e` `e2e`
şemasını sıfırlar); yoksa ağaç birkaç koşuda dolar.

```bash
ZKV_CONFIG=e2e target/release/devtool scenario full --voters 8 --group-size 4
target/release/devtool report data/devtool/runs/<oylama-hex>    # report.html'i yeniden üretir
```

Seçmen uygulamasının (`apps/voter-web`) geliştirme derlemesine gömülecek açık anahtarları ve servis adreslerini
`devtool voter-config --out apps/voter-web/voter-config.json` yazar. Yalnızca `APP_ENV=dev`'de çalışır; dosyada sır yoktur,
git'e girmez. `--max-delay MS` uygulamanın istekler arasındaki rastgele beklemesini kısaltır.

`scenario full` seçenekleri:

| Seçenek | Anlamı |
|---|---|
| `--voters N` | sahte seçmen sayısı, 1–1.024 |
| `--candidates C` | aday sayısı, 1–8 (boş oy her zaman vardır; varsayılan 2) |
| `--distribution W,W,…` | seçenek başına oy payı: önce adaylar, sonra boş oy (varsayılan eşit) |
| `--group-size G` | bildirgedeki grup boyutu, 2–32 arası ikinin kuvveti (varsayılan 32) |
| `--invalid P` | başka bir oy için ispatlı oy gönderenlerin payı |
| `--wrong-root P` | oylama kökü olmayan bir köke karşı ispat gönderenlerin payı |
| `--double P` | ilk oyu sayıldıktan sonra ikinci oy gönderenlerin payı |
| `--race P` | aynı N_e ile iki farklı oyu aynı anda (her biri 0–50 ms rastgele beklemeyle) gönderenlerin payı |
| `--unsigned P` | e-Devlet imzası olmayan taahhüt gönderenlerin payı (bunlar oy vermez) |
| `--concurrency K` | aynı anda ispat sayısı (varsayılan: çekirdek ve boş belleğe göre) |
| `--jitter S` | her cihazın isteklerinden önce 0–S saniye rastgele bekleme (varsayılan 0) |
| `--guest S` | bir misafir seçmen: oyunu tarayıcıdan, seçmen uygulamasıyla verir; hazırlık ve oylama S saniye (10–3.600) uzar. `make e2e-web` kullanır |
| `--direct` | aktarıcı yerine doğrudan servislere (yalnızca geliştirme) |
| `--eth anvil\|sepolia` | Ethereum profili; servislerin ayarıyla (`ETH_PROFILE`) aynı olmalı. `sepolia` yalnızca proje sahibinindir (`make e2e-sepolia`) |
| `--arweave arlocal\|turbo-dev\|arweave-mainnet` | Arweave profili; yazıcının ayarıyla aynı olmalı. `arweave-mainnet` **kalıcıdır**: yalnızca `--eth sepolia`, babybear4 ve en çok 64 sahte seçmenle (`make e2e-arweave-mainnet`) |
| `--out DIR` | koşu klasörü (varsayılan `data/devtool/runs/<oylama-hex>`) |

Paylar `0.02` ya da `2%` biçiminde yazılır; toplamları en çok %75 olabilir. Reddedilen enjeksiyonlardan sonra
o seçmen doğru oyunu gönderir; böylece beklenen sayım, oy veren her sahte seçmeni bir kez sayar.

Aynı anda gönderilen iki oyda (`--race`) sunucuya **önce varan** geçerli oy sayılır, diğeri `duplicate`
(ya da ilki çoktan sayıldıysa 409) ile reddedilir. Hangisinin önce varacağı rastgele beklemeye bağlıdır; bu
yüzden beklenen sayım o seçmen için cihazın aldığı, sunucu imzalı fişteki oyu sayar (sonuçtan bağımsız).
Bir seçmenin iki kez sayılmasını her durumda birleşik ispat (N_e'ler kesin artan) ve zincirdeki
`NullifierRegistry` engeller.

`devtool estimate` bir oylamanın Sepolia'ya yazımını yerel bir kopyada çalıştırır ve kaleme göre gas'ı, SepoliaETH'i ve ana ağ
karşılığını yazar (`make estimate-sepolia`): `--voters N,…`, `--profile babybear4,babybear8`, `--nullifiers batch,slots`,
`--json DOSYA`. Foundry ister; anahtar okumaz, ağa bir şey göndermez, CI'da çalışmaz.

## Ne denetlenir

Koşunun sonunda, her biri `summary.json`'a ad, sonuç ve ayrıntıyla yazılır:

- ispatlanan sayım, sahte seçmenlerin verdiği sayıma (`expected.json`) eşit;
- sonuçtaki uygun seçmen, taahhüt ve geçerli oy sayıları ağaçlara ve sayılan oylara eşit;
- Anvil'den geri okunan paket, birleştiricinin klasöründekiyle bayt bayt aynı;
- ArLocal'daki öğeler (bildirge, iki ağaç, her sayılan oyun ispatı, oy listesi, birleşik paket) beklenen
  kümeyle tam aynı: hiçbiri eksik, farklı ya da fazla değil;
- yayımlanan listeden kurulan fiş taahhüdü (receipt commitment) imzalı sonuçtakiyle aynı;
- her sahte seçmenin (N_e, oy) çifti listede.

Koşu sırasında ayrıca her enjeksiyonun reddedildiği, aynı anda gönderilen iki oydan tam birinin sayıldığı ve
her doğru isteğin kabul edildiği denetlenir. Sonuç,
yönetim adına imzalanmadan önce verifier-cli ile doğrulanır.

## Çıktılar

Koşu klasöründe:

| Dosya | İçerik |
|---|---|
| `report.html` | tek dosyalık rapor: denetimler, sayım, aşamaların zaman çizelgesi, süre histogramları ve yüzdelikler, enjeksiyonlar ve ret nedenleri, boyutlar, gas, makine bilgisi. Betik ya da dış adres yok; tarayıcıdan PDF'e basılabilir. |
| `summary.json` | aynı bilgiler, makinenin okuyacağı biçimde (`zkv-devtool-run/v1`) |
| `expected.json` | beklenen sayım ve enjeksiyon sayıları |
| `timings.csv` | `aşama,ms` satırları, sıralı (olayların sırası kalmaz) |
| `voters.json` | **sahte seçmenlerin sırları** (0600; klasör 0700). Yalnızca bu makinede kalır. |
| `guest.json`, `guest-receipt.json` | `--guest` ile: misafirin `TEST-` hesabı ve indirdiği fiş (0600 klasörde). Yalnızca bu makinede kalır. |

`voters.json` ve misafirin iki dosyası dışında hiçbir seçmen değeri (s, K, N_e, C_e, kimlik, IP) yoktur. `make e2e`
yalnızca bu dört açık dosyayı `reports/e2e/`'ye kopyalar.

Çıkış kodları: 0 her denetim geçti, 1 bir denetim kaldı ya da koşu sürdürülemedi, 2 kullanım hatası,
reddedilen profil ya da geliştirme dışında istenen bir kolaylık.

## Güvenlik kuralları

- **Ethereum ana ağ profili yoktur:** `--eth mainnet` (ayarda da olsa) çıkış kodu 2.
- **Arweave ana ağı** yalnızca `--arweave arweave-mainnet` ile adı verilince kabul edilir; ayarda kalmış olması yetmez (çıkış kodu 2). Yalnızca
  proje sahibi çalıştırır: `make e2e-arweave-mainnet` (karar kaydı, Faz 15, "Arweave ana ağı koşusu").
- Tek makine kolaylıkları (aktarıcısız gönderim, beklemesiz istekler, `TEST-` hesapları) yalnızca
  `APP_ENV=dev`'de açıktır; başka her profilde devtool çalışmaz. Üretim profilleri gerçek seçmenler için
  tasarlanan sınırları korur.
- Hız sınırı muafiyetleri (aktarıcıda `RELAY_RATE_EXEMPT_ADDRS`, e-Devlet kaydında
  `EDEVLET_RATE_EXEMPT_ADDRS`) yalnızca geliştirmede ve yalnızca bu makinenin adresi içindir; başka bir
  profilde doluysa servis açılmaz.
- **turbo-dev** yalnızca proje sahibinin kendi denemesidir: `make e2e-turbo-dev`, `.env`'deki Solana devnet
  anahtarıyla; önce yazıcının `preflight`'ını gösterir ve terminalde "turbo-dev" yazılmasını ister. Veri
  yaklaşık üç gün kalır; ücretsiz katman cüzdan başına 100 MiB'tır (1.024 oyluk bir oylama bunu aşar).
  turbo-dev'de Arweave'den geri okuma yapılmaz; bunu koşudan sonra bağımsız doğrulayıcı yapar.
- **Sepolia** yalnızca proje sahibinindir: `make e2e-sepolia`; tahmin ve cüzdan gösterilir, "sepolia" yazılması istenir, harcama
  sınırında yeniden sorulur.

## Testler

```bash
cargo test -p zk-pqc-voting-devtool   # atama, takvim, yüzdelikler, rapor, sır dosyaları, profil reddi
make e2e                              # bütün oylama
```

Ayrıntılar: [`docs/TESTS.md`](../../docs/TESTS.md) ("Sahte seçmenlerle uçtan uca"), kararlar:
[`docs/decisions.md`](../../docs/decisions.md) ("devtool ve `make e2e`").
