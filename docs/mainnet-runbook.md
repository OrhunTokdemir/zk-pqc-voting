# Ana ağ kılavuzu

Ethereum ana ağında (mainnet) **bugün yapılabilen** adımlar, maliyetleri ve durma noktaları.

- **Bu komutları yalnızca proje sahibi çalıştırır.** Harcanan para gerçektir, işlemler geri alınamaz.
- **Uçtan uca bir ana ağ seçimi bugün mümkün değildir.** Eksikler [son bölümdedir](#uçtan-uca-seçim-için-eksikler).
- Kapsam ve gerekçesi: [`decisions.md`](decisions.md), "Ana ağ kılavuzunun kapsamı".

Her adımın işareti:

| İşaret | Anlamı |
|---|---|
| **yerelde denendi** | 2026-12-23'te zincir kimliği 1 olan yerel bir Anvil'de, açık bir test anahtarıyla çalıştırıldı (Foundry 1.10.1) |
| **denenmedi** | Yalnızca koddan ya da belgeden yazıldı |

Hiçbir adım gerçek ana ağda denenmedi.

## Bugün ne mümkün

| İş | Komut | Durum |
|---|---|---|
| Sözleşmeleri dağıtmak | `make deploy-contracts ARGS="--network mainnet …"` | var; yerelde denendi |
| Yazımın maliyetini ana ağın kopyasında ölçmek | `aggregator chain preview` | var; yerelde denendi |
| Zincirdeki bir sonucu okumak | `aggregator chain read --network mainnet` | var; yerelde denendi |
| Bir sonucu elle yazmak | `aggregator chain write --network mainnet` | var ve yerelde denendi, ama bugün ona verilecek geçerli bir sonuç klasörü üretilemiyor |
| Arweave ana ağına yüklemek (sonuç Sepolia'da) | `make e2e-arweave-mainnet` | var, yalnızca ücretsiz sınır içinde: en çok 64 sahte seçmen (aşağıda, "Arweave ana ağı koşusu"); ana ağda denenmedi |
| Panelden ya da `devtool` ile Ethereum ana ağında seçim | – | yok; `devtool` ve `scripts/e2e` Ethereum ana ağını reddeder |

## 26 Ocak 2027: gas kuralları değişiyor

Ana ağ **26 Ocak 2027 14:40:23 UTC**'de Amsterdam kurallarına geçecek (dönem 505.600;
[consensus-specs, `mainnet.yaml`](https://github.com/ethereum/consensus-specs/blob/master/configs/mainnet.yaml), 2026-12-23'te
okundu). Tarih ertelenebilir: para harcamadan önce aynı dosyada `GLOAS_FORK_EPOCH` satırına yeniden bakın.

O günden sonra, kod değişmezse:

- **BabyBear⁴ paketi yazılamaz.** Kod ana ağ için bugünkü kuralları (Osaka) sabit varsayar ve bir işleme iki parça koyar. Yerelde
  denendi: `aggregator: reverted: SSTORE2Store: DeployFailed(DeployFailed)`; hiçbir işlem gönderilmedi.
- **BabyBear⁸ paketi yazılır**, sözleşme dağıtımı da çalışır. İkisi de yeni kurallarla yerelde denendi.
- **`chain preview` ana ağ için yanlış, düşük bir maliyet gösterir:** kopyayı hâlâ Osaka kurallarıyla çalıştırır. Yeni kuralların
  maliyeti için aşağıdaki tabloyu kullanın.

## Maliyet

Fiyatlar **2026-12-23 00:27 UTC**: gas 0,0649 gwei (`ethereum-rpc.publicnode.com`), 1 ETH = 1.534,74 USD, 1 AR = 2,06 USD (Coinbase),
Turbo 1 GiB = 36,12 USD (`payment.ardrive.io`).

**Gas fiyatı çok oynar.** 1 gwei'de Ethereum sütunları ~15 katına çıkar; o yüzden iki fiyat da verildi.

### Ethereum

| Kalem | Bugün (Osaka): gas | 0,0649 gwei | 1 gwei | Amsterdam: gas | 0,0649 gwei | 1 gwei |
|---|---:|---:|---:|---:|---:|---:|
| Sözleşme dağıtımı (bir kez, 3 işlem) | 1.390.389 | 0,14 USD | 2,13 USD | 9.425.623 | 0,94 USD | 14,5 USD |
| BabyBear⁴, 64 oy | 81.582.600 | 8,13 USD | 125 USD | 578.177.661 | 57,6 USD | 887 USD |
| BabyBear⁴, 1.024 oy | 83.053.572 | 8,28 USD | 127 USD | 579.850.911 | 57,8 USD | 890 USD |
| BabyBear⁸, 64 oy | 1.157.195 | 0,12 USD | 1,78 USD | 6.549.717 | 0,65 USD | 10,1 USD |
| BabyBear⁸, 1.024 oy | 2.628.167 | 0,26 USD | 4,03 USD | 8.222.967 | 0,82 USD | 12,6 USD |

- Oylama satırları paket + kayıt + N_e listesidir (`batch`). Dayanak: [`METRICS.md`](METRICS.md), "Faz 14 tahminleri".
- Dağıtımın Osaka gas'ı bu kılavuz için yerelde ölçüldü.
- ETH karşılığı = gas × fiyat. Örnek: 81.582.600 × 0,0649 gwei ≈ 0,0053 ETH.

### Arweave (Turbo)

| Oylama | Yüklenen veri | Turbo kredisi |
|---|---:|---:|
| BabyBear⁴, 64 oy | 9,2 MB (ölçüldü) | 0,31 USD |
| BabyBear⁴, 1.024 oy | ~158 MB (tahmin) | ~5,30 USD |
| BabyBear⁸, 64 oy | ~30 MB (tahmin) | ~1,01 USD |
| BabyBear⁸, 1.024 oy | ~419 MB (tahmin) | ~14,1 USD |

- Ücretsiz sınır: öğe başına en çok 107.520 B; cüzdan başına ve IP aralığı başına ömür boyu toplam 10 MiB
  (`upload.ardrive.io/info`, 2026-12-23).
- **Öğe sınırı engel değildir:** yazıcı her kaydı en çok 100.000 baytlık parçalara böler (`crates/api/src/publication.rs`), oy ispatları da
  parça parça yüklenir. **Bağlayıcı olan 10 MiB'lık toplamdır:** 64 oyluk bir BabyBear⁴ seçimi (ölçülen 9,2 MB) sığar, ama aynı cüzdanla
  ikinci bir seçime yer kalmaz; 64 oyluk BabyBear⁸ ve 1.024 oyluk seçimler sığmaz. Ana ağda denenmedi, sınırın sayımı Turbo'nundur.
- Tablodaki tutarlar bütün verinin ücretli olduğu durum içindir. Yazıcı ana ağda ücretli yüklemeyi sürdürmez; sınırı aşan satırlar bugün
  yapılamayan bir işin tahminidir.

#### Arweave ana ağı koşusu

Tek bir sahte seçim: 64 sahte seçmen, BabyBear⁴, sonuç Sepolia'da. **Yüklenen kayıtlar kalıcı ve herkese açıktır, silinemez.** Ücretsiz sınır
cüzdan başına bir seçime yeter; yarıda kalan koşu tekrarlanamaz. Önce aynı seçimi `make e2e-sepolia VOTERS=64 TURBO=1` ile deneyin.

**Tarayıcıdan:** aynı koşu `make demo`'da **Arweave ana ağına yaz** seçilerek de yapılır; en çok 63 sahte seçmenle, siz de oy verebilirsiniz. Orada 2. adım (`.env`)
gerekmez, sözcük yazılmaz ve sorular sayfada gelir ([`USER_GUIDE.md`, 6.4](USER_GUIDE.md#64-gerçek-ağlar)). Terminalden:

1. **Cüzdan:** Turbo kredisi olmayan bir Solana hesabı (`SOLANA_PRIVATE_KEY_FILE`). turbo-dev'de kullanılan hesap olur: orada alınan kredi test
   ağındadır, ana ağda sayılmaz. Hesapta gerçek SOL bulunmasın.
2. **Ayar (`.env`):** `ETH_PROFILE=sepolia`, `ARWEAVE_PROFILE=arweave-mainnet`, `ARWEAVE_GATEWAY_URL` boş, `ARWEAVE_MAINNET_MAX_AR=0.01`.
   Son değer yalnızca ana ağı açar; AR ya da kredi harcanmaz.
3. **Koşu:** `make e2e-arweave-mainnet`. Sırayla Sepolia tahmini ve "sepolia" sorusu, sonra Arweave denetimi (yayıncı adresi, tahmini boyut, kalan
   ücretsiz bayt) ve "arweave-mainnet" sorusu gelir. **Dur:** adres beklediğiniz değilse ya da kalan ücretsiz bayt ~10,49 MB'ın altındaysa Enter ile
   çıkın; hiçbir şey gönderilmemiş olur.
4. **Sonunda** rapor `reports/<gün>-sepolia-arweave-mainnet-64oy-bb4/`'tedir; içindeki `admin.pub` ile seçimi herkes `verifier-cli` ile
   doğrulayabilir. `ARWEAVE_PROFILE`'ı eski değerine, `ARWEAVE_MAINNET_MAX_AR`'ı `0`'a çevirin.

Yazıcı çıkış kodu 5 ile durursa ücretsiz sınır bitmiştir (Turbo'nun IP aralığı sınırı da olabilir): gönderilen kısım Arweave'de kalır, ücret alınmaz.

### Toplam, 0,0649 gwei'de (dağıtım hariç)

| Oylama | Bugün | Amsterdam sonrası |
|---|---:|---:|
| BabyBear⁴, 64 · 1.024 oy | 8,4 · 13,6 USD | 57,9 · 63,1 USD |
| BabyBear⁸, 64 · 1.024 oy | 1,1 · 14,3 USD | 1,7 · 14,9 USD |

BabyBear⁸'de maliyetin çoğu Arweave'dedir, gas kurallarından az etkilenir.

## Cüzdanlar ve anahtar güvenliği

- **Yalnızca bu iş için yeni bir cüzdan** açın ve içine yalnızca gereken ETH'yi koyun. Sepolia ve devnet cüzdanlarını kullanmayın.
- **Ledger tercih edilir:** anahtar cihazdan çıkmaz. Projede **denenmedi**.
- Ham özel anahtar hiçbir yere yazılmaz: `.env`, komut satırı, sohbet, ekran görüntüsü. Kurulum sayfasında bunun alanı da yoktur.
- Keystore dosyasını ve parolasını **ayrı yerlerde** yedekleyin. İkisinden biri kaybolursa cüzdandaki para da kaybolur.
- Arweave yayıncısının anahtarı `SOLANA_PRIVATE_KEY_FILE`'dır ve devnet cüzdanıyla aynı ayardır. Ana ağda kullanılacaksa ayrı bir hesap
  gerekir.
- `contracts/cache/` ve `contracts/broadcast/` klasörlerini paylaşmayın: Foundry, içinde sağlayıcı anahtarı bulunabilen RPC adresini
  orada saklar. İkisi de git dışındadır.

**Keystore açmak** (yerelde denendi; parolayı araç sorar):

```sh
cast wallet new ~/.foundry/keystores kurum-mainnet
chmod 600 ~/.foundry/keystores/kurum-mainnet
```

Beklenen: `Created new encrypted keystore file: …` ve `Address: 0x…`. `chmod` gereklidir: `cast` dosyayı aynı makinedeki başka
kullanıcıların da okuyabileceği izinle açtı.

**Adresi yeniden görmek** (yerelde denendi): `cast wallet address --keystore ~/.foundry/keystores/kurum-mainnet`

## Bütçe ve sınırlar

| Ayar | Öneri, bugün | Öneri, Amsterdam sonrası | Görevi |
|---|---:|---:|---|
| `MAINNET_BUDGET_ETH` | 0,005 | 0,02 | Bir komutun harcayabileceği en çok ETH |
| `MAINNET_MAX_GAS_GWEI` | 1 | 1 | Gas başına ödenebilecek en yüksek fiyat |
| Cüzdandaki ETH | 0,005 (~7,7 USD) | 0,02 (~31 USD) | Kaybedilebilecek en büyük tutar |

- Bu değerler **yalnızca sözleşme dağıtımı** içindir. 1 gwei tavanla dağıtım en çok ~0,0014 ETH tutar (Amsterdam'da ~0,0094 ETH).
- `0` ana ağın kapalı olması demektir; başlangıç değeri budur.
- Komuttaki `--budget` ve `--max-gas-price` zorunludur ve ayarları ancak düşürebilir.
- `ARWEAVE_MAINNET_MAX_AR` bir harcama sınırı **değildir**: kod yalnızca sıfırdan büyük olup olmadığına bakar. Arweave ana ağı koşusu dışında `0` kalsın.

## Adımlar: sözleşmeleri dağıtmak

Tek başına dağıtım bir seçim başlatmaz; adresleri sonraki seçimlere hazırlar. Eksikler kapanmadan bu adımın pratik bir getirisi yoktur.
Kural tarihine kadar beklemek dağıtımı ~7 kat pahalılaştırır (0,14 → 0,94 USD).

### 1. Hazırlık

```sh
git switch main && git pull
git status --short          # boş olmalı
cd contracts && forge build && cd ..
```

**Dur:** çalışma alanı temiz değilse ya da derleme hata verirse.

### 2. Ayarlar (`make setup-ui`; bu provada çalıştırılmadı)

"Ana ağ" bölümünde:

- `MAINNET_SIGNER`: `keystore` ya da `ledger`
- `MAINNET_KEYSTORE_PATH`: **tam yol**, örneğin `/home/kullanici/.foundry/keystores/kurum-mainnet`. `~` ile başlayan yol çalışmaz:
  `Keystore file "~/…" does not exist`
- `MAINNET_RPC_URL`: sağlayıcınızın ana ağ adresi
- `MAINNET_BUDGET_ETH` ve `MAINNET_MAX_GAS_GWEI`: yukarıdaki tablodan

`make doctor` ayarların dolu olduğunu değer basmadan gösterir. Keystore için "file present" demesi yolun doğru yazıldığını kanıtlamaz;
`~`'yi `doctor` açar, `cast` açmaz.

### 3. Korumanın çalıştığını görmek (yerelde denendi; para harcamaz)

```sh
make deploy-contracts ARGS="--network mainnet"
```

Beklenen: `deploy-contracts: mainnet needs --budget <ETH> and --max-gas-price <gwei>`

**Dur:** başka bir şey görürseniz.

### 4. Dağıtım (yerelde denendi; **gerçek para harcar**)

```sh
make deploy-contracts ARGS="--network mainnet --budget 0.005 --max-gas-price 1"
```

Sırayla:

1. `Enter keystore password:` — deneme hesabı (dry run) içindir, bir şey gönderilmez.
2. Özet satırı. Bugünkü kurallarda gas ~1.807.504 görünür; gerçek harcamanın 1,3 katıdır (Foundry'nin payı):
   `deploy: mainnet (chain 1), ~1807504 gas at 0.065 gwei, estimated 0.000141 ETH with a 20% margin, never more than the budget of 0.005 ETH`
3. `This spends real ETH on mainnet. Type "mainnet" to deploy:`
   **Son durma noktası.** Zincir 1 değilse, gas 1,8 milyondan çok farklıysa ya da tutar beklediğiniz gibi değilse Enter'a basın:
   `not confirmed; nothing was sent`
4. `mainnet` yazınca parola ikinci kez sorulur. Burada `Ctrl-C` de hiçbir şey göndermez.
5. Üç işlem sırayla gönderilir. Her biri için `✅ [Success]`, sözleşme adresi ve ödenen tutar yazılır.
6. `deploy: done; addresses in contracts/deployments/1.json`

`ETHERSCAN_API_KEY` ayarlıysa kaynak kodu Etherscan'da da doğrulanır (**denenmedi**).

### 5. Dağıtılan kodu denetlemek (yerelde denendi; salt okunur)

`1.json`'a tek başına güvenmeyin: dosya, işlemler onaylanmadan önce yazılır. Zincirdeki kodu yerel derlemeyle karşılaştırın:

```sh
export ETH_RPC_URL=https://ethereum-rpc.publicnode.com   # kendi sağlayıcınızdan başka bir düğüm
cast chain-id                                            # 1
cd contracts
[ "$(cast code <sstore2-store adresi>)" = "$(forge inspect SSTORE2Store deployedBytecode)" ] && echo ayni
[ "$(cast code <proof-registry adresi>)" = "$(forge inspect ProofRegistry deployedBytecode)" ] && echo ayni
[ "$(cast code <nullifier-registry adresi>)" = "$(forge inspect NullifierRegistry deployedBytecode)" ] && echo ayni
```

Beklenen: üç kez `ayni`. **Dur:** biri bile eksikse adresleri kullanmayın.

### 6. Kapatmak

1. `make setup-ui` ile `MAINNET_BUDGET_ETH` ve `MAINNET_MAX_GAS_GWEI`'yi yeniden `0` yapın.
2. `contracts/deployments/1.json`'ı commit edin; içinde yalnızca açık adresler vardır.
3. İşlem özetlerini (transaction hash) ve ödenen tutarı not edin.

## Maliyeti ana ağın kopyasında ölçmek

Bir sonucun yazımını yerel bir kopyada çalıştırır, ağa hiçbir şey göndermez. Yerelde denendi; **gerçek bir ana ağ düğümüyle denenmedi**.

1. `.env`'de `ETH_FORK_URL`'yi bir ana ağ adresi yapın (kurulum sayfasında bu alan yoktur). Komutun önüne yazılan `ETH_FORK_URL=…`
   **sayılmaz**; ayar boşsa komut uyarmadan Sepolia'yı kopyalar.
2. Sözleşmeleri derleyin: `cd contracts && forge build && cd ..`
3. İçinde `result.bin` olan bir sonuç klasörü verin. Bir Sepolia ya da Anvil seçiminin klasörü de olur:

```sh
cargo run --release -p zk-pqc-voting-aggregator -- chain preview <sonuç klasörü>
```

Beklenen ilk satır `preview of chain 1 (osaka rules) from block …`, son satır `total … gas; at the network's … gwei now: … ETH`.

**Dur:** ilk satırda `chain 11155111` yazıyorsa Sepolia'ya bakıyorsunuz.

## Hata olursa

| Görülen | Anlamı | Ne yapılır |
|---|---|---|
| `mainnet is off (… is 0)` | Sınırlar 0 | Bilerek açacaksanız 2. adım |
| `--budget is above MAINNET_BUDGET_ETH` | Bayrak ayardan büyük | Bayrağı düşürün |
| `the RPC reports chain …, expected 1` | RPC adresi başka bir ağın | `MAINNET_RPC_URL`'yi düzeltin |
| `Failed to decrypt keystore: incorrect password` | Yanlış parola | Yeniden deneyin; bir şey gönderilmedi |
| `gas price … is above the cap` | Ağ pahalı | Bekleyin; tavanı aceleyle yükseltmeyin |
| `estimated cost … is above the budget` | Tahmin bütçeyi aşıyor | Gas miktarını tabloyla karşılaştırın, sonra karar verin |
| `forge script failed`, `mainnet` yazıldıktan **sonra** | Bir kısmı gönderilmiş olabilir | Aşağıya bakın |

**Dağıtım yarıda kaldıysa** (ağ koptu, bilgisayar kapandı; **denenmedi**):

1. Komutu hemen yinelemeyin. Cüzdan adresini bir blok gezgininde açın: bekleyen işlem var mı, kaç sözleşme oluşmuş?
2. Bekleyen işlem varsa sonuçlanmasını bekleyin.
3. Üç sözleşme de oluştuysa 5. adımdaki denetimi yapın; geçerse iş bitmiştir.
4. Eksik varsa `1.json`'ı kullanmayın ve 4. adımı baştan çalıştırın. Üç **yeni** sözleşme açılır. Eskileri zararsızdır, yalnızca ödenen ücret
   kaybolur.

**Anahtarın ya da parolanın sızdığından şüphelenirseniz:** kalan ETH'yi hemen yeni bir cüzdana taşıyın, sınırları 0 yapın ve o adresi bir
daha kullanmayın. Sözleşmelerin sahibi (owner) yoktur; dağıtan anahtarın sızması onları değiştirmez.

## Bağımsız doğrulama

Seçimin kendi sunucularına güvenmeden denetim. Ana ağda henüz bir seçim yok; aynı komut Sepolia'daki seçimlerle çalıştı.

```sh
export ETH_RPC_URL=https://ethereum-rpc.publicnode.com
cargo run --release -p zk-pqc-voting-verifier-cli -- election <seçim kimliği> --admin-key <yönetimin açık anahtarı> --recount
```

- Yönetimin açık anahtarını seçim sunucusundan değil, güvendiğiniz ayrı bir kanaldan alın.
- Çıkış kodu: `0` geçerli, `1` geçersiz, `2` kullanım hatası, `3` her şey denetlenemedi. **`3` geçerli demek değildir.**
- Mümkünse komutu ikinci bir Ethereum düğümü ve `--gateway` ile ikinci bir Arweave ağ geçidi üzerinden yineleyin.

Yalnızca zincirdeki kaydı görmek için (yerelde denendi):

```sh
cargo run --release -p zk-pqc-voting-aggregator -- chain read --network mainnet --writer <kurum adresi> --election <seçim kimliği>
```

Beklenen: paketin boyutu ve özeti, sayım, `nullifiers: N recorded, closed: true, chain 0x…`. Kayıt yoksa `not found`.

## Nullifier listesinin bağımsız kopyaları

`batch` yönteminde sözleşmenin deposunda yalnızca kayıt sayısı, son değer ve SHA-256 zinciri kalır. Listenin kendisi olay kaydıdır (event
log) ve Ethereum düğümleri eski olayları silebilir. **Özet, kaybolan listeyi geri getirmez; yalnızca bir kopyanın doğru olduğunu
kanıtlar.** Bu yüzden her seçimden sonra en az üç kopya olmalı:

| Kopya | Nerede | Sınırı |
|---|---|---|
| Arweave öğesi `ballot-list` | Arweave | Yalnızca `arweave-mainnet`'te kalıcıdır; turbo-dev verisi birkaç gün sonra silinir |
| `nullifiers.bin` | Sonuç klasörü (`AGGREGATOR_RESULTS_PATH`, varsayılan `data/results`) | Tek makinede; elle yedeklenir |
| Sözleşmenin olayları | Olayları saklayan bir Ethereum düğümü | Düğümün saklama süresi kadar |

Yapılacaklar:

1. Sonuç klasörünün tamamını, birbirinden bağımsız en az iki yere kopyalayın (biri çevrimdışı) ve `sha256sum nullifiers.bin` değerini
   yanına yazın.
2. Seçimin hemen ardından olayları da saklayın (yerelde denendi):
   `cast logs --from-block <kayıt bloğu> --address <nullifier-registry adresi> > olaylar.txt`
3. Kurumdan bağımsız en az bir kişiden `ballot-list`'i indirip saklamasını isteyin.

**Bir kopyayı denetlemek:** `verifier-cli election`, Arweave'deki listeyi zincirdeki özetle kendisi karşılaştırır. Elinizdeki
`nullifiers.bin` için hazır bir komut yoktur; hesap şudur: 32 baytlık kayıtlar artan sıraya konur, `z = 32 sıfır bayt` ile başlanır, her
kayıt için `z = SHA-256(z ‖ kayıt)`. Sonuç, `chain read`'in yazdığı `chain` değerine eşit olmalıdır (yerelde iki listeyle denendi).

## Uçtan uca seçim için eksikler

Koddan çıkarıldı. Hepsi kapanmadan ana ağda seçim açılamaz:

1. **Bildirge (manifest) üretilemiyor.** Birleştirici, keystore ya da Ledger adresini panele bildirmez; panel "the aggregator has not
   reported its Ethereum account yet" der.
2. **Sonuç klasörü tamamlanmıyor.** Kuyruk ana ağ yazımını `network_not_allowed` ile, imzalı sonuç (`result.bin`) klasöre konmadan
   reddeder. Elle yazım komutu ise bu dosyayı ister.
3. **Seçim kapanmıyor.** Elle yazım, yazımın bittiğini veritabanına işlemez ve birleşik ispatı Arweave kuyruğuna koymaz. Seçim `final`
   olmaz, bağımsız doğrulayıcı da `3` ile biter.
4. **Arweave'e ücretli yükleme yok;** yalnızca 10 MiB'lık ücretsiz toplama sığan bir seçim yüklenebilir. `--allow-paid`, `estimate` ve `topup` yalnızca turbo-dev içindir; yazıcı ilk ücretli öğeden sonra
   durur (çıkış kodu 3). Gerçek bir harcama sınırı da yoktur.
5. **Amsterdam kuralları.** 26 Ocak 2027'den sonra BabyBear⁴ paketi için ana ağın kural ayarı değişmelidir.

**Elle yazım hazır olunca ne beklenir** (yerelde denendi; paketin içeriği rastgeleydi):

- BabyBear⁴ 11, BabyBear⁸ 4 işlemdir. Keystore parolası başta bir kez, sonra **her işlemde yeniden** sorulur.
- Yarıda kesilen yazım kaldığı yerden sürer: üç işlemden sonra durduruldu, ikinci çalıştırma kalan sekizini gönderdi.
- Bitmiş bir yazım yinelenirse `nothing to send: the chain already holds this result` der.
- Başarılı son satır: `read back: identical (SHA-256 0x…)`
