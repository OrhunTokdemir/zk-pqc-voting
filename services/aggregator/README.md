# aggregator

*English summary: the aggregator proves an election's counted ballots in groups and merges the groups into
one final STARK proof (`aggregator run`, a job queue loop), writes the result folder that verifier-cli
checks, and after the administration has signed the result writes it to Ethereum and queues it for Arweave.
`aggregator chain …` is the same chain code as a command line, for previews and the owner's own runs.*

Oylama kapandıktan sonra sayılan oyların ispatlarını gruplar hâlinde birleştirir (aggregate), grupları tek
bir son ispatta birleştirir (merge) ve sonucu Ethereum'a yazar. Ayrıntılar ve gerekçeler:
[`docs/decisions.md`](../../docs/decisions.md) ("Birleştirici döngüsü", Faz 7 zincir bölümleri).

## `aggregator run`: kuyruk döngüsü

```bash
target/release/aggregator run      # depo kökünden; Ctrl+C eldeki işi bitirip durur
target/release/aggregator preflight   # Sepolia: cüzdan, bakiye, sözleşmeler, gas fiyatı; salt okunur
```

Oylama sunucusunun kuyruğundan iki iş alır, birer birer (bir birleştirme makinenin çekirdeklerinin ve
belleğinin çoğunu kullanır):

1. **`aggregate`**: oylama `counting` aşamasında ve bütün oy ispatları Arweave'e yüklenmişken. Sayılan
   oyları N_e sırasıyla gruplara böler, her grubu ve birleştirmeyi ispatlar, sonuç klasörünü yazar,
   `results` satırını ekler. Yönetim bu klasörü verifier-cli ile doğrulayıp sonucu imzalar.
2. **`chain_write`**: imzalı sonuç geldiğinde. `result.bin`'i klasöre yazar, paketi Ethereum'a yazıp geri okur,
   aynı paketi `aggregate-proof`, son ispatın altındaki bütün ispatları `layer-proof` öğeleri olarak Arweave
   kuyruğuna koyar. Döngü `anvil`'e ve izin verilen sınıra kadar `sepolia`'ya yazar; ana ağ yalnızca sahibin
   kendi komutuyla (aşağıda).

**Sepolia'da harcama sınırı:** oylama başına, `SEPOLIA_BUDGET_ETH`'lik adımlarla. `run --allow-sepolia` ilk adımı verir (yalnızca proje
sahibi, `make e2e-sepolia`); bu bayrak olmadan yazım panelden onay bekler. Sınırda iş durur; `aggregator allow-more` (terminalde "evet") ya
da paneldeki düğme bir adım daha verir ve yazım kaldığı yerden sürer. `--allow-sepolia` ile başlayan döngü sınırda çıkış kodu 4 ile
biter, `allow-more` izin verilmezse 3 ile. `run --nullifiers slots|batch`, `NULLIFIER_MODE`'un yerine geçer.

Ayarlar (`.env.example`'da açıklamalı):

| Anahtar | Anlamı |
|---|---|
| `AGGREGATOR_MEMORY_BUDGET_GB` | birleştirmenin kullanabileceği bellek; boştaki bellekten (`MemAvailable`) fazlası kullanılmaz |
| `AGGREGATOR_GROUP_SIZE` | en büyük grup boyutu (2–32 arası ikinin kuvveti); bildirgedeki `group_size`'ı da aşmaz |
| `AGGREGATOR_RESULTS_PATH` | sonuç klasörlerinin kökü; her oylama `<kök>/<oylama hex>/` |

Bir grup 32 oyda yaklaşık 9,3 GB bellek ve AVX2'li bir makinede yaklaşık 53 s ister
([`docs/METRICS.md`](../../docs/METRICS.md)). Bellek bütçesi birleştirmeye yetmezse iş `memory_budget`
sözcüğüyle geri konur. İş hataları `jobs.last_error`'a sabit bir sözcük olarak yazılır; loglarda N_e yoktur.

Sonuç klasörü (`crates/circuits/src/publish.rs` düzeni): `election.json`, grup ve son ispatlar, `final.bin`,
sıralı `nullifiers.bin`, imzadan sonra `result.bin`. Klasör önce geçici bir adla yazılır, sonra adı
değiştirilir; yarıda kalan bir iş eski klasörü bozmaz.

## `aggregator chain …`: zincir komutları

```bash
target/release/aggregator chain preview <sonuç klasörü>                   # canlı ağın yerel kopyasında (anvil-fork) dener: gas ve maliyet; ağa bir şey göndermez
target/release/aggregator chain write --network anvil <sonuç klasörü>     # yazar ve geri okur
target/release/aggregator chain read --network anvil --writer <0x adres> --election <hex> [--out <dosya>]
```

- `anvil`: Anvil'in açık test anahtarı, yalnızca yerel adres, soru sorulmaz.
- `sepolia`: bütçe ve gas tavanı `.env`'den; terminalde onay ister. Her denemeden önce proje sahibine sorulur.
- `mainnet`: **yalnızca proje sahibi çalıştırır.** `.env`'de `MAINNET_BUDGET_ETH` ve
  `MAINNET_MAX_GAS_GWEI`, komut satırında bunların içinde kalan `--budget` ve `--max-gas-price`, bir terminal
  ve "mainnet" yazılması gerekir; keystore ya da Ledger ile imzalanır.

Yazımdan sonra kayıt zincirden geri okunur ve klasördeki paketle bayt bayt karşılaştırılır.

## Testler

```bash
cargo test -p zk-pqc-voting-aggregator   # birleştirme planı, klasör yazımı, komut satırı
make test-chain                          # zincir komutları yerel Anvil'lerde
make test-aggregator                     # döngü: PostgreSQL + Anvil, 8 sahte seçmenin gerçek ispatları (release)
```

Testler ve ölçümler sahte seçmenlerle yapılır; yalnızca Anvil'in açık test anahtarları ve geliştirme
anahtarları kullanılır.
