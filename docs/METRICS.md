# Metrikler

Her metriğin tanımı, birimi ve gizlilik notu: servislerin canlı metrikleri (Faz 12, aşağıda "Canlı metrikler"), deney
raporlarının dosyaları (Faz 12, "Deney raporları") ve
çevrim dışı ölçümler (Faz 2: ispatlar ve birleştirme; Faz 6: OHTTP aktarıcı; Faz 7: Ethereum'a yazımın gas'ı; Faz 8: uçtan
uca oylama; Faz 9: seçmenin tarayıcısı; Faz 11b: iki ispat profili yan yana).

## Gizlilik kuralları

- Etiketlerde ve ölçüm dosyalarında `N_e`, `C_e`, K, oylama ağacı yaprağı, IP, user-agent, oturum belirteci
  yok.
- Servisler tek tek isteklerin zamanını loglamaz; yalnızca histogramlar ve sayaçlar vardır. Sayaçları düzenli aralıkla okuyup saklayan bir
  araç ise zamanı dolaylı olarak kaydeder (aşağıda, "Prometheus ve Grafana").
- Gerçek seçmen cihazlarından ölçüm toplanmaz; istemci ölçümleri test cihazlarından gelir.
- Aşağıdaki ölçümler rastgele üretilen test seçmenleriyle alınır; hiçbir kişisel veri içermez.

## Canlı metrikler

Her servis Prometheus metin biçiminde (sürüm 0.0.4) `GET /metrics` yayımlar. Metrik dinleyicisi ayrı bir porttadır ve
yalnızca loopback adresine (`METRICS_BIND`, varsayılan `127.0.0.1`) bağlanır; başka bir adres reddedilir. Portlar
`.env.example`'da (`*_METRICS_PORT`, 9101–9108); boş port o servisin metriklerini kapatır. Değerler sürecin
başlangıcından beri tutulur, bellekte kalır, diske yazılmaz.

**Gizlilik (koddan zorlanır):**
- Etiket değerleri program metnindeki sabitlerdir (Rust'ta `&'static str`, Node'da sabit listeler). Çalışma anındaki tek
  etiket HTTP yolunun **şablonudur** (`/v1/elections/{election_id}`); yolun kendisi (içindeki oylama kimliğiyle) etikete
  girmez. 8 karakterden uzun hex dizisi, IP adresi ya da `@` içeren bir etiket yazılmaz (`crates/metrics`, `check_private`).
- **Oylama etiketi yok** (task.md 7.2'den sapma): oylama kimliği 56 hex'lik bir değerdir. Metrikler servis toplamıdır;
  oylama başına sayılar veritabanında ve paneldedir.
- Uçtan uca testin son denetimlerinden biri bütün servislerin çıktısını okur ve her sahte seçmenin s, K, N_e, C_e,
  kimlik ve parolasını ve `127.0.0.1`'i arar ("metriklerde seçmen değeri ve adres yok").
- Servis tek tek isteklerin zamanını tutmaz: yalnızca sayaç, gösterge ve sabit kovalı histogram.

**Kovalar:** süreler (saniye) 0,001 … 3.600 (`SECONDS`); gas 50 bin … 60 M (`GAS`).

### Bütün servisler

| Metrik | Tür | Etiketler | Birim | Anlamı |
|---|---|---|---|---|
| `http_requests_total` | sayaç | `service`, `route`, `status` | istek | Cevaplanan istekler. Kapının yönlendirmeden önce reddettikleri ve hiçbir yola uymayanlar burada yok (servisin kendi sayaçlarında). |
| `http_request_seconds` | histogram | `service`, `route` | s | Bir isteğin cevaplanma süresi. |
| `process_start_time_seconds` | gösterge | — | Unix s | Sürecin başlama anı. |
| `process_resident_memory_bytes` | gösterge | — | bayt | Sürecin şu anki yerleşik belleği (Linux `VmRSS`). |
| `process_peak_resident_memory_bytes` | gösterge | — | bayt | Başlangıçtan beri en büyük yerleşik bellek (`VmHWM`; Rust servisleri). |

`service`: `edevlet-identified`, `edevlet-anonymous`, `voting-server`, `relay`, `ohttp-gateway`, `admin-api`.

### e-Devlet mock (`EDEVLET_METRICS_PORT`, 9101)

| Metrik | Tür | Etiketler | Anlamı |
|---|---|---|---|
| `edevlet_registrations_total` | sayaç | — | Kaydedilen hesaplar (K). |
| `edevlet_approvals_total` | sayaç | `result` (`issued`, `repeated`, `refused`) | İzin (onay) istekleri. |
| `edevlet_status_queries_total`, `edevlet_wrong_passwords_total`, `edevlet_rate_limited_total`, `edevlet_rejected_requests_total` | sayaç | — | Kayıt durumu sorguları; yanlış parola, hız sınırı ve kapı yüzünden reddedilenler. |
| `edevlet_eligibility_requests_total`, `edevlet_trees_built_total`, `edevlet_trees_served_total` | sayaç | — | Oylama sunucusunun uygunluk ağacı istekleri; kurulan ve verilen ağaçlar. |

### Oylama sunucusu (`VOTING_SERVER_METRICS_PORT`, 9102)

| Metrik | Tür | Anlamı |
|---|---|---|
| `commitments_received_total`, `ballots_received_total` | sayaç | Kaydedilen taahhütler ve oylar (ardından işçinin kararını bekler). |
| `voter_requests_refused_total` | sayaç | Kapının, hız sınırının ya da ucuz bir denetimin kayıttan önce reddettiği seçmen istekleri. |
| `submission_record_seconds` | histogram (`kind`: `commitment`, `ballot`; s) | Kaydedilen bir gönderimin işleyicinin başından satırının ve işinin commit'ine kadar süresi: denetimler, sorgular, ekleme. Kayıttan önce reddedilenler sayılmaz. |
| `decision_wait_seconds` | histogram (`kind`, `result`: `decided`, `timeout`; s) | Kaydedilen gönderimin işçinin kararını bekleyişi (en çok 1 s). `decided`: karar (ya da kopan bağlantı) uyandırdı; `timeout`: süre doldu, cihaz durumu sonra sorar. |

### Doğrulama işçisi (`VERIFIER_WORKER_METRICS_PORT`, 9103)

| Metrik | Tür | Etiketler | Birim | Anlamı |
|---|---|---|---|---|
| `commitments_decided_total` | sayaç | `result` (`accepted`, `bad_permit`, `malformed`, `invalid_proof`, `duplicate`) | taahhüt | Kararlar; işin işlemi (transaction) kesinleştikten sonra sayılır. |
| `ballots_decided_total` | sayaç | `result` (`verified`, `invalid_proof`, `duplicate`) | oy | Aynı. |
| `commitment_verify_seconds` | histogram | `profile` (`babybear4`, `babybear8`) | s | Yalnızca denetim: izin imzası ve izin ispatı. |
| `ballot_verify_seconds` | histogram | `profile` | s | Yalnızca oy ispatının doğrulanması. |
| `job_duration_seconds` | histogram | `job` | s | İşin alınmasından bitmesine: doğrulama, satır okuma ve yazma, kilitler, kesinleştirme. |
| `job_phase_seconds` | histogram | `job`, `phase` | s | Aynı işin adımları: `take` (işin kuyruktan alınması; boşta bekleme dahil değil), `read` (satırın okunması), `verify` (ispat ve izin denetimi), `sign` (fişin imzası), `decide` (kilitler ve kararın yazılması), `commit` (işlemin kapanması). `take` dışındakilerin toplamı `job_duration_seconds`'tır. |
| `job_retries_total` | sayaç | `job` | iş | Başarısız denemeden sonra kuyruğa dönen işler. |
| `queue_depth` | gösterge | `job` (her iş türü) | iş | Bekleyen ya da yürüyen işler (5 s'de bir örneklenir). |
| `jobs_failed` | gösterge | `job` | iş | Bütün denemeleri başarısız olmuş, paneli bekleyen işler. |
| `pending_age_seconds` | gösterge | `job` | s | Türün en eski işinin kuyrukta geçirdiği süre (aşağıdaki not). |

Kuyruk göstergelerini yalnızca bu işçi yayımlar (her iş türü için), Prometheus'ta bir kez görünsünler diye.
**`pending_age_seconds`:** `jobs` tablosu bilerek zaman tutmaz (oy başına zaman kaydı yok). İş numaraları yalnızca artar;
işçi her örnekte (en büyük numara, zaman) çiftini bellekte tutar ve en eski işin yaşını, numarasına ilk ulaşan örnekten
hesaplar. Bir örnek aralığı (5 s) içinde doğrudur ve işçinin başlangıcından eski olamaz.

Bir gönderimin sunucudaki süresi (`http_request_seconds{route="/v1/ballots"}`) kabaca kaydı ve karar beklemesidir
(`submission_record_seconds` + `decision_wait_seconds`, ardından satırın bir kez okunması); beklemenin içinde işin kuyrukta
bekleyişi ve işçinin işi vardır. `ballot_verify_seconds` ile `job_duration_seconds{job="verify_ballot"}` arasındaki fark, bir kararın ispat dışındaki
süresidir; `queue_depth` ve `pending_age_seconds` kuyrukta bekleyişi gösterir.

### Aktarıcı ve ağ geçidi (`RELAY_METRICS_PORT` 9105, `OHTTP_GATEWAY_METRICS_PORT` 9104)

| Metrik | Tür | Etiketler | Anlamı |
|---|---|---|---|
| `relay_forwarded_total` | sayaç | — | Ağ geçidine iletilen ve cevaplanan istekler. |
| `relay_rejected_total` | sayaç | `reason` (`refused`, `rate_limited`, `busy`, `gateway_error`) | Aktarıcının reddettikleri. |
| `ohttp_gateway_forwarded_total` | sayaç | — | Çözülen, iletilen ve cevaplanan istekler. |
| `ohttp_gateway_rejected_total` | sayaç | `reason` (`refused`, `undecryptable`, `refused_inner`, `not_from_relay`, `target_error`, `busy`) | Ağ geçidinin reddettikleri. |

### Birleştirici (`AGGREGATOR_METRICS_PORT`, 9106)

| Metrik | Tür | Etiketler | Birim | Anlamı |
|---|---|---|---|---|
| `job_duration_seconds`, `job_retries_total` | histogram, sayaç | `job` (`aggregate`, `chain_write`) | s, iş | İşçidekiyle aynı. |
| `aggregation_seconds` | histogram | `group_size` | s | Bir oylamanın birleştirilmesi (denetimler, gruplar, birleştirmeler). |
| `aggregation_group_seconds` | histogram | `group_size` | s | Bir grubun ispatı. |
| `aggregation_merge_seconds` | histogram | `group_size` | s | İlk birleştirmeden son ispata. |
| `aggregation_peak_rss_bytes` | gösterge | `group_size` | bayt | Son birleştirmeden sonra sürecin en büyük yerleşik belleği. |
| `count_verify_seconds` | histogram | `profile` (`babybear8`) | s | Birleştirmesiz sayımda bütün oy ispatlarının doğrulanması. |
| `chain_tx_gas_used` | histogram | `profile`, `kind` | gas | Kazılan bir işlemin harcadığı gas. |
| `chain_tx_cost_wei_total` | sayaç | `profile`, `kind` | wei | Ödenen ücret (harcanan gas × etkin gas fiyatı); geri dönen işlem de ödenir. |
| `chain_inclusion_seconds` | histogram | `profile`, `kind` | s | İşlemin gönderilmesinden makbuzuna. |
| `chain_tx_reverted_total` | sayaç | `profile`, `kind` | işlem | Kazılıp geri dönen işlemler. |

`profile`: `anvil`, `anvil-fork`, `sepolia`, `mainnet`. `kind`: `sstore2_write`, `register`, `nullifiers_record`,
`nullifiers_close`. Sayaçlar `f64` tutar: wei toplamı Prometheus'ta yaklaşıktır; kesin tutarlar veritabanındadır.
İstemci işlemi kendisi yeniden göndermez; başarısız yazım `job_retries_total{job="chain_write"}`'te görünür (task.md
7.2'deki `chain_tx_retries_total` bu yüzden yok).

### Arweave yazıcı (`ARWEAVE_WRITER_METRICS_PORT`, 9107)

| Metrik | Tür | Etiketler | Birim | Anlamı |
|---|---|---|---|---|
| `arweave_upload_items_total` | sayaç | `profile`, `kind` | öğe | Yüklenen mantıksal öğeler (parçalar ve dizini). |
| `arweave_upload_data_items_total` | sayaç | `profile`, `kind` | veri öğesi | Gönderilen imzalı veri öğeleri. |
| `arweave_upload_bytes_total` | sayaç | `profile`, `kind` | bayt | Gönderilen veri öğelerinin baytı, başlıklarıyla. |
| `arweave_upload_seconds` | histogram | `profile`, `kind` | s | Bir mantıksal öğenin imzalanıp gönderilmesi. |
| `arweave_credits_spent_winc_total` | sayaç | `profile`, `kind` | winc | Turbo'nun aldığı kredi (ArLocal'da ve ücretsiz katmanda 0). |
| `turbo_credits_winc` | gösterge | `profile` | winc | Yazıcı başladığında yayımcının Turbo kredisi. |
| `job_duration_seconds`, `job_retries_total` | histogram, sayaç | `job` (`arweave_upload`) | s, iş | İşçidekiyle aynı. |

`profile`: `arlocal`, `turbo-dev`, `arweave-mainnet`; `kind`: Arweave öğe türleri (`manifest`, `ballot-proof`, …).

### Yönetim API'si (`ADMIN_API_METRICS_PORT`, 9108)

| Metrik | Tür | Etiketler | Birim | Anlamı |
|---|---|---|---|---|
| `wallet_balance` | gösterge | `chain` (`ethereum`, `solana`, `arweave`), `profile`, `role` (`chain_writer`, `arweave_writer`) | ETH, SOL, AR | Yayın hesabının, panelin Cüzdanlar ekranının son okuduğu bakiyesi. Açık bilgi; adres etiket değildir. Arka planda okunmaz: panel cüzdanları okudukça (en çok 30 s'de bir) güncellenir, yoksa eski değerde kalır. |

Oylama başına harcamalar metrik değildir (oylama etiketi yok): her Ethereum işleminin ücreti `chain_transactions`
tablosunda, her Arweave yüklemesinin baytı ve kredisi `arweave_items` satırında tutulur; panelin "Raporlar" sayfası
bunları USD karşılıklarıyla gösterir ve JSON ile CSV olarak dışa aktarır (karar kaydı, "Harcamaların kaydı").

### Prometheus ve Grafana (`make metrics-up`)

```sh
make keys-dev        # bir kez: Grafana'nın yönetici parolası (secrets/dev/grafana_admin_password, 0600)
make metrics-up      # Prometheus http://127.0.0.1:9090, Grafana http://127.0.0.1:3003
make dev             # ya da make e2e / make demo: servisler çalıştıkça panolar dolar
make metrics-down    # durdurur; Prometheus'un verisi (Docker birimi) kalır
```

- İkisi de Docker'da (`metrics` profili), yalnızca `127.0.0.1`'de dinler. Prometheus servislerin `/metrics`'ini 5 s'de bir
  okur ve `METRICS_RETENTION_DAYS` (varsayılan 7) gün tutar. Hedef listesi ayardaki `*_METRICS_PORT`'lardan üretilir
  (`data/metrics/targets.json`); bir port değişince `make metrics-up` yeniden çalıştırılır.
- **Gizlilik bedeli:** saklanan sayaçlar (`ballots_received_total`) ile veritabanındaki varış sırası (`ballots.seq`) birlikte, her oyun geldiği
  anı ~5 saniyelik aralıkla verir. Ölçüm ve deneme içindir; gerçek bir seçimde kapalı kalmalıdır ([`SECURITY.md`](SECURITY.md), L3).
- Grafana'da panolara bakmak oturum açmayı gerektirmez; değiştirmek `admin` kullanıcısını ve parola dosyasını ister.
  Değişiklikler kalıcı değildir: kalıcı olanlar `deploy/grafana/dashboards/*.json` dosyalarıdır.
- Panolar: **Oylama canlı** (açılış sayfası: alınan taahhüt ve oylar, kararlar, ret nedenleri, kuyruk), **Birleştirme ve sayım**
  (grup ve birleştirme süreleri, bellek, BabyBear⁸ sayımının doğrulaması), **Zincir ve Arweave maliyeti** (gas, wei, dahil edilme süresi, yüklenen bayt ve kredi, cüzdan bakiyeleri),
  **Servis sağlığı** (hedeflerin durumu, HTTP istekleri, bellek, aktarıcı ve ağ geçidi retleri).
- Hedeflerin her biri bir `component` etiketi taşır (süreç adı: `voting-server`, `aggregator`, …). Servis çalışmıyorsa hedefi
  `up = 0` görünür; bu bir hata değildir.
- Docker Desktop'ta (sanal makine) ağ ayarı farklıdır, `scripts/dev` bunu kendisi seçer (karar kaydı, "Prometheus ve Grafana").
- **Kısa koşularda boş paneller:** bir seri ilk gözlemde oluşur. Etiketli bir histogram ya da sayaç, iki toplama arasında
  (5 s) bitip son değeriyle ilk kez görünürse `rate`/`increase` 0 olur; o yüzden yüzdelik ve ortalama panelleri boş kalır.
  Saatlerce süren bir oylamada etkisi yoktur. Hiç gerçekleşmeyen olayların (yeniden deneme, geri dönen işlem, ret) panelleri
  de boştur.

## Deney raporları

Bir koşunun ölçümleri, bir insanın ve bir programın okuyacağı biçimde (task.md 7.3). Ölçümler sahte seçmenlerle yapılır;
sistem gerçek seçmenler içindir.

```sh
make bench                      # 64 sahte seçmen (VOTERS=N), BabyBear⁴ (PROFILE=babybear8), makinede, Docker dışında
make bench-heavy                # 1.024 sahte seçmen, servisler AVX-512 derlemesiyle (BENCH_CPU=x86-64-v3: AVX-512'siz işlemci)
make report                     # son koşunun (RUN=klasör) raporu yeniden; aynı klasör aynı dosyaları verir
make report-paper               # reports/ altındaki deneylerin Markdown tabloları, yan yana (data/report-paper.md)
```

- `make bench` ve `make bench-heavy` `make e2e`'nin düzeneğidir (aktarıcı, Anvil, ArLocal, servisler makinede, sürüm
  derlemesi): iki aday, her enjeksiyondan %1 (Faz 8 ve 11b'nin 1.024 oyluk koşularıyla aynı); `ARGS` devtool seçeneği ekler.
  Konteyner içinde çalışmaz. Oylamadan sonra servisler durur ve bağımsız doğrulayıcı (yeniden sayım dahil) yalnızca Anvil ve
  ArLocal'dan okur; çıktısı rapora girer.
- Rapor `reports/<gün>-<eth>-<arweave>-<N>oy-<bb4|bb8>/` altına yazılır (gün koşunun başladığı gün, UTC; `BENCH_OUT`/`OUT` başka
  klasör). Klasörde başka bir oylamanın raporu varsa üzerine yazılmaz.
- Yalnızca kararların süresi ölçülecekse `ARGS=--voting-only`: koşu bütün oylar karara bağlanınca durur. Sayım, yayın, bağımsız
  doğrulama ve `reports/` altında rapor yoktur; süreler `data/e2e/run/`'dadır. Yalnızca Anvil ve ArLocal'da çalışır.
- GitHub'da `heavy.yml` 64 ve 256 seçmeni iki profilde koşar (elle ve haftalık, yalnızca `main`); raporlar artifact'tir.
- turbo-dev'de ölçüm (yalnızca proje sahibi, `.env` ile): `make e2e-turbo-dev VOTERS=1024 PAID=1 PROFILE=babybear8`. Aynı
  ayarlarla oylama; öğeler turbo-dev'e yüklenir, bağımsız doğrulayıcı turbo-dev ağ geçidinden (`ar-io.dev`) okur (öğeleri
  bulana dek dakikada bir, en çok on kez dener). `PAID=1` ücretli yüklemeye izin verir: onay sorusundan önce tahmini bayt, kredi
  ve devnet SOL gösterilir; yazıcı tahminin 1,5 katında durur ve betik devam edip etmeyeceğini sorar. Kredi
  `make turbo-dev-topup SOL=X` ile alınır (Faz 14, "turbo-dev'de kredi alma ve harcama sınırı").
- Arweave ana ağında tek ölçüm (yalnızca proje sahibi; **kalıcı**): `make e2e-arweave-mainnet`, 64 sahte seçmen, BabyBear⁴, sonuç Sepolia'da. Adımlar
  [`mainnet-runbook.md`](mainnet-runbook.md), "Arweave ana ağı koşusu".
- Sepolia'da ölçüm (yalnızca proje sahibi, `ETH_PROFILE=sepolia`): `make e2e-sepolia VOTERS=64 NULLIFIERS=batch` (ya da `slots`;
  `TURBO=1` ile öğeler turbo-dev'de). Önce tahmin ve cüzdan gösterilir. Yalnızca tahmin: `make estimate-sepolia` (Faz 14,
  "Sepolia harcama sınırı").
  Süreler karşılaştırılacaksa her yeni terminalde önce `export RUSTFLAGS="-C target-cpu=x86-64-v4"` (AVX-512'siz işlemcide
  `x86-64-v3`): ayarsız derleme ispatı ~6 kat yavaşlatır. Aynı gün aynı boyda ikinci koşu için `BENCH_OUT=reports/<ad>` verilir;
  başka bir oylamanın raporunun üzerine yazılmaz, koşu rapor adımında hata verir.

| Dosya | İçerik | Birim |
|---|---|---|
| `run.json` | Commit (ve kaydedilmemiş değişiklik), cihaz modeli (üretici + model; CI'da runner türü), işlemci modeli, mantıksal çekirdek, RAM, işletim sistemi ve çekirdek sürümü, AVX2/AVX-512 (işlemcide ve derlemede), konteyner içinde mi, Postgres'in yeri (Docker Engine ya da Docker Desktop'ın sanal makinesi; çekirdek ve bellek), işçinin eşzamanlılığı ve Postgres'in kendisinden okunan ayarları (boyutlar, `max_connections`, dayanıklılık), profiller, ağaç derinliği, grup boyutu, seçmen ve aday sayısı, enjeksiyon payları, seed (her zaman `null`, aşağıda), makinenin bellek kullanımı (başta ve en çok) | GiB, bayt |
| `summary.json` | devtool'un özeti: aşamalar, aşama başına yüzdelikler, boyutlar, ret kodları, sayımlar, son denetimler | ms, s, bayt |
| `timings.csv` | Ham süreler: `(aşama, ms)`; sıralı, olayların sırası kalmaz. Git'te `raw.tar.gz` içinde | ms |
| `spending.json` | Oylamanın veritabanındaki harcama kaydı (işlem başına gas, etkin gas fiyatı, ücret; öğe türüne göre bayt ve Turbo kredisi), kullanılan USD kurları ve ana ağ fiyatları (SOL kuru, 1 SOL'un winc'i, Ethereum ana ağının gas fiyatı) | wei, winc, bayt |
| `verifier.txt` | Bağımsız doğrulayıcının çıktısı (`make bench` ve turbo-dev ölçümü); yerel düğüm adresleri silinmiş | s |
| `stages.csv` | Aşama başına n, p50, p90, p95, p99, en kötü, ortalama (`timings.csv`'den) | ms |
| `worker_steps.csv` | Doğrulama işçisinin iş türü ve adım başına iş sayısı ve toplam süresi (koşunun sonunda `job_phase_seconds`'tan) | adet, s |
| `phases.csv` | Koşunun aşamaları: başlangıç ve süre | s |
| `tally.csv`, `refusals.csv`, `injections.csv`, `sizes.csv` | Beklenen ve ispatlanan sayım; ret kodları; enjeksiyonlar; ispat, paket ve Arweave boyutları, gönderilen ve sayılan oyların toplam boyutu (`ballots_sent`, `ballots_sent_bytes`, `ballots_counted_bytes`) | adet, bayt |
| `transactions.csv` | İşlem başına tür, gas, etkin gas fiyatı, ücret (wei, tam ETH), USD | gas, wei, ETH, USD |
| `spending_items.csv` | Ethereum harcaması kaleme göre (sonuç paketi, kayıt, N_e listesi): işlem, gas, ücret, ortalama dahil edilme süresi (gönderimden makbuza) | gas, wei, s |
| `uploads.csv` | Öğe türü başına öğe, yüklenen, maliyeti kayıtsız, bayt, winc, kredi, USD | bayt, winc, USD |
| `costs.csv` | Toplam ve sayılan oy başına: ETH, Turbo kredisi, USD; kredinin SOL karşılığı, gas'ın ana ağ gas fiyatıyla ETH ve USD karşılığı (tahmin) | ETH, kredi, SOL, USD |
| `rates.csv` | Kullanılan kurlar: canlı (okunma zamanı) ya da yerel değer (tarihi) | USD |
| `mainnet_prices.csv` | Ana ağ fiyatları: SOL kuru, 1 SOL'un winc'i, Ethereum ana ağının gas fiyatı; canlı ya da yerel değer | USD, winc, wei |
| `summary.md` | İnsan için özet: yukarıdakilerin tabloları, kurlar, doğrulayıcının sonucu | — |
| `charts/*.svg` | Her grafik ayrı dosya (S12.1; PNG yok): sayım, aşamalar, aşama başına histogram (p50, p90), gas ve yüklenen bayt türüne göre | — |
| `report.html` | Tek dosya (betik ve dış istek yok), her grafiğin tablosuyla | — |

- **Ham dosyalar git'te arşivdedir:** `timings.csv` ve ölçüm araçlarının örnekleri (`metrics.txt`, `cpu.txt`, `vmstat.txt`, `waits.txt`,
  `wal.txt`, `rtt.txt`, `heat.txt`) her rapor klasörünün `raw.tar.gz`'sindedir; açık hâllerini git yok sayar. Yeni rapor commit edilmeden
  önce `make reports-pack` (arşivi yazar, geri okuyup dosyalarla karşılaştırır, hiçbir dosyayı silmez); yeniden hesaplamak için
  `make reports-unpack`. gitleaks arşivin içine kendiliğinden bakmaz: `gitleaks dir reports/<klasör> --max-archive-depth 1`.
- **Tekrar üretilebilirlik:** raporun her dosyası koşu klasöründeki girdilerin (`summary.json`, `timings.csv`, `run.json`,
  `spending.json`, `verifier.txt`) işlevidir; aynı klasörden iki kez üretilen rapor bayt bayt aynıdır ve yalnızca süreleri
  farklı iki girdinin süre dışı tabloları aynıdır (ikisi de testli). Aynı deneyin yeniden koşusunda ise yarışa bağlı
  sayılar da oynar: aynı anda gönderilen iki oydan hangisinin sayıldığı, ispat baytlarına bağlı boyutlar ve gas.
- **Seed yok:** seçmen sırları, oylama kimliği ve bekleme süreleri işletim sisteminin rastgele kaynağından gelir (gerçek
  cihazdaki gibi; seed'li bir üreteç sırları tahmin edilebilir yapardı). Kimin hangi enjeksiyonu taşıdığı ve kime oy verdiği
  seçeneklerden belirlenir (en büyük kalan, sırayla dağıtım); seed'in sabitleyeceği başka bir şey yok.
- **Karar süresi:** cihazın gönderiyi yolladığı andan kararı aldığı ana kadar, iki durum sorgusu arasındaki bekleyiş dahil. devtool'un
  kendi istek sırası (aynı anda en çok 32 istek; bu makinenin sınırıdır, seçmenin değil) düşülür ve ayrı bir ölçümdür
  (`request_wait`). Faz 14'ten önceki koşularda saat sıraya girerken başlıyordu, sıra beklemesi sürenin içindeydi; rapor ve
  `make report-paper` hangi saatin kullanıldığını yazar.
- **Bellek:** `run.json`'daki bellek makinenin tamamınındır (`MemTotal − MemAvailable`, saniyede bir örnek): servisler, Postgres,
  ArLocal ve diğer süreçler dahil. devtool'un kendi tepe belleği `summary.json`'da.
- **Boyutlar:** raporun tablolarında ondalık birimler (1 kB = 1.000 B, 1 MB = 10⁶ B, 1 GB = 10⁹ B); tam baytlar CSV'lerde. Bellek
  (RAM, Postgres'in sanal makinesi) işletim sisteminin verdiği gibi ikili birimde, GiB.
- **Oyların kapladığı alan:** her oy Arweave öğesi olarak (`BallotProofItem`: ispat, oylama, N_e, oy) sayılır: gönderilen bütün oylar
  (reddedilenler dahil) ve sayılan oylar ayrı; yanında Arweave'e yüklenen toplam (bütün öğe türleri).
- **Harcama:** Anvil'in gas fiyatı yapaydır, ArLocal ücret almaz; yerel koşuların tutarları harcamanın biçimidir. Sepolia ETH'si ve
  turbo-dev kredisi gerçek para değildir; USD karşılıkları ana ağ kuruyla hesaplanan tahminlerdir ve öyle etiketlenir. USD kuru
  `PRICE_FEED`'e göre canlı ya da yerel değerdir (CI ve `make e2e`'de `off`: dışarıya istek yok); kullanılan kur rapora yazılır.
- **Ana ağdaki karşılık (tahmin):** test ağındaki (Anvil, Sepolia) koşunun gas'ı, Ethereum ana ağının koşu günündeki gas fiyatıyla
  (`eth_gasPrice`, anahtarsız herkese açık RPC `ethereum-rpc.publicnode.com`; `eth_chainId` 1 değilse kullanılmaz); turbo-dev'de
  harcanan kredinin SOL karşılığı (Turbo'nun SOL fiyatı, `payment.ardrive.io`) ve USD'si (SOL kuru, Coinbase). Okunamazsa ya da
  `PRICE_FEED=off`'ta yerel değerler (2026-12-22): 0,1 gwei, 1 SOL = 18,74 kredi, 1 SOL = 57,38 USD. Değerler `spending.json`'a
  yazılır: aynı klasör aynı raporu verir.
- **Gizlilik:** koşu, bütün açık dosyaları yazmadan önce sahte seçmenlerin değerleri (s, K, N_e, C_e, kimlik, parola), loopback
  adresi, deponun yolu, makinenin adı (hostname), kullanıcı adı ve ev dizini için tarar. Makinenin adı yalnızca cihaz modelinin bir
  kelimesiyse (ör. "ThinkPad" adlı bir ThinkPad) modelin içinde kalabilir. Cihazdan yalnızca model, işlemci, RAM ve işletim sistemi
  okunur; seri numarası, UUID, IP/MAC adresi okunmaz. Seçmen sırları (`voters.json`) koşu klasöründe kalır, rapora girmez.

## Faz 2 ölçümleri — tanımlar

| Metrik | Birim | Tanım | Nasıl ölçülür |
|---|---|---|---|
| İzin ispatı süresi (1. ispat) | ms, medyan | `prove_permit`: uygunluk ağacı yolundan `C_e` ispatı; tek iş parçacığı (yerel ve WASM) | `voter_metrics`, `crates/wasm/bench.mjs` |
| Oy ispatı süresi (2. ispat) | ms, medyan | `prove_ballot`: oylama ağacı yolu, `N_e`, oy | aynı |
| İspat doğrulama süresi | ms, medyan | `verify_permit` / `verify_ballot` (sunucudaki doğrulama işçisinin işi) | aynı |
| İspat boyutu | bayt | postcard ile kodlanmış ispat (hiding FRI, 38 sorgu) | aynı |
| WASM paket boyutu | bayt | `zk_pqc_voting_wasm_bg.wasm` (release); ayrıca `gzip -9` | `make wasm-pkg` |
| Grup ispatı süresi | s | bir grubun (en çok 32 oy) özyinelemeli ispatı: devre kurulumu + ispat | `aggregation_metrics` |
| Birleştirme süresi | s | iki grup ispatını birleştiren ispat (kurulum + ispat + doğrulama) | aynı |
| Grup / birleşik ispat boyutu | bayt | postcard ile kodlanmış toplama ispatı (hiding değil, 40 sorgu) | aynı |
| Toplayıcı tepe belleği | MiB | sürecin tepe RSS'i (`VmHWM`), bir grup aynı anda | aynı |
| Doğrulayıcı süresi | s | grup anahtarını devreden türetme + grup ispatları + birleştirme ağacı | aynı, `verifier-cli` |

Komutlar: `cargo run --release -p zk-pqc-voting-circuits --no-default-features --example voter_metrics`,
`cargo run --release -p zk-pqc-voting-circuits --example aggregation_metrics [oy] [grup derinliği]`.
WASM: `make wasm-test` sonra `node crates/wasm/bench.mjs`; tarayıcıda (Chromium ve Firefox, `simd128` açık ve kapalı)
`make browser-measure`. AVX2 değerleri `RUSTFLAGS="-C target-cpu=x86-64-v3"` ile (CI'daki `e2e.yml` ile aynı).

## Faz 2 ölçümleri — değerler (2026-12-12)

Makine: Intel Core i7-1165G7 (4 çekirdek / 8 iş parçacığı), 30 GB RAM, Linux; Rust 1.100.1, Node 24.21.0.
Tek makine, tek süreç; 21 tekrarın medyanı (WASM: 11).

### Seçmen ispatları

| İspat | Ağaç derinliği | Seçenek | Genel x86-64 (ms) | AVX2 (ms) | WASM, Node (ms) | Doğrulama, AVX2 (ms) | Boyut (bayt) |
|---|---|---|---|---|---|---|---|
| İzin | 10 | – | 375 | 93 | – | 4,5 | 121 101 – 122 317 |
| İzin | 16 | – | 398 | 86 | – | 4,4 | 122 557 – 123 005 |
| Oy | 10 | 4 | 438 | 81 | – | 4,4 | 121 877 – 122 037 |
| Oy | 10 | 256 | 422 | 80 | – | 4,3 | 120 949 – 121 685 |
| İzin (WASM) | 3 | – | – | – | 431 | 6,3 (WASM) | 121 157 |
| Oy (WASM) | 3 | 4 | – | – | 418 | 6,4 (WASM) | 121 005 |

- İspat boyutu hiding tuzları nedeniyle her ispatta birkaç yüz bayt değişir; tablo gözlenen aralığı verir.
- Satır programının iz yüksekliği sabit (256 satır): ağaç derinliği ve seçenek sayısı süreyi belirgin
  değiştirmez. WASM ölçümü fikstürün küçük ağacıyla (derinlik 3) alındı; aynı nedenle derinlik 10'da da
  benzer olması beklenir. Tarayıcıdaki süreler: Faz 9 ölçümleri.
- WASM paketi: 2 186 996 bayt, `gzip -9` ile 337 516 bayt (tek iş parçacığı, `simd128` yok).

**Çok iş parçacıklı ispat açıldıktan sonra (Faz 8, 2026-12-16; AVX2, 11 tekrarın medyanı).** Aynı derleme,
`RAYON_NUM_THREADS=1` ve varsayılan (8 iş parçacığı); üstteki tablonun AVX2 değerleri başka bir gün alındı.

| İspat | Ağaç derinliği | Seçenek | İspat, tek / çok (ms) | Doğrulama, tek / çok (ms) |
|---|---|---|---|---|
| İzin | 10 | – | 67,9 / 33,2 | 3,6 / 5,3 |
| İzin | 16 | – | 71,4 / 35,0 | 3,8 / 6,0 |
| Oy | 10 | 4 | 67,2 / 37,5 | 3,5 / 6,0 |
| Oy | 10 | 256 | 64,6 / 38,4 | 3,6 / 6,1 |

- İspat ~1,7–2 kat hızlanır; doğrulama ise yavaşlar (iş birkaç ms olduğundan bölüştürmenin yükü kazancı aşar).
  Seçmenin tarayıcısı etkilenmez: WASM tek iş parçacıklıdır.

### Birleştirme (AVX2; 64 oy, ağaç derinliği 10, 3 seçenek, 32'lik iki grup, birleştirilmiş)

| Ölçüm | Değer |
|---|---|
| Grup devresi ve anahtarı kurulumu (bir kez) | 15,3 s |
| Grup ispatı (32 oy) | 53,5 s ve 51,3 s |
| Birleştirme (kurulum 1,8 s + ispat 8,7 s + doğrulama 0,01 s) | 10,5 s |
| Toplayıcı toplamı | 131,0 s |
| Grup ispatı boyutu | 428 950 bayt |
| Birleşik ispat boyutu | 361 446 bayt |
| Toplayıcı tepe belleği (bir grup aynı anda) | 9 340 MiB |
| Doğrulayıcı: grup anahtarını devreden türetme | 13,0 s |
| Doğrulayıcı: iki grup ispatı ve zincir | 0,02 s |
| Doğrulayıcı: birleştirme anahtarlarını kurma ve ağacı doğrulama | 1,8 s |

- Tepe bellek kaynaktaki ölçümle uyumlu (32'lik grup, derinlik 10: 8,95 GB); `election.rs`'deki bütçe
  tablosu (`GROUP_RAM_GB`) bu değeri kullanır. Daha küçük gruplar bellek bütçesine göre seçilir.
- Doğrulayıcının süresinin çoğu grup anahtarını devreden kendisinin türetmesidir (toplayıcıya güvenmemek
  için); ispatları doğrulamak milisaniyeler sürer.
- Uçtan uca koşuların süreleri ve maliyetleri aşağıda: "Faz 12 ölçümleri" (yerel), "Faz 14 ölçümleri" (Sepolia ve turbo-dev).
- Bu bölümün yerel değerleri tek iş parçacıklıdır: Plonky3'ün çok iş parçacıklı çalışması Faz 8'de açıldı
  (aşağıda "Faz 8 ölçümleri").

## Faz 6 ölçümleri — OHTTP aktarıcı, tek makine (2026-12-12)

Tek makineden otomatik mock oylamanın aktarıcı tarafındaki maliyeti (docs/decisions.md, "Faz 6"). Her
seçmen bir cihazın beş isteğini gönderir: izin, taahhüt, taahhüt durumu, oy, oy durumu. İspatlar ölçülen
boyutta yer tutuculardır (~122 KB, JSON içinde base64). İstekler dolgulanıp şifrelenir ve gerçek aktarıcı
ile ağ geçidinden geçer. Hedefler hemen yanıt veren saplamalardır: ölçülen yalnızca OHTTP yolunun
maliyetidir, ispat üretimi ve doğrulaması değil. Bütün seçmenler 127.0.0.1'den gelir; aktarıcının dev
muafiyeti (`RELAY_RATE_EXEMPT_ADDRS`) açıktır.

`cargo run --release -p zk-pqc-voting-relay-mock --example relay_load -- 1024 <eşzamanlılık>`; Intel Core
i7-1165G7 (4 çekirdek, 8 iş parçacığı), 32 GB RAM; aktarıcı, ağ geçidi, saplamalar ve cihazlar tek süreçte.

| Eşzamanlı seçmen | 1.024 seçmen, 5.120 istek | İstek/s | Hata | Tepe bellek (tüm süreç) |
|---|---|---|---|---|
| 1 | 14,4 s | 356 | 0 | 23 MiB |
| 16 | 4,6 s | 1.115 | 0 | 73 MiB |
| 64 | 3,9 s | 1.317 | 0 | 207 MiB |

- Tel üzerindeki boyutlar sabittir: istek 328.823 B (X-Wing), yanıt 16.432 B.
- Muafiyet olmadan (üretim ayarı: adres başına 20 anlık, dakikada 60) tek adresten 16 seçmenin 80
  isteğinden 19'u geçti, 61'i 429 aldı. Tek makinede mock oylama yalnızca dev muafiyetiyle çalışır.
- Sonuç: 1.024 seçmenlik bir oylamada OHTTP yolunun toplam maliyeti saniyeler düzeyindedir. Darboğaz
  cihaz başına ispat üretimi ve sunucudaki doğrulamadır (Faz 2 ölçümleri); gerçek ispatlarla mock oylama
  Faz 8'de devtool ile ölçülür.
- Küçük sürüm (64 seçmen, 8 eşzamanlı) `services/relay-mock/tests/relay.rs`'de her testte çalışır.

## Faz 7 ölçümleri — Ethereum'a yazım gas'ı, iki kural setinde (2026-12-12)

Bir oylamanın zincire yazdıkları: sonuç paketi (SSTORE2 parçaları + `ProofRegistry` kaydı) ve N_e listesi
(`NullifierRegistry`). Ölçüm yerel Anvil'lerde yapılır (Anvil 1.10.1, blok gas sınırı 60 M); para
harcanmaz, ağa çıkılmaz. Paketteki ispat baytları Faz 2'de ölçülen boyuttadır (birleşik ispat 361.446 B,
tek grup ispatı 428.950 B) ve rastgeledir: gas yalnızca bayt sayısına ve sıfır olmayan baytlara bağlıdır.
N_e sayısı ölçüm için seçilen oylama boyutlarıdır (64 ve 1.024); ölçümler sahte seçmenlerle yapılır, sistem
gerçek seçmenler içindir.

`cd contracts && forge build`, sonra `cargo run -p zk-pqc-voting-chain --example chain_gas`.

### Neden iki sütun: Ethereum'un fiyatlandırma değişikliği

Ethereum'un gas fiyatları bir sonraki büyük güncellemede (Glamsterdam; yürütme katmanı adı Amsterdam)
değişiyor. Sepolia test ağı bu kurallara **6 Ekim 2026'da** geçti; ana ağ için ayarlanan
tarih 26 Ocak 2027 14:40 UTC'dir ([consensus-specs, `mainnet.yaml`](https://github.com/ethereum/consensus-specs/blob/master/configs/mainnet.yaml),
dönem 505.600; 2026-12-23'te okundu, ertelenebilir). Bu yüzden aynı yazım iki ağda çok farklı gas tutar:

| | Osaka (ana ağ bugün) | Amsterdam (Sepolia, 2026-10-06'dan beri) |
|---|---|---|
| Sözleşme kodu yazma (code deposit), bayt başına | 200 gas | 1.530 gas (EIP-8037) |
| Yeni depolama yuvası (SSTORE 0 → ≠0) | 20.000 gas | 97.920 gas "durum gas'ı" (EIP-8037) |
| Yeni hesap / CREATE | 25.000 / 32.000 gas | 183.600 gas (EIP-8037) |
| İşlem başına gas tavanı (EIP-7825) | 2^24 = 16.777.216, hepsine | yalnızca yürütme gas'ına; durum gas'ı ayrı sayılır |
| En büyük sözleşme kodu | 24.576 B | 65.536 B (EIP-7954) |

- **EIP-8037** yeni durum (state) oluşturmayı, durum baytı başına sabit bir maliyetle (CPSB = 1.530 gas;
  yılda 120 GiB durum büyümesi hedefi, 150 M referans blok sınırı) yeniden fiyatlar. Bu "durum gas'ı"
  (state gas) ayrı ölçülür; EIP-7825'in 2^24 tavanı yalnızca yürütme gas'ına uygulanır, işlemin toplam
  gas sınırı 2^32 − 1'e kadar çıkabilir.
- **EIP-8038** durum erişimini (ör. depolama yazımı 2.800 → 10.000) pahalılaştırır; ikisi de meta
  **EIP-8007**'nin (Glamsterdam gas yeniden fiyatlandırmaları) parçasıdır.
- Kaynaklar: [EIP-8037](https://eips.ethereum.org/EIPS/eip-8037),
  [EIP-8007](https://eips.ethereum.org/EIPS/eip-8007), [EIP-7954](https://eips.ethereum.org/EIPS/eip-7954),
  [EIP-7825](https://eips.ethereum.org/EIPS/eip-7825),
  [ethereum.org: Glamsterdam](https://ethereum.org/roadmap/glamsterdam/) (2026-12-12'de okundu).

SSTORE2 veriyi sözleşme kodu olarak sakladığı için en çok etkilenen yazımdır: Amsterdam'da paket ~7,1 kat
gas tutar. Parça boyutu iki kuralda da 24.575 B'dır (24 KiB kod sınırı eksi SSTORE2'nin STOP baytı); işlem
başına Osaka'da iki parça (tavan 2^24), Amsterdam'da bir parça (tek parça ~38,2 M gas, blok sınırı 60 M)
gider.

### Değerler

| Ne | Osaka: işlem | Osaka: gas | Amsterdam: işlem | Amsterdam: gas | Oran |
|---|---:|---:|---:|---:|---:|
| Paket, birleşik ispat (2 grup; 364.876 B, 15 parça) | 9 | 80.241.218 | 16 | 569.794.403 | 7,1× |
| Paket, tek grup ispatı (432.380 B, 18 parça) | 10 | 95.068.501 | 19 | 675.198.609 | 7,1× |
| Paket, 1.024 oyun birleşik ispatı (32 grup; 369.772 B, 16 parça; Faz 8) | 9 | 81.363.065 | 17 | 577.698.914 | 7,1× |
| 64 N_e, toplu (batch; varsayılan) | 2 | 219.127 | 2 | 478.387 | 2,2× |
| 64 N_e, tek tek yuva (slots) | 2 | 1.633.310 | 2 | 7.525.750 | 4,6× |
| 64 N_e, yalnızca olay (denetimsiz alt sınır) | 1 | 105.260 | 1 | 154.520 | 1,5× |
| 1.024 N_e, toplu (batch; varsayılan) | 2 | 1.690.099 | 2 | 2.151.637 | 1,3× |
| 1.024 N_e, tek tek yuva (slots) | 5 | 24.425.924 | 5 | 114.864.004 | 4,7× |
| 1.024 N_e, yalnızca olay (denetimsiz alt sınır) | 1 | 1.334.030 | 1 | 2.120.600 | 1,6× |

- **1.024 oylu bir oylamanın toplamı** (Faz 8'de ölçülen 1.024 oyluk birleşik ispat + 1.024 N_e, toplu):
  Osaka'da ~83,1 M gas (1 gwei'de ≈ 0,083 ETH), Amsterdam'da ~579,9 M gas (1 gwei'de ≈ 0,580 ETH).
  Maliyetin ~%98'i (Amsterdam'da %99,6'sı) pakettir. Birleşik ispat oy sayısıyla neredeyse büyümez
  (64 oyda 361.446 B, 1.024 oyda 366.342 B): paket 4.896 B ve bir parça büyür, gas %1,4 artar.
  Satırlar `chain_gas -- "<ad>=<bayt>"` ile ölçülür.
- En büyük tek işlem: paket Osaka'da 10,7 M gas (2^24'ün altında), Amsterdam'da 38,2 M gas (blok
  sınırının altında; tavana yalnızca yürütme kısmı sayılır).
- İşlemler gas tahmininin %20 fazlasıyla gönderilir; bütçe denetimi de bu payla yapılır
  (docs/decisions.md, "Faz 7").
- 1.024 N_e'de toplu mod, yalnızca olaya göre Osaka'da %27, Amsterdam'da %1,5 pahalıdır (64 N_e'de
  kapanış işleminin sabit maliyeti yüzünden 2–3 kat); karşılığında sıra denetimi, sayı ve SHA-256 zinciri
  zincirde kalır. Tek tek yuva 1.024 N_e'de toplu moddan Osaka'da 14, Amsterdam'da 53 kat pahalıdır.
- Sepolia'nın canlı durumu üzerindeki tahmin aşağıda, "Faz 14 tahminleri"; gerçek koşular "Faz 14 ölçümleri — Sepolia ve turbo-dev'de 64 seçmen".

## Faz 8 ölçümleri — 1.024 oyluk birleştirme ve sahte seçmenlerle uçtan uca oylama (2026-12-14 ve 16)

Ölçümler sahte seçmenlerle tek makinede yapılır; sistem gerçek seçmenler içindir. Makine: i7-1165G7
(4 çekirdek / 8 iş parçacığı), 31 GB bellek, AVX2 derlemesi (`-C target-cpu=x86-64-v3`).

### Birleştirme (1.024 oy, ağaç derinliği 10, 3 seçenek, 32'lik 32 grup, 5 düzey birleştirme)

`cargo run --release -p zk-pqc-voting-circuits --example aggregation_metrics 1024 5`. Faz 8'de Plonky3'ün
çok iş parçacıklı çalışması (`p3-maybe-rayon` `parallel`) açıldı (docs/decisions.md, "Çok iş parçacıklı
ispat"); iki sütun aynı makinede öncesi ve sonrasıdır.

| Ölçüm | Tek iş parçacığı | Çok iş parçacığı |
|---|---|---|
| 1.024 oy ispatı (ayrı ispatlar yan yana) | 87,1 s | 39,4 s |
| Grup devresi ve anahtarı kurulumu (bir kez) | 16,6 s | 7,9 s |
| Grup ispatı (32 oy; bir grup aynı anda) | ort. 60,6 s (52,6–65,5) | ort. 22,4 s (20,6–26,4) |
| 32 grubun toplamı | 1.938,8 s | 715,9 s |
| Birleştirme (31 ispat, 5 düzey) | 349,2 s (ispat başına 10,4–12,2 s) | 132,4 s (4,0–4,4 s) |
| **Toplayıcı toplamı** | **2.309,0 s (38,5 dk)** | **860,4 s (14,3 dk)** |
| Grup ispatı boyutu | 424.374 B | 429.814 B |
| Birleşik ispat boyutu | 366.342 B | 361.094 B |
| Toplayıcı tepe belleği | 9.650 MiB | 9.957 MiB |
| Doğrulayıcı: grup anahtarı / 32 grup ispatı / birleştirme ağacı | 15,4 / 0,44 / 10,7 s | 7,7 / 0,47 / 6,0 s |

- 64 oy (iki grup), aynı karşılaştırma: grup ispatı 53,5 ve 51,3 s → 24,1 ve 22,9 s; toplam 131,0 → 60,4 s;
  tepe bellek 9.340 → 9.463 MiB. Makine 4 çekirdek / 8 iş parçacığı olduğundan kazanç ~2–2,7 kattır.
- Birleşik ispatın boyutu oy sayısıyla neredeyse değişmez (64 oyda 359–361 KB, 1.024 oyda 361–366 KB);
  koşudan koşuya birkaç KB oynar (FRI açılışları transkripte bağlı). Zincire yazılan paket 1.024 oyda
  ~370 KB'tır (gas: yukarıdaki Faz 7 tablosu).
- Grup başına ~9,5–10 GB gerektiği için bu makinede (31 GB) gruplar sırayla ispatlanır; süre grup sayısıyla
  doğrusal büyür.

### Sahte seçmenlerle uçtan uca oylama (`make e2e`, aktarıcı üzerinden, Anvil + ArLocal)

İlk üç sütun tek iş parçacıklı ispatla (çok iş parçacıklı açılmadan önce), 1.024 seçmen çok iş parçacıklı
ispatla ölçüldü; son sütun bu yüzden diğerleriyle doğrudan karşılaştırılmaz. Raporlar:
[`reports/2026-12-16-devtool-1024-oy/`](../reports/2026-12-16-devtool-1024-oy/report.html) (1.024 seçmen),
[`reports/2026-12-14-devtool-64-oy/`](../reports/2026-12-14-devtool-64-oy/report.html) (muafiyetlerle) ve
[`reports/2026-12-14-devtool-64-oy-kayit-sinirli/`](../reports/2026-12-14-devtool-64-oy-kayit-sinirli/report.html)
(e-Devlet kaydı adres sınırıyla).

| Ölçüm | 8 seçmen | 64 seçmen, kayıt sınırlı | 64 seçmen, muafiyetli | 1.024 seçmen, muafiyetli |
|---|---:|---:|---:|---:|
| Toplam süre | 145 s | 511 s | 361 s | 2.980 s (49,7 dk) |
| e-Devlet kaydı (bütün seçmenler) | 0,2 s | 152 s | 0,8 s | 10,6 s |
| Kayıt süresi p50 / en çok | 114 / 118 ms | 3,5 / 151,6 s | 283 / 354 ms | 325 / 431 ms |
| İzin + taahhüt (bütün seçmenler) | 0,3 s | 1,9 s | 1,8 s | 52,6 s |
| Oylar (bütün seçmenler) | 1,2 s | 1,6 s | 1,7 s | 50,4 s |
| Aktarıcı üzerinden istek p50 / p90 | – | 258 / 783 ms | 264 / 511 ms | 154 / 238 ms |
| Taahhüt kararı p50 / p90 | – | 682 / 910 ms | 452 / 580 ms | 183 / 251 ms |
| Oy kararı p50 / p90 | – | 472 / 566 ms | 323 / 389 ms | 181 / 267 ms |
| İzin ispatı / oy ispatı p50 (8 eşzamanlı) | – | 151 / 165 ms | 160 / 163 ms | 405 / 371 ms |
| Zincir: işlem / gas | 11 / ~80,9 M | 11 / 79,9 M | 11 / 80,9 M | 11 / 80,0 M |
| Arweave (ArLocal): öğe / bayt | 12 / ~1,25 MB | 68 / 8,2 MB | 68 / 8,2 MB | 1.019 / 126,9 MB |
| devtool tepe belleği | ~0,5 GB | 2.423 MiB | 2.403 MiB | 2.519 MiB |

- **1.024 seçmen (2026-12-16):** 10 seçmenin taahhüdü bilerek imzasız gönderildiği için 1.014 oy sayıldı (338'er oy);
  10/10 son denetim geçti. Reddedilenler: 10 imzasız taahhüt, 20 geçersiz ispat (10 bozuk, 10 yanlış kök), 10 çift
  oy ve 10 eşzamanlı ikinci oy. Aynı anda gönderilen iki oydan birincisi 4, ikincisi 6 kez önce vardı. Kapanıştan
  yayına 2.805 s geçti: birleştirme 863,4 s, kalanı (~32 dk) neredeyse tümüyle ArLocal'a yükleme.
- Seçmen başına aktarıcıdan ~3 istek geçer (izin, taahhüt, oy; karar 1 s içinde geldiği için durum
  yoklaması gerekmedi): 64 seçmende 195 istek; izin + taahhüt ~73 istek/s.
- **Muafiyetsiz aktarıcı (hesap, koşulmadı):** IP başına anlık 20, dakikada 60 istekle tek makineden izin +
  taahhüt 64 seçmende ~108 s, 1.024 seçmende ~34 dk; oylar ~44 s ve ~17 dk sürer. devtool'un pencereleri
  (hazırlık ve oylama ~60 s) buna göre kısa olduğundan muafiyetsiz koşu yapılmaz (karar kaydı, 2026-12-14).
  Gerçek bir oylamanın pencereleri saatler ya da günlerdir ve seçmenler ayrı adreslerden gelir.
- **ArLocal yükleme hızı:** oy ispatı başına ~2 s (tek iş parçacıklı test düğümü). 1.024 seçmenli koşuda
  yalnızca yükleme ~32–33 dk sürer (2026-12-14 ve 16).

## Faz 9 ölçümleri — seçmenin tarayıcısı (2026-12-16)

Aynı makine (Intel Core i7-1165G7), Playwright'ın Chromium 160 ve Firefox 162'si, ekransız (headless). Adımlar
uygulamadaki gibi bir Web Worker'da, tek iş parçacığında çalışır; her değer 11 tekrarın medyanıdır. Komut:
`make browser-measure`. Ağaçlar fikstürün küçük ağaçlarıdır (ağaç derinliği ispat süresini belirgin değiştirmez, bkz.
Faz 2).

| Tarayıcı | `simd128` | İzin ispatı (ms) | Oy ispatı (ms) | Argon2id, 64 MiB, t=3 (ms) | WASM'ın yüklenmesi (ms) |
|---|---|---:|---:|---:|---:|
| Chromium 160 | kapalı | 636 | 716 | 220 | 40 |
| Chromium 160 | açık | 967 | 1.017 | 229 | 27 |
| Firefox 162 | kapalı | 750 | 675 | 256 | 99 |
| Firefox 162 | açık | 1.023 | 1.178 | 236 | 41 |

- **`simd128` ispatları iki tarayıcıda da 1,4–1,7 kat yavaşlatır;** uygulama `simd128` olmadan derlenir. Argon2id'de
  belirgin bir fark yoktur.
- PIN'in açılması (Argon2id) masaüstünde ~0,25 s sürer; maliyet düşürülmedi. Düşük güçlü cihazlarda ölçülmedi.
- WASM paketi: 4.046.957 bayt, `gzip -9` ile 867.370 bayt. Faz 2'deki paketten (2.186.996 bayt) büyüktür; OHTTP,
  ML-DSA doğrulaması, Argon2id, BIP-39 ve cihaz durumu eklendi.
- WASM yüklemesi her satırda tek ölçümdür, yalnızca büyüklük sırası verir.

## Faz 11b ölçümleri — iki ispat profili yan yana (2026-12-20)

BabyBear⁴ + birleştirme (varsayılan) ve BabyBear⁸ (birleştirmesiz) profillerinin seçmen ispatları, paketleri ve 1.024 oyun yeniden
sayımı ([`proof-profiles.md`](proof-profiles.md)). Makine: Intel Core i7-1165G7 (4 çekirdek / 8 iş parçacığı; AVX2, AVX-512 F/VL/BW/DQ/IFMA
ve SHA-NI var), 30 GB bellek, Linux; Rust 1.100.1, Node 24.21.0, Playwright'ın Chromium 160 ve Firefox 162'si (ekransız). Bütün
değerler **ölçümdür**; tahmin olanlar "tahmin" diye yazılır. Ham sonuçlar ve araçlar:
[`reports/2026-12-20-faz-11b-olcumler/`](../reports/2026-12-20-faz-11b-olcumler/).

Üç native derleme ayarı:

| Ad | Ayar | Nerede kullanılır |
|---|---|---|
| Genel | `RUSTFLAGS` yok (x86-64) | Yerel `make` hedefleri |
| AVX2 | `-C target-cpu=x86-64-v3` | CI (`heavy`, `e2e`) ve Faz 2–8 tabloları |
| AVX-512 | `-C target-cpu=x86-64-v4` | Bu bölümün 1.024 oyluk koşuları; Plonky3 `avx512f` ile BabyBear için ayrı kod kullanır |

### Seçmen ispatları, native

`reports/2026-12-20-faz-11b-olcumler/tools/native.sh 21`: her derlemede
`cargo run --release -p zk-pqc-voting-circuits --no-default-features --example bb8_metrics 21 <tür>`, her ispat türü ayrı süreçte
(tepe bellek o türün kendisinin olsun diye), `RAYON_NUM_THREADS=1` ve `8`. Ağaç derinliği 10 (bir oylamanın en büyüğü), 4 seçenek;
bir ısınma ispatından sonra 21 tekrarın ortancası. Süreler ms, ispat / doğrulama.

| Derleme | İş parçacığı | BabyBear⁴ oy | BabyBear⁴ izin | BabyBear⁸ oy | BabyBear⁸ izin |
|---|---|---:|---:|---:|---:|
| Genel | 1 | 446,5 / 6,2 | 475,2 / 6,3 | 114,3 / 3,9 | 163,7 / 5,3 |
| Genel | 8 | 166,6 / 9,5 | 152,5 / 9,1 | 49,8 / 5,5 | 50,0 / 5,5 |
| AVX2 | 1 | 93,9 / 4,9 | 89,8 / 4,7 | 40,4 / 3,2 | 38,5 / 3,2 |
| AVX2 | 8 | 31,5 / 5,5 | 34,0 / 6,0 | 24,1 / 4,6 | 23,9 / 4,5 |
| AVX-512 | 1 | 52,4 / 4,2 | 50,5 / 4,0 | 35,9 / 3,0 | 34,4 / 3,0 |
| AVX-512 | 8 | 21,6 / 5,5 | 25,2 / 6,0 | 20,8 / 4,2 | 20,8 / 4,2 |

| Tepe bellek (sürecin `VmHWM`'i, MiB) | BabyBear⁴ | BabyBear⁸ |
|---|---:|---:|
| 1 iş parçacığı | 12,8–13,3 | 19,9–20,3 |
| 8 iş parçacığı | 13,7–14,5 | 22,4–22,8 |

- **BabyBear⁸ ispatı her derlemede daha hızlıdır.** İspatçının işinin çoğu iç katmanın hash'idir: BabyBear⁸'de SHA-256 (SHA-NI ile
  donanımda), BabyBear⁴'te Poseidon2. BabyBear⁴ vektör komutlarından çok kazanır (genelden AVX-512'ye ~8,5 kat), BabyBear⁸ az (~3,2 kat).
- AVX-512, AVX2'ye göre BabyBear⁴'ü tek iş parçacığında ~1,8 kat, BabyBear⁸'i ~1,1 kat hızlandırır.
- Doğrulama iki profilde de birkaç ms'dir; çok iş parçacığı doğrulamayı yavaşlatır (iş bölüştürmeye değmeyecek kadar küçük; Faz 8'deki
  gözlem).
- Bellek ispat başına küçüktür; tepe değer sürecin tamamıdır (program ve kütüphaneler dahil).
- **İspat boyutu** (bu ölçümlerin bütün ispatları, 126'şar): BabyBear⁴ oy 118.613–122.965, izin 119.181–123.662 bayt; BabyBear⁸ oy
  399.302–405.638, izin 400.118–405.590 bayt. Ortancalar ve anket ispatı: [`proof-profiles.md`](proof-profiles.md), "Ayrı ispatların
  boyutu".
- Faz 2'deki AVX2 değerleriyle (oy 81 ms, izin 93 ms; başka gün) aynı büyüklüktedir.

### Seçmen ispatları, WASM (Node) ve tarayıcı

`reports/2026-12-20-faz-11b-olcumler/tools/wasm.sh 11`: yalnızca ölçüm için bir wasm32 düzeneği (`tools/wasmbench`, ürün kodu ve
workspace üyesi değil), seçmen uygulamasının derlemesiyle aynı ayarlarla (tek iş parçacığı, cargo'nun varsayılan release ayarı), `simd128`
kapalı ve açık. Node'da ve tarayıcıda bir Web Worker içinde (uygulamanın ispatladığı yer). Her ispat türü kendi örneğinde
(instance); bir soğuk ispattan sonra 11 tekrarın ortancası; doğrulama ispatın çözülmesini (decode) de içerir. Süreler ms, ispat / doğrulama.
Seçmen paketinde BabyBear⁸ için ayrı bir doğrulama işlevi olmadığı için düzenek kullanıldı; ispat işlevleri pakettekilerle aynıdır.

| Çalışma ortamı | `simd128` | BabyBear⁴ oy | BabyBear⁴ izin | BabyBear⁸ oy | BabyBear⁸ izin |
|---|---|---:|---:|---:|---:|
| Node 24.21.0 | kapalı | 467 / 7,5 | 527 / 7,5 | 270 / 8,3 | 284 / 8,3 |
| Node 24.21.0 | açık | 913 / 13,3 | 890 / 12,9 | 204 / 8,7 | 203 / 8,6 |
| Chromium 160 | kapalı | 539 / 7,4 | 530 / 7,5 | 271 / 8,3 | 302 / 7,9 |
| Chromium 160 | açık | 869 / 12,8 | 964 / 12,9 | 204 / 8,8 | 206 / 8,6 |
| Firefox 162 | kapalı | 660 / 10 | 660 / 10 | 338 / 11 | 310 / 9 |
| Firefox 162 | açık | 862 / 13 | 802 / 12 | 194 / 9 | 228 / 9 |

- **Tepe bellek** (WASM doğrusal belleğinin son boyu; WASM belleği yalnızca büyür): BabyBear⁴ 9,4–14,7 MiB, BabyBear⁸ 16,7–26,9 MiB.
  Aynı türde ortamdan ortama değişir, çünkü bellek ayırıcının büyüme adımlarına bağlıdır.
- Uygulamanın derlemesinde (`simd128` kapalı) BabyBear⁸ ispatı tarayıcıda BabyBear⁴'ünkünün ~yarısı kadar sürer.
- **Bulgu:** `simd128` BabyBear⁴'ü 1,2–2,0 kat yavaşlatır (Faz 9'daki gözlem), BabyBear⁸'i ise 1,3–1,7 kat hızlandırır. Uygulama
  Faz 9 kararıyla `simd128` olmadan derlenir; bu bölüm bunu değiştirmez.
- Firefox'un zamanlayıcısı ms çözünürlüklüdür; değerleri tam sayıdır.
- PR 2'nin ölçümünde (LTO'lu düzenek) BabyBear⁸ oy ispatı Node'da 242 ms idi; burada uygulamanın ayarıyla (LTO yok) 270 ms.

### Paketler

`make wasm-pkg`; `simd128` derlemesi `make browser-measure`'ın ilk iki adımıyla. Rust 1.100.1, wasm-bindgen 0.2.130. Paketler iki
profilin de kodunu taşır; profil başına ayrı paket yoktur.

| Paket | Bayt | `gzip -9` |
|---|---:|---:|
| Seçmen uygulaması (`target/wasm-pkg/web`, `simd128` yok) | 5.102.250 | 1.004.813 |
| Seçmen uygulaması, `simd128` (`target/wasm-pkg/web-simd`; ölçüm için) | 5.001.430 | 972.057 |
| Doğrulama sayfası (`target/wasm-pkg/verify`) | 2.431.613 | 475.191 |

Faz 9'daki seçmen paketi 4.046.957 bayttı (`gzip -9` ile 867.370); büyüme BabyBear⁸ yolundan (genişlik-32 Poseidon2, `stark_bb8`,
SHA-256 iç katmanı) ve Faz 10–11'in eklerinden gelir.

### 1.024 oyluk BabyBear⁸ oylaması ve yeniden sayımı (yerelde, Anvil + ArLocal)

`CARGO_BUILD_JOBS=4 RUSTFLAGS="-C target-cpu=x86-64-v4" make e2e PROFILE=babybear8 ARGS="--voters 1024 --candidates 2 --invalid 1%
--double 1% --race 1% --wrong-root 1% --unsigned 1%"`: devtool'un sahte seçmenleri aktarıcı üzerinden, servisler AVX-512 derlemesiyle;
koşudan sonra bağımsız doğrulayıcı (`verifier-cli election`) yalnızca Anvil ve ArLocal'dan okur. Faz 8'deki 1.024 oyluk BabyBear⁴ koşusuyla
aynı ayarlar (2 aday, her enjeksiyondan 10 seçmen). Rapor:
[`reports/2026-12-20-faz-11b-olcumler/devtool-1024-bb8/`](../reports/2026-12-20-faz-11b-olcumler/devtool-1024-bb8/report.html).

BabyBear⁴ sütunu Faz 8'in koşusudur (2026-12-16, AVX2 derlemesi): aynı gün ve aynı derlemeyle ölçülmedi. BabyBear⁴'ün 1.024 oyluk
koşusu ve yeniden sayımı Faz 12'de güncel metriklerle ölçüldü ("Faz 12 ölçümleri", "Yerelde 1.024 seçmen"; karar kaydı, "1.024
oyluk ölçümün kapsamı").

| Ölçüm | BabyBear⁸ (2026-12-20, AVX-512) | BabyBear⁴ (Faz 8, AVX2) |
|---|---:|---:|
| Toplam süre (devtool) | 7.167 s (119,5 dk) | 2.980 s (49,7 dk) |
| e-Devlet kaydı (bütün seçmenler) | 11,2 s | 10,6 s |
| İzin + taahhüt (bütün seçmenler) | 44,2 s | 52,6 s |
| Oylar (bütün seçmenler) | 45,4 s | 50,4 s |
| Kapanıştan yayına | 6.976 s: yeniden sayım ve ArLocal'a yükleme | 2.805 s: birleştirme 863 s, kalanı yükleme |
| İzin ispatı / oy ispatı p50 (8 eşzamanlı) | 321 / 310 ms | 405 / 371 ms |
| Taahhüt kararı p50 / p90 | 5.121 / 7.052 ms | 183 / 251 ms |
| Oy kararı p50 / p90 | 7.737 / 14.127 ms | 181 / 267 ms |
| Aktarıcı üzerinden istek: sayı, p50 / p90 | 6.925, 70 / 1.314 ms | 3.092, 154 / 238 ms |
| Zincir: işlem / gas | 4 / 2,61 M | 11 / 80,0 M |
| Arweave (ArLocal): öğe / bayt | 1.019 / 411,4 MB | 1.019 / 126,9 MB |
| devtool tepe belleği | 1.777 MiB | 2.519 MiB |
| **Bağımsız doğrulayıcının yeniden sayımı** (ArLocal'dan) | **1.014 oy öğesi indirildi ve doğrulandı; bütün denetimlerle 7,4–7,6 s** (3 çalışma) | Faz 12'de 14,8 s (`--all-layers --recount`) |

- **Sonuç:** 1.014 oy sayıldı (339 / 339 / 336); reddedilenler: 10 imzasız taahhüt, 20 geçersiz ispat (10 bozuk, 10 yanlış kök), 10 çift
  oy ve 10 eşzamanlı ikinci oy. devtool'un 11 son denetimi ve bağımsız doğrulayıcının beklenen dört sonucu (iki kez geçerli; Ethereum
  düğümü olmadan "tam denetlenemedi"; başka anahtarla geçersiz) tuttu.
- **Yeniden sayımın indirmesi:** Arweave'e yazılan 411.417.757 baytın neredeyse tamamı oy öğeleridir (1.014 öğe, öğe başına 5 parça).
  Yerelde (ArLocal, aynı makine) indirme ve doğrulama birlikte saniyeler sürer. Gerçek ağda süre bağlantıya bağlıdır: 100 Mbit/s'de
  yalnızca indirme ~33 s olur (**tahmin**, ölçülmedi; BabyBear⁸ gerçek ağda koşulmadı).
- **Birleştiricinin yeniden sayımı ve yönetimin imza öncesi yeniden sayımı ayrı zamanlanmadı:** ikisi de "kapanıştan yayına" süresinin
  içindedir; günlükleri süre yazmaz. Bu süreyi ArLocal'a yükleme belirler.
- **ArLocal'a yükleme bu koşunun darboğazıdır:** yazıcı her oy öğesini ayrı bir paket olarak gönderir ve ardından ArLocal'a bir blok
  kazdırır (`/mine`). Tek iş parçacıklı test düğümü büyüdükçe yavaşlar: başta dakikada ~15 oy öğesi, sonda ~3. ArLocal her açılışta
  veritabanını siler (`--persist` yok); koşu boş düğümle başladı. Gerçek Arweave ve Turbo yolunu ilgilendirmez.
- **Bulgu: BabyBear⁸'de taahhüt ve oy kararları ~28–43 kat yavaş** (p50 5,1 ve 7,7 s; Faz 8'in BabyBear⁴ koşusunda ~0,2 s). Aktarıcıdan
  geçen istek de daha çok: 6.925 (Faz 8'de 3.092). Bunun 1.014'ü Faz 8'de olmayan anket yanıtlarıdır; kalan artış, kararlar 1 s'den
  geç geldiği için cihazların durum sorgularıdır. Tek ispatın doğrulaması birkaç ms sürdüğü için (yukarıdaki native tablo) neden tek
  başına doğrulama süresi değildir. Nedeni Faz 12'de ölçüldü: işçinin kuyruğu ve devtool'un istek sınırı ("Faz 12 ölçümleri",
  "BabyBear⁸'de kararların yavaşlığının nedeni").
- **Zincir:** BabyBear⁸ Ethereum'a ispat yazmaz: 3.413 baytlık ispatsız sonuç paketi (2 işlem, 0,94 M gas) ve 1.014 SHA-256(N_e)
  kaydı (2 işlem, 1,67 M gas). BabyBear⁴'te birleşik ispat ve N_e listesi 80,0 M gas'tı.


## Faz 12 ölçümleri — deney raporlarıyla koşular (2026-12-21)

Ölçümler sahte seçmenlerle tek makinede yapılır; sistem gerçek seçmenler içindir. Bütün koşular `make bench` / `make bench-heavy`
düzeneğidir (aktarıcı, Anvil, ArLocal; iki aday, her enjeksiyondan %1) ve raporları devtool'un deney raporlarıdır (yukarıda, "Deney
raporları").

### GitHub'da 64 ve 256 seçmen (`heavy.yml`, AVX2)

`heavy.yml`'in ilk çalıştırması (elle, `main` 703336d, run 50700960949): her koşu ayrı bir GitHub runner'ında (4 mantıksal çekirdek,
15,3–15,6 GB bellek), `make bench`'in aynısı, AVX2 derlemesi (`x86-64-v3`). İşlemciler: Intel Xeon 6975P-C, 256 seçmenli BabyBear⁴ koşusu
AMD EPYC 9V45 (runner'ı GitHub seçer; işlemci her koşunun `run.json`'ında). Raporlar 90 gün run'ın artifact'idir; repoya alınmadı.

| Ölçüm | 64, BabyBear⁴ | 64, BabyBear⁸ | 256, BabyBear⁴ | 256, BabyBear⁸ |
|---|---:|---:|---:|---:|
| Ağaç derinliği | 7 | 7 | 9 | 9 |
| Toplam süre (devtool) | 194 s | 147 s | 438 s | 488 s |
| Kapanıştan sonuca (birleştirme ya da yeniden sayım, ArLocal'a yükleme) | 107 s | 62 s | 318 s | 387 s |
| İzin ispatı / oy ispatı p50 | 143 / 136 ms | 108 / 93 ms | 124 / 112 ms | 107 / 90 ms |
| Taahhüt kararı p50 / p90 | 37 / 58 ms | 39 / 51 ms | 39 / 53 ms | 42 / 52 ms |
| Oy kararı p50 / p90 | 44 / 61 ms | 50 / 68 ms | 43 / 56 ms | 43 / 56 ms |
| Aktarıcı üzerinden istek: sayı, p50 / p90 | 261, 26 / 50 ms | 261, 31 / 53 ms | 1.031, 30 / 50 ms | 1.031, 32 / 49 ms |
| Sayılan oy | 63 | 63 | 253 | 253 |
| Zincir: işlem / gas | 11 / 82,4 M | 4 / 1,15 M | 11 / 81,2 M | 4 / 1,44 M |
| Arweave (ArLocal): öğe / bayt | 70 / 9,1 MB | 68 / 25,5 MB | 272 / 37,6 MB | 258 / 102,6 MB |
| devtool tepe belleği | 2.404 MiB | 240 MiB | 2.423 MiB | 362 MiB |
| **Makinenin belleği: başta / en çok** (`run.json`) | 1,3 / **11,1 GB** | 1,3 / 2,5 GB | 1,3 / **11,5 GB** | 1,4 / 3,6 GB |
| Bağımsız doğrulayıcı: birleşik ispat / `--all-layers --recount` | 9,2 / 9,7 s | – / 0,5 s | 10,7 / 11,9 s | – / 1,9 s |

- **256 seçmen 16 GB'a sığıyor** (task.md 8.1): en çok 11,5 GB (BabyBear⁴; birleştiricinin grup ispatı, grup başına ~9,5–10 GB,
  gruplar sırayla). BabyBear⁸ birleştirme yapmaz, 3,6 GB. `AGGREGATOR_MEMORY_BUDGET_GB` değiştirilmedi, ölçek yerele alınmadı.
- Dört koşunun 13'er son denetimi ve bağımsız doğrulayıcının beklenen dört sonucu (iki kez geçerli; Ethereum düğümü olmadan "tam
  denetlenemedi"; başka anahtarla geçersiz) tuttu.
- **Bu ölçeklerde kararlar iki profilde de ~40–50 ms'dir (p50).** 256 seçmende izinler ve taahhütler 7–8 s'ye, oylar 6–8 s'ye sığdı
  (saniyede ~33–40 gönderim); kuyrukta birikme olmadı. 1.024 seçmende BabyBear⁸'in yavaş kararlarının nedeni aşağıda.
- Doğrulayıcının BabyBear⁴ süresinin çoğu birleşik ispatın doğrulamasıdır (özyinelemeli devrelerin doğrulama anahtarları); oy sayısıyla az
  değişir (64'te 9,2 s, 256'da 10,7 s). BabyBear⁸'de yalnızca oy ispatları doğrulanır ve süre oy sayısıyla doğrusaldır (~7,5 ms/oy).
- Runner'ların işlemcileri koşudan koşuya değişir (256 seçmende iki profil farklı işlemcide koştu) ve yerel makineyle karşılaştırılmaz;
  süreler büyüklük gösterir. Anvil'in gas fiyatı yapaydır, ArLocal ücret almaz: harcamalar burada yalnızca biçimdir.

### Yerelde 1.024 seçmen, iki profil (`make bench-heavy`, AVX-512)

`CARGO_BUILD_JOBS=4 make bench-heavy PROFILE=…`: `make bench`'in 1.024 seçmenli hâli, servisler `-C target-cpu=x86-64-v4` ile;
koşudan sonra bağımsız doğrulayıcı (`verifier-cli election`) yalnızca Anvil ve ArLocal'dan okur. Makine: Intel i7-1165G7 dizüstü
(4 çekirdek, 8 iş parçacığı), Docker dışında; Postgres Docker Desktop'ın sanal makinesinde (8 sanal çekirdek, 7,8 GB). İki koşu
art arda, ayrı ayrı (aynı anda değil). Raporlar:
[`reports/2026-12-21-anvil-arlocal-1024oy-bb4/`](../reports/2026-12-21-anvil-arlocal-1024oy-bb4/report.html) ve
[`reports/2026-12-21-anvil-arlocal-1024oy-bb8/`](../reports/2026-12-21-anvil-arlocal-1024oy-bb8/report.html); yan yana tablo
`make report-paper`.

| Ölçüm | BabyBear⁴ | BabyBear⁸ |
|---|---:|---:|
| Toplam süre (devtool) | 3.108 s (51,8 dk) | 8.557 s (142,6 dk) |
| e-Devlet kaydı / izinler ve taahhütler / oylar | 11,0 / 39,4 / 35,4 s | 9,7 / 36,1 / 33,0 s |
| Kapanıştan sonra | birleştirme 2.614 s, yayın 316 s | yeniden sayım 8.349 s, yayın 7,0 s |
| İzin ispatı / oy ispatı p50 (8 eşzamanlı) | 304 / 263 ms | 262 / 198 ms |
| Taahhüt kararı p50 / p90 | 256 / 329 ms | 3.093 / 3.308 ms |
| Oy kararı p50 / p90 | 217 / 281 ms | 8.056 / 14.895 ms |
| Aktarıcı üzerinden istek: sayı, p50 / p90 | 4.110, 148 / 280 ms | 4.637, 163 / 1.187 ms |
| Sayılan oy; reddedilen taahhüt / oy | 1.014; 10 / 40 | 1.014; 10 / 40 |
| Zincir: işlem / gas | 11 / 82,6 M | 4 / 2,61 M |
| Arweave (ArLocal): öğe / yüklenen bayt | 1.081 / 153,9 MB | 1.019 / 415,8 MB |
| Son ispat / zincirdeki paket | 364.998 / 368.612 B | – / 3.413 B |
| Makinenin belleği: başta / en çok (`run.json`) | 13,3 / 19,6 GB | 11,8 / 19,2 GB |
| devtool tepe belleği | 2.523 MiB | 1.843 MiB |
| **Bağımsız doğrulayıcı** (ArLocal'dan): birleşik ispat / `--all-layers --recount` | 10,2 / **14,8 s** | – / **11,4–11,5 s** (2 çalışma) |

- **Sonuç:** iki koşuda da 1.014 oy sayıldı; devtool'un son denetimleri ve bağımsız doğrulayıcının beklenen dört sonucu (iki kez
  geçerli; Ethereum düğümü olmadan "tam denetlenemedi"; başka anahtarla geçersiz) tuttu.
- **BabyBear⁴'ün Arweave öğeleri:** 1.014 oy ispatı (125,0 MB) ve 62 ara katman ispatı (25,0 MB; `--all-layers` için), birleşik
  ispat, oylama ağacı, seçmen ağacı, oy listesi, bildirge. BabyBear⁸'de ara katman yok; oy ispatları 412,1 MB. Kapanıştan sonraki
  süreyi iki profilde de ArLocal'a yükleme belirler (Faz 11b, "ArLocal'a yükleme bu koşunun darboğazıdır"). BabyBear⁴'te birleştirmenin
  kendi süresi bu koşuda ayrı ölçülmedi (birleştiricinin günlüğü sonraki koşuda üzerine yazıldı, 9106 örneklenmiyordu).
- **BabyBear⁸ koşusunda makine iki kez uykuya geçti** (kapak kapandı, toplam 1 sa 42 dk; ikisi de yeniden sayım sırasında).
  devtool süreleri monoton saatle ölçer (`Instant`, Linux'ta `CLOCK_MONOTONIC`): uykudaki süre sayılmaz. Duvar saatinde koşu
  4 sa 5 dk sürdü; fark uykuyla tutar. Uykudan sonra koşu kaldığı yerden sürdü ve geçti.
- **BabyBear⁸ koşusunun sonu kısıtlı işlemcide:** makine ikinci uykudan güç adaptörü takılı değilken uyandı (15:40). Yeniden
  sayımın son ~42 dakikası, yayın, anket, son denetimler ve bağımsız doğrulayıcı pilde, işlemci kısıtlıyken koştu. Bu yüzden bu
  satırlar BabyBear⁴'le karşılaştırılmaz: anket 49,4 s (BabyBear⁴'te 23,8 s), son denetimler 12,7 s (3,6 s), bağımsız doğrulayıcı
  11,4–11,5 s (Faz 11b'de, yine AVX-512 ile, 7,4–7,6 s). Oylama penceresi (12:19–12:21) adaptör takılıyken ölçüldü.
- **BabyBear⁸ raporunun `run.json`'ındaki commit yanlış:** `6ff4b38` yazar; servisler `96f2655`'ten derlendi (çalışma ağacındaki
  değişiklikler yalnızca ölçüm araçlarındaydı). devtool commit'i koşunun sonunda okuyordu; artık başında okur.
- **Faz 11b'nin BabyBear⁸ koşusuyla farkı** (taahhüt ve oy kararı p50 5,1 ve 7,7 s, istek 6.925): o koşuda durum sorgusu çok daha
  fazlaydı (anket dahil adım başına istekler iki koşuda da ~4.110; kalan ~2.800 durum sorgusu, bu koşuda 527). Darboğaz aynı
  (aşağıda); iki koşu arasındaki fark ayrıca incelenmedi.

### BabyBear⁸'de kararların yavaşlığının nedeni

Ölçüm: yukarıdaki iki koşunun oylama penceresinde servislerin `/metrics`'i saniyede bir, `pidstat` ve `vmstat` ile birlikte
([`reports/2026-12-21-faz-12-olcumler/`](../reports/2026-12-21-faz-12-olcumler/), `tools/sample.sh` ve `tools/analyze.py`).
Sunucudaki sürenin bölünmesi için oylama sunucusuna iki metrik eklendi (`submission_record_seconds`, `decision_wait_seconds`;
yukarıda, "Oylama sunucusu") ve iki koşu bu metriklerle oylama bitene kadar yeniden koşturuldu (`-diag` klasörleri; kapanıştan
sonrası yok). Tablo bu tanı koşularındandır (pencere ortalamaları).

| Ölçüm (taahhütler · oylar) | BabyBear⁴ | BabyBear⁸ |
|---|---:|---:|
| Gelen gönderim | 37 · 40 /s | 36 · 39 /s |
| İşçi kuyruğu, en çok iş | 4 · 4 | 24 · 28 |
| İşçinin işi | 56 · 59 ms | 75 · 78 ms |
| ↳ yalnızca ispat denetimi | 9,9 · 9,2 ms | 9,1 · 8,0 ms |
| Sunucunun gönderim cevabı | 173 · 158 ms | 714 · 762 ms |
| ↳ kayıt (işleyicinin başından commit'e) | 86 · 72 ms | 139 · 103 ms |
| ↳ kararı bekleme (karar geldi) | 77 · 79 ms | 566 · 654 ms |
| Postgres'in sanal makinesi, CPU (bir çekirdeğin %) | 162 · 170 | 209 · 228 |

- **Doğrulama neden değil:** ispat denetimi iki profilde de ~8–10 ms. BabyBear⁸'de işçinin işi ~20 ms uzun; işin geri kalanı
  satırın okunması ve kararın yazılmasıdır (ayrıca ölçülmedi; BabyBear⁸'in satırı ~3,3 kat büyük, ~400 KB).
- **Sunucu tarafı:** işçi aynı anda 4 iş yapar. Aynı gelen hızda BabyBear⁴'te kuyruk 4'ü geçmez ve karar ~80 ms'de gelir;
  BabyBear⁸'de kuyruk 24–28 işe çıkar ve karar ~0,6 s'de gelir. Bir gönderim sunucuda ~0,7–0,8 s sürer, bunun ~%85'i bekleme.
  Tam koşularda (yukarıdaki tablo) sunucunun cevabı BabyBear⁸'de ortalama ~0,96–0,98 s, BabyBear⁴'te ~0,21–0,25 s'ydi.
- **Ölçülen 3 ve 8 s'nin çoğu devtool'da:** devtool aynı anda en çok 32 istek gönderir (`limits::MAX_IN_FLIGHT`) ve karar süresinin
  saatini sıraya girmeden önce başlatır (`device.rs`). Sunucu bir gönderime ~1 s verince 32 yer saniyede ~33 gönderime yeter;
  tam koşunun oylar aşaması bu hızdaydı (33 s'de 1.054 oy). İspatı biten cihazlar yer bekler; 1 s'de karar gelmeyen cihaz
  250 ms sonra durumu sorar ve o istek de sıraya girer (durum sorguları: BabyBear⁸'de 527, BabyBear⁴'te 0). Aktarıcı ve ağ geçidi
  hiçbir isteği reddetmedi; istek sayısı adım başına bir istekle tutar (yeniden deneme yok).
- **Sonuç:** BabyBear⁸'in yavaş kararları bu makinede, bu yükte işçinin kuyruğundan ve devtool'un istek sınırından gelir; kriptografi
  ya da ispat boyutunun doğrulama süresi değildir. 256 seçmende (saniyede ~33–40 gönderim, `heavy.yml`) kararlar iki profilde de
  ~40–50 ms'ydi. Gerçek sunucuda işçi sayısı ve eşzamanlılığı (`VERIFIER_CONCURRENCY`, bu koşularda 4) ve sanal makine dışında Postgres bu
  süreyi belirler; bu ayarların ölçümü aşağıda, "Faz 14 ölçümleri".
- Tanı koşularında takas az (oylar penceresinde BabyBear⁸'de ortalama ~1 MB/s giriş, BabyBear⁴'te 0). İşlemci kısıtlıyken (güç
  adaptörü) yapılan iki ön tanı koşusu kullanılmadı (ispat denetimi ~34 ms; koşular yarıda kaldı).

## Faz 14 tahminleri — bir oylamanın Sepolia'ya yazımı (2026-12-22)

`make estimate-sepolia VOTERS=64,256,1024 PROFILE=babybear4,babybear8 NULLIFIERS=batch,slots` (40 s). **Tahmindir:** yazımlar Sepolia'nın
12386717. bloğunun yerel kopyasında (Amsterdam kuralları) ve boş bir Osaka zincirinde çalıştırıldı, ağa bir şey gönderilmedi. Paket boyutu
ölçülen en büyük değerdir, baytları rastgeledir.

| Kalem | İşlem | Sepolia: gas | Ana ağ kuralları bugün: gas |
|---|---:|---:|---:|
| Birleşik ispat paketi, BabyBear⁴ (369.772 B; 64, 256 ve 1.024 oy) | 16 | 575.412.001 | 80.836.924 |
| Kayıt (`ProofRegistry`), BabyBear⁴ | 1 | 2.287.273 | 526.549 |
| Sonuç paketi, BabyBear⁸, ispatsız (3.413 B) | 1 | 5.496.109 | 797.247 |
| Kayıt, BabyBear⁸ | 1 | 575.221 | 140.821 |
| N_e listesi, `batch`: 64 · 256 · 1.024 oy | 2 · 2 · 2 | 478.387 · 765.382 · 2.151.637 | 219.127 · 506.122 · 1.690.099 |
| N_e listesi, `slots`: 64 · 256 · 1.024 oy | 2 · 2 · 5 | 7.525.750 · 28.961.200 · 114.864.064 | 1.633.310 · 6.168.920 · 24.425.864 |

| Oylamanın toplamı | Sepolia: gas | Sınır (0,1 SepoliaETH) hangi fiyata yeter | Ana ağ bugün | Glamsterdam sonrası |
|---|---:|---:|---:|---:|
| 64 oy, BabyBear⁴, `batch` | 578.177.661 | 0,144 gwei | 0,00554 ETH ≈ 8,23 USD | 0,0392 ETH ≈ 58,3 USD |
| 64 oy, BabyBear⁴, `slots` | 585.225.024 | 0,142 gwei | 0,00563 ETH ≈ 8,37 USD | 0,0397 ETH ≈ 59,0 USD |
| 256 oy, BabyBear⁴, `batch` | 578.464.644 | 0,144 gwei | 0,00556 ETH ≈ 8,25 USD | 0,0393 ETH ≈ 58,3 USD |
| 1.024 oy, BabyBear⁴, `batch` | 579.850.911 | 0,144 gwei | 0,00564 ETH ≈ 8,37 USD | 0,0394 ETH ≈ 58,5 USD |
| 1.024 oy, BabyBear⁴, `slots` | 692.563.338 | 0,120 gwei | 0,00718 ETH ≈ 10,7 USD | 0,0470 ETH ≈ 69,8 USD |
| 64 oy, BabyBear⁸, `batch` | 6.549.717 | 12,7 gwei | 0,0000785 ETH ≈ 0,117 USD | 0,000445 ETH ≈ 0,660 USD |
| 1.024 oy, BabyBear⁸, `batch` | 8.222.967 | 10,1 gwei | 0,000178 ETH ≈ 0,265 USD | 0,000558 ETH ≈ 0,829 USD |

- **Fiyatlar o anındır:** ana ağ 0,0679 gwei, 1 ETH = 1.485,32 USD (canlı). Sepolia'nın gas fiyatı 0,000143 gwei'di (64 oy, `batch`: %20 payla
  0,0000993 SepoliaETH); dakikalar içinde kat kat değişebilir. SepoliaETH gerçek para değildir. "Sınır" sütunu %20 payı içerir.
- Gas, Faz 7'nin boş zincirde ölçtükleriyle birkaç yüz gas içinde aynıdır: Sepolia'nın canlı durumu yazımın maliyetini değiştirmez.
- Sözleşmelerin dağıtımı bir kezdir: 3 işlem, 9.425.623 gas; ana ağın bugünkü kurallarında 1.390.389 gas (2026-12-23, yerel Anvil).
  Ana ağın maliyeti ve adımları: [`mainnet-runbook.md`](mainnet-runbook.md). 2026-12-22'de Sepolia'ya dağıtıldılar
  ([`contracts/deployments/11155111.json`](../contracts/deployments/11155111.json)).

## Faz 14 ölçümleri — işçinin eşzamanlılığı ve Postgres ayarı (2026-12-22)

**Seçilen:** `VERIFIER_CONCURRENCY=8` (önceden 4), Postgres'te `max_connections=150`; öteki Postgres ayarları varsayılanında, dayanıklılık
ayarları (`fsync`, `synchronous_commit`, `full_page_writes`) açık. Gerçek ağ koşularında kararlar aynı düzeyde kaldı (aşağıda, "Sepolia ve
turbo-dev'de 64 seçmen"); değerler değişmedi.

Düzenek: `make bench`'in sahte seçmenleri, `--voting-only` (son karardan sonra durur), AVX-512 derlemesi, i7-1165G7 dizüstü (4 çekirdek,
8 iş parçacığı), Postgres 18.7 Docker Desktop'ın sanal makinesinde. Araçlar ve ham sonuçlar:
[`reports/2026-12-22-faz-14-isci/`](../reports/2026-12-22-faz-14-isci/). Karar süresinin saati isteğin gönderildiği anda başlar; devtool'un
kendi istek sırası dahil değildir, bu yüzden Faz 12'nin değerleriyle karşılaştırılmaz.

### İşçinin aynı anda yaptığı iş

256 seçmen, BabyBear⁸, her değer iki kez (4→32, sonra 32→4); iki koşunun değerleri:

| Aynı anda yapılan iş | Oy kararı p50 (ms) | Oy kararı p90 (ms) | Taahhüt kararı p90 (ms) | Bir oyun işi (ms) | Oyun kuyrukta beklemesi (ms, türetilen) |
|---:|---:|---:|---:|---:|---:|
| 4 | 754 · 792 | 905 · 883 | 813 · 873 | 84 · 84 | 457 · 452 |
| **8** | 637 · 654 | 706 · 711 | 561 · 605 | 154 · 156 | 242 · 222 |
| 16 | 654 · 638 | 737 · 725 | 585 · 615 | 206 · 203 | 0 · 0 |
| 32 | 659 · 638 | 732 · 731 | 694 · 660 | 218 · 215 | 0 · 0 |

1.024 seçmen, iki profil, birer kez (`balanced` güç modu, koşular arasında soğuma beklenerek). 256'lık koşular daha hızlı bir güç
modundaydı; iki tablonun süreleri birbiriyle karşılaştırılmaz:

| Profil, aynı anda yapılan iş | Oy kararı p50 (ms) | Oy kararı p90 (ms) | Taahhüt kararı p90 (ms) | Bir oyun işi (ms) | ↳ ispat denetimi (ms) | Gelen oy (1/s) |
|---|---:|---:|---:|---:|---:|---:|
| BabyBear⁸, 4 | 929 | 1.494 | 1.176 | 119 | 11,1 | 33 |
| **BabyBear⁸, 8** | 537 | 783 | 555 | 203 | 13,8 | 30 |
| BabyBear⁸, 16 | 643 | 840 | 601 | 235 | 12,5 | 35 |
| BabyBear⁴, 4 | 195 | 243 | 247 | 88 | 12,6 | 30 |
| **BabyBear⁴, 8** | 184 | 226 | 238 | 88 | 12,3 | 32 |
| BabyBear⁴, 16 | sayılmadı | sayılmadı | 258 | sayılmadı | sayılmadı | sayılmadı |

- **Seçim kuralı** (ölçümden önce kondu): iki profilde de p90'ı %10'dan fazla iyileştirmeyi bıraktığı yerdeki en küçük değer. BabyBear⁸'de
  4'ten 8'e p90 oylarda %48, taahhütlerde %53 düşer; 16 ikisini de iyileştirmez. BabyBear⁴'e 4 de yeterdi, 8 onu kötüleştirmez.
  Yeniden denenen iş yok.
- **Neden 8:** aynı anda gereken iş sayısı ≈ saniyede gelen oy × bir işin süresi (Little yasası). BabyBear⁸'de 30 × 0,203 s ≈ 6: 4 yetmez,
  8 yeter. BabyBear⁴'te 30 × 0,088 s ≈ 2,6: 4 de yeter.
- **Süre Postgres'le konuşmada geçiyor:** bir oyun işinde (BabyBear⁸, 8 iş) alma 47, okuma 48, karar yazma 60, commit 34 ms; ispat denetimi 14,
  fişin imzası 0,8 ms. Postgres'in oturumları çoğunlukla işçinin sıradaki komutunu bekler. Postgres'e tek bir gidiş geliş makine boştayken
  0,24 ms, oylar gelirken (işlemci %95–97 dolu) ortanca 4–10 ms sürer. Dolu işlemcinin ve Docker Desktop'ın payı bu düzenekte ayrılamadı.
- **`NOTIFY` kilidi küçük:** Postgres, `NOTIFY` içeren commit'leri tek bir kilitle sıraya sokar (`async.c`, `PreCommit_Notify`). 1.024
  seçmende 8 işle ortalama 0,1–0,2 oturum bu kilidi bekler; 256 seçmende 16 ve 32 işle 0,4–1,9.
- **Sayılmayanlar:** BabyBear⁴, 16 iş koşusunda oylar gelirken işlemci ~20 saniye ~850 MHz'e düştü (öteki koşularda ortalama ~2.300–2.450);
  oy süreleri makinenindir. 1.024'lük turun ilk denemesi de sayılmadı (güç modu koşu sırasında değişti; `not-counted/`).

### Postgres ayarları

256 seçmen, BabyBear⁸, 8 iş; her seferinde tek ayar, ikişer koşu:

| Ayar | Oy kararı p90 (ms) | Taahhüt kararı p90 (ms) | Bir oyun işi (ms) |
|---|---:|---:|---:|
| Varsayılan (`shared_buffers` 128 MB, `wal_buffers` 4 MB, `max_wal_size` 1 GB) | 754 · 738 | 581 · 607 | 160 · 162 |
| `shared_buffers` 2 GB | 726 · 673 | 628 · 649 | 160 · 157 |
| `wal_buffers` 16 MB | 717 · 758 | 653 · 600 | 160 · 163 |
| `max_wal_size` 4 GB | 675 · 760 | 604 · 647 | 160 · 162 |

- **Fark yok:** ayarlar arasındaki fark, aynı ayarın iki koşusu arasındaki kadar. Üçü de varsayılanında kaldı.
- **Sınırı:** bu koşularda oylar gelirken hiç checkpoint olmadı ve WAL tamponu dolmadı. 1.024 seçmende evrelerin yarısında bir checkpoint
  oldu; ayarlar o yükte ayrıca denenmedi.
- **Bağlantılar:** bütün servislerin havuzları, işçinin izin verilen en büyük değeriyle (64) 122 bağlantı ister; Postgres'in varsayılanı 100'dür.
  `max_connections=150` bunu karşılar (`scripts/test/postgres-settings.test.mjs`).

### Gerçek kurulum için öneri

**Ölçülen** yalnızca 8 iş parçacıklı satırdır; sahte seçmenler, servisler ve Postgres aynı dizüstündeydi. **Öteki satırlar tahmindir** ve
kurulduğu makinede ölçülmelidir. Gerçek ağ koşuları da aynı dizüstünde olacağı için ayrı sunucu satırları onlardan sonra da tahmin kalır.

| Sunucu (iş parçacığı, RAM) | `VERIFIER_CONCURRENCY` | `shared_buffers` | `max_wal_size` | `max_connections` |
|---|---:|---:|---:|---:|
| 4, 8 GB | 4 | 2 GB | 2 GB | 150 |
| **8, 16 GB** | **8** | 4 GB | 4 GB | 150 |
| 16, 32 GB | 16 | 8 GB | 8 GB | 150 |
| 32, 64 GB | 32 | 16 GB | 16 GB | 150 |

- **`VERIFIER_CONCURRENCY`:** iş parçacığı sayısıyla başlanır, sonra beklenen oy/s × (`job_duration_seconds` + `take` adımı) ile denetlenir.
  `queue_depth` uzun süre bu değerin üstünde kalıyor ve işlemci boşsa artırılır; işlemci doluysa artırmak işe yaramaz.
- **`shared_buffers`:** Postgres'e ayrılan RAM'in dörtte biri (Postgres belgelerinin başlangıç önerisi). Bu ölçümde etkisi görülmedi.
- **`max_wal_size`:** bir BabyBear⁸ oyu ~0,42 MB, bir BabyBear⁴ oyu ~0,13 MB WAL yazar; 1 GB ~2.400 BabyBear⁸ oyunda dolar. Büyük değer
  checkpoint'leri seyreltir, çökmeden sonra açılışı uzatır.
- **Disk:** her karar diske yazılmayı bekler; `fsync`'i hızlı bir SSD, bellekten daha çok işe yarar (ölçülmedi).

## Faz 14 ölçümleri — Sepolia ve turbo-dev'de 64 seçmen (2026-12-22)

Proje sahibinin iki koşusu (`make e2e-sepolia VOTERS=64 TURBO=1 PAID=1`): BabyBear⁴, 64 sahte seçmen, 63 sayılan oy. Tek bilinçli fark N_e
listesinin yazılışıdır. Raporlar: [`batch`](../reports/2026-12-22-sepolia-turbo-dev-64oy-bb4/summary.md),
[`slots`](../reports/2026-12-22-sepolia-turbo-dev-64oy-bb4-slots/summary.md). İkisinde de 11 son denetimin 11'i geçti; bağımsız doğrulayıcı sonucu herkese
açık bir Sepolia düğümünden ve turbo-dev ağ geçidinden okuyup, bütün oyların ispatını tek tek denetleyerek de "VALID" dedi.

| Ethereum yazımı | `batch`: işlem | `batch`: gas | `slots`: işlem | `slots`: gas |
|---|---:|---:|---:|---:|
| Sonuç paketi (366.012 B · 371.484 B) | 15 | 569.210.356 | 16 | 577.890.600 |
| Kayıt (`ProofRegistry`) | 1 | 2.173.125 | 1 | 2.287.261 |
| **N_e listesi, 63 kayıt** | 2 | **476.758** | 2 | **7.414.029** |
| Toplam | 18 | 571.860.239 | 19 | 587.591.890 |
| Ödenen SepoliaETH | | 0,0000172 | | 0,00000384 |

- **N_e listesi `slots`'ta 15,6 kat gas tutar.** Paketin farkı yöntemden değil, ispatın koşudan koşuya değişen boyundandır.
- **Ücretler karşılaştırılamaz:** Sepolia'nın gas fiyatı koşu içinde 0,2 gwei ile 31 wei arasında değişti. Karşılaştırılan gas'tır.
- **Tahmin tuttu:** toplam, `anvil-fork` tahmininden `batch`'te %1,1 az, `slots`'ta %0,4 fazla. `slots` koşusunun paketi, tahminin "en çok"
  dediği 369.772 B'ı 1.712 B aştı; tahmine eklenen %20 pay bunu karşılar.
- **Dahil edilme süresi** (gönderimden makbuza, ortalama): paket 12,2 ve 14,1 s; N_e listesi 10,5 ve 24,5 s. Liste iki işlemdir, bu fark
  yönteme bağlanamaz.
- **turbo-dev:** her koşuda 70 öğe, ~9,2 MB; hepsi ücretsiz sınırın içinde kaldı, harcanan kredi 0.
- **Oylama sırasındaki kararlar** (`VERIFIER_CONCURRENCY=8`): p90 taahhütte 226 ve 190 ms, oyda 197 ve 190 ms; 1.024 seçmenli yerel koşunun
  düzeyinde (238 ve 226 ms). Zincire yazım kapanıştan sonra olduğu için gerçek ağ kararı yavaşlatmaz. 64 seçmen işçiyi doldurmaz: 8'in
  dayanağı 1.024 seçmenli koşulardır.
- **İspat süreleri karşılaştırılmaz:** `slots` koşusu AVX2 ve AVX-512 olmadan derlenmişti (`run.json`, `build_avx2: false`; yeni terminalde
  `RUSTFLAGS` ayarı yoktu). Oy ispatının ortancası bu yüzden 155 yerine 923 ms, koşunun tamamı 442 yerine 712 s sürdü. Gas'ı, ücreti ve
  denetimleri etkilemez.

**256 ve 1.024 seçmen** Sepolia'da koşulmadı (karar kaydı, "S7.2 N_e kaydının Sepolia ölçümü"): zincire yazım için "Faz 14 tahminleri",
seçimin kendisi için Faz 12 ve 14'ün yerel ve GitHub koşuları geçerlidir. Bu iki koşu, tahminin 64 seçmende gerçeğe %1 civarında uyduğunu gösterdi.
