# Güvenlik

> ⚠️ **Denetlenmemiş araştırma kodu. Gerçek bir seçimde kullanmayın.**

Bu belge neyin korunduğunu, kime karşı korunduğunu, nasıl korunduğunu ve **neyin korunmadığını** anlatır. Bit değerleri ve uyulan
standartlar [`security-levels.md`](security-levels.md)'dedir; burada yinelenmez.

**İçindekiler:** [Açık bildirmek](#açık-bildirmek) · [1. Dayanak](#1-bu-belgenin-dayanağı) · [2. Korunan değerler](#2-korunan-değerler) ·
[3. Kim neyi görür](#3-kim-neyi-görür) · [4. Tehditler](#4-saldırganlar-ve-tehditler) · [5. Bilinen sınırlar](#5-bilinen-sınırlar) ·
[6. Kurulum koşulları](#6-kurulum-koşulları) · [7. Güvenlik incelemesi](#7-güvenlik-incelemesi-2026-12-23) · [English summary](#english-summary)

## Açık bildirmek

GitHub'ın özel güvenlik bildirimini kullanın (reponun **Security** sekmesi, "Report a vulnerability"). Düğme görünmüyorsa ayrıntı
yazmadan bir issue açıp özel bir iletişim yolu isteyin. Gerçek anahtar, parola ya da kişisel veri göndermeyin.

## 1. Bu belgenin dayanağı

Kod 2026-12-23'te katman katman okundu (`c05f942`); bulgular [7. bölümde](#7-güvenlik-incelemesi-2026-12-23). Bu bir iç incelemedir:
bağımsız denetim, sızma testi ya da biçimsel ispat (formal verification) **yapılmadı**.

Tablolardaki her önlemin dayanağı yazılıdır:

- **T**: otomatik bir test sınıyor (testin dosyası yazılı; hepsi [`TESTS.md`](TESTS.md)'de).
- **K**: kod okunarak doğrulandı, o davranışa özel bir test gösterilmiyor.

İspatların sıfır bilgi (zero-knowledge) ve sağlamlık (soundness) özellikleri testle gösterilemez. Bunlar Plonky3'ün hiding FRI'sine,
hash'lerin güvenliğine ve [`security-levels.md`](security-levels.md)'deki parametre hesabına dayanır.

## 2. Korunan değerler

| # | Değer | Anlamı |
|---|---|---|
| D1 | **Oyun gizliliği** | Kimlik ile oy arasındaki bağ kurulamaz |
| D2 | **Seçmen sırrı `s`** | Kayıt anahtarı K, taahhüt C_e ve tekillik değeri N_e (nullifier) ondan türer. `s`'yi bilen oyu da bulur |
| D3 | **Sonucun doğruluğu** | Yalnızca uygun seçmenler, en çok bir kez, geçerli bir seçenekle sayılır; toplam doğrudur |
| D4 | **Oyun sayıldığının denetlenmesi** | Seçmen kendi oyunu, herkes bütün sayımı sistemin sunucularına güvenmeden denetler |
| D5 | **Ara sonucun gizliliği** | Oylama kapanmadan sayım bilinmez |
| D6 | **İmza anahtarları** | Yönetim, e-Devlet ve oylama sunucusunun ML-DSA-65 anahtarları |
| D7 | **Cüzdanlar** | Ethereum ve Solana hesaplarının anahtarları ve paraları |
| D8 | **Erişilebilirlik** | Seçim zamanında açılır, kapanır ve sonuçlanır |

## 3. Kim neyi görür

| Taraf | Görür | Görmez |
|---|---|---|
| Seçmenin cihazı | Kendi `s`, K, C_e, N_e değerleri, oyu, fişi | |
| e-Devlet | Kimlik ↔ K; il ve doğum tarihi; izin istenen C_e'ler (kimliksiz); kaydolanın ve uygunluk ağacını indirenin IP adresi | C_e'nin kime ait olduğunu, N_e'yi, oyu |
| Aktarıcı (relay) | Seçmenin IP adresi, isteğin zamanı ve dolgulu (padded) boyutu | İsteğin içeriğini |
| OHTTP ağ geçidi (gateway) | İsteğin açık içeriği: izin isteği, C_e, N_e, **oy** | Seçmenin IP adresini |
| Oylama sunucusu, doğrulama işçisi, `voting` veritabanı | C_e'ler; (N_e, **oy**) çiftleri ve varış sırası; açık verileri (liste, ağaç, sonuç) indirenin IP adresi | Kimliği, bir oyun hangi IP adresinden geldiğini (ama L5), hangi C_e'nin hangi N_e olduğunu |
| Yönetim (panel) | Oylama sürerken katılım; kapanınca aday başına sayı | Kapanıştan önce aday başına sayıyı (ama [L2](#gizlilik)) |
| Herkes | Bildirge, uygunluk yaprakları H(K ‖ oylama_id), C_e'ler ve izinleri; kapanıştan sonra (N_e, oy) listesi ve ispatlar | Kimliği, K'yi, bir oyun kime ait olduğunu |

Hiçbir istek kimliği ya da IP adresini oyla birlikte taşımaz. Dolaylı iki yol kalır: **aktarıcı ile ağ geçidi birlikte** IP adresini oya
bağlar (L4); **oylama sunucusu tek başına** zamana bakarak tahmin edebilir (L5).

## 4. Saldırganlar ve tehditler

"Kalan" sütunundaki L numaraları [5. bölümdedir](#5-bilinen-sınırlar).

### 4.1 Ağdaki saldırgan

| Tehdit | Önlem | Dayanak | Kalan |
|---|---|---|---|
| Trafiği dinlemek; bugün kaydedip ileride kuantum bilgisayarla çözmek | Yalnızca TLS 1.3, öncelikli grup X25519MLKEM768 (`crates/net`); seçmen istekleri ayrıca OHTTP ile şifreli (X-Wing) | T `crates/net/tests/tls.rs` | Klasik istemci X25519'a düşer (L23) |
| Düz HTTP'ye düşürmek | Loopback dışında TLS'siz dinleyici açılmaz, istemci düz HTTP'ye bağlanmaz | T `crates/net/tests/{tls,client}.rs` | |
| İsteği ya da cevabı değiştirmek | Güvenilen içerik ML-DSA-65 ile imzalı; cihaz yönetimin ve e-Devlet'in gömülü anahtarlarıyla denetler. K, C_e ve oy ispatın açık girdileridir | T `crates/wasm/tests/device.rs`, `services/voting-server/tests/tampering.rs`, `services/edevlet-mock/tests/permits.rs` | Uygulamayı sunan site (L8) |
| İstekleri birbirine bağlamak | Kimliksiz dinleyicide çerez ve `Authorization` reddedilir; oturum devamı ve bağlantının yeniden kullanımı kapalı | T `crates/net/tests/tls.rs`, `services/edevlet-mock/tests/permits.rs`, `services/voting-server/tests/elections.rs` | |
| Zaman ve boyutla eşleştirmek | İstek ve cevaplar sabit boyutlara doldurulur; cihaz istekten önce 0–10 s rastgele bekler. Sayfanın kendiliğinden ne zaman soracağı cihazın yaptığına bağlı değildir | T `services/relay-mock/tests/relay.rs` (boyut), `apps/voter-web/test/journey.test.mjs` (sayfanın soruları); K (bekleme) | Aktarıcının iki yanını birden izleyen (L4), ağacı sunan sunucu (L5) |

### 4.2 Kötü niyetli seçmen ya da yabancı

| Tehdit | Önlem | Dayanak | Kalan |
|---|---|---|---|
| Uygun olmadan oy vermek | Uygunluk ispatı (eligibility proof) ve e-Devlet'in imzalı izni; oy ispatı oylama ağacındaki bir C_e'yi ister | T `crates/circuits/tests/voter_proofs.rs`, `voter_proofs_bb8.rs` | e-Devlet'e güven (L12) |
| İki kez oy vermek | N_e, `s` ve oylama_id'den tek biçimde türer ve devrede kısıtlıdır. Aynı N_e'nin ikinci oyunu işçi, birleştirme devresi (BabyBear⁴), yeniden sayım ve sözleşme reddeder | T `services/voting-server/tests/ballots.rs`, `crates/circuits/tests/{aggregation,groups}.rs`, `contracts/test/NullifierRegistry.t.sol` | |
| Listede olmayan bir seçeneğe oy vermek | Seçenek aralığı devrede ve doğrulayıcıda denetlenir | T `crates/circuits/tests/voter_proofs.rs` | |
| Başkasının oyunu ya da taahhüdünü göndererek onu engellemek | Geçersiz ispat N_e'yi tüketmez; geçerli oyların en küçük sıra numaralısı sayılır | T `services/voting-server/tests/ballots.rs` | `s` sızmışsa ilk varan oy sayılır (L7) |
| Farklı boyda bir ispatla birleştirmeyi bozmak | Doğrulayıcılar yalnızca 2⁸ satırlık izi kabul eder | T `crates/circuits/tests/trace_height.rs` | 62 bitlik sıralama anahtarı (L16) |
| Parola denemek | Argon2id; adres ve kimlik başına sınır; bilinmeyen kimlik ile yanlış parola aynı görünür | T `services/edevlet-mock/tests/registration.rs` | Bilinen bir kimliğin kaydı kilitlenebilir (L22) |
| Servisi boğmak | Adres başına hız sınırı, bekleyen satır sınırı, gövde boyutu; dinleyici başına 1.024 bağlantı, 60 s gövde süresi, 5 dk bağlantı ömrü | T `crates/net/tests/limits.rs`, `services/relay-mock/tests/relay.rs`; K (bekleyen satır sınırı) `services/voting-server/src/ballots.rs` | Bağlantı sınırı adres başına değil (L21) |

### 4.3 Ele geçirilmiş oylama sunucusu, işçi ya da veritabanı

| Tehdit | Önlem | Dayanak | Kalan |
|---|---|---|---|
| Sahte oy eklemek, oyu değiştirmek | Her oyun ispatı yayımlanır. Yönetim imzadan önce bütün oyları yeniden sayar; bağımsız doğrulayıcı da sayabilir | T `apps/admin-cli/tests/sign.rs`, `crates/verify/tests/{records,records_bb8}.rs` | |
| Sayılan bir oyu düşürmek | Seçmende sunucunun imzalı fişi vardır; yayımlanan listeyle çelişki kanıttır | T `crates/verify/tests/records.rs` | Ancak kapanıştan sonra görülür; baştan ret kanıtlanamaz (L13) |
| Sonucu değiştirmek | Sonuç yönetimin imzasını taşır; imza yalnızca yayımlanan kayıtlardan yeniden hesaplanan sonuca verilir | T `services/voting-server/tests/result.rs`, `apps/admin-cli/tests/sign.rs` | |
| Sayımı erken öğrenmek | Panel ve API kapanıştan önce sayı vermez; oylar yayın kuyruğuna kapanışta girer | T `services/admin-api/tests/elections.rs`, `crates/db/tests/voting.rs`, `services/voting-server/tests/ballots.rs` | Sunucu, ağ geçidi ve veritabanı oyları açık görür (L2) |
| Oyu kimliğe bağlamak | Kimlik ↔ K yalnızca ayrı `edevlet` veritabanında; `voting` rolü ona bağlanamaz. Hiçbir tabloda IP, seçmenle ilgili hiçbir tabloda zaman sütunu yok | T `crates/db/tests/{access,migrations}.rs` | Varış sırası ve metrikler (L3), zamanla eşleştirme (L5) |
| Bir servisten ötekilerin verisine geçmek | Fişin imza anahtarını yalnızca doğrulama işçisi okur | K `services/voting-server/src/main.rs`, `services/verifier-worker/src/main.rs` | Beş servis aynı veritabanı rolünü kullanır (L20) |

### 4.4 Ele geçirilmiş birleştirici (aggregator)

| Tehdit | Önlem | Dayanak | Kalan |
|---|---|---|---|
| Yanlış toplamı birleşik ispatla (aggregate proof) göstermek | Devre her oyun ispatını, N_e sırasını ve toplamı kısıtlar. Yönetimin imza öncesi denetimi ve önerilen bağımsız denetim ayrıca her oyu tek tek doğrular | T `crates/circuits/tests/{aggregation,groups}.rs`, `crates/verify/tests/final_proof.rs` | Yalnızca birleşik ispata bakan için PR #484 (L17) |
| BabyBear⁸ sonucunu yanlış toplamak | Birleşik ispat yoktur; yeniden sayım yapılmadan sonuç "geçerli" olmaz | T `crates/verify/tests/records_bb8.rs` | |

### 4.5 e-Devlet ve yönetim

| Tehdit | Önlem | Dayanak | Kalan |
|---|---|---|---|
| e-Devlet'in seçmenin K'sini değiştirmesi | Cihaz imzalı onaydaki K'yi kendisininkiyle karşılaştırır, ağaçta kendi yaprağını arar | T `crates/wasm/tests/device.rs` | |
| e-Devlet'in sahte seçmen eklemesi | İzin sayısı ilan edilen uygun seçmen sayısını aşamaz | K `crates/api/src/voting.rs`, `apps/admin-cli/src/flow.rs` | Liste kimlik taşımaz, dışarıdan denetlenemez (L12) |
| Yönetimin sonucu uydurması | Doğrulayıcı imzayla yetinmez; ağaçları, listeyi ve ispatları denetler | T `crates/verify/tests/{records,records_bb8}.rs` | e-Devlet anahtarı bildirgeden okunur (L14) |
| Yönetimin aynı oylama için iki bildirge imzalaması | Cihaz durur, doğrulayıcı çelişki bildirir | T `crates/wasm/tests/device.rs`, `crates/verify/tests/records.rs` | |
| Yönetimin seçimi durdurması | | | Kök ya da sonuç imzalanmazsa seçim ilerlemez (L22) |

### 4.6 Aktarıcı, Arweave ağ geçidi, Ethereum düğümü

| Tehdit | Önlem | Dayanak | Kalan |
|---|---|---|---|
| Aktarıcının içeriği okuması ya da değiştirmesi | OHTTP (RFC 9458); ağ geçidinin anahtarını yönetim imzalar | T `services/relay-mock/tests/relay.rs`, `crates/wasm/tests/device.rs` | |
| Aktarıcıyı atlayıp doğrudan bağlanmak | Geliştirme profili dışında seçmen istekleri yalnızca ağ geçidinden, ağ geçidine yalnızca aktarıcıdan gelir | T `services/voting-server/tests/gateway.rs`, `services/edevlet-mock/tests/gateway.rs`, `services/relay-mock/tests/relay.rs` | |
| Arweave'e aynı etiketlerle sahte kayıt koymak | Kayıt, bildirgenin adını verdiği yayıncıya göre süzülür; içerik özet, imza ve ispatla denetlenir | T `crates/verify/tests/records.rs` | |
| Ağ geçidinin ya da düğümün kaydı saklaması | Okunamayan kayıt "denetlenemedi" olur, hiçbir zaman "geçerli" sayılmaz | T `crates/verify/tests/records.rs` | Hafif istemci (light client) yok (L15) |
| Sözleşmede başkası adına kayıt açmak | Kayıtlar gönderen adrese göre ayrılır, bir kez yazılır; sözleşmede yönetici yetkisi yoktur | T `contracts/test/*.t.sol` | Sözleşme ispat doğrulamaz (L15) |

### 4.7 Seçmenin cihazı

| Tehdit | Önlem | Dayanak | Kalan |
|---|---|---|---|
| Kayıtlı veriyi çalmak | Tek kayıt, AES-256-GCM ile şifreli; anahtar PIN'den Argon2id ile (64 MiB, 3 tur) | K `crates/wasm/src/pin.rs` | Kısa PIN çevrimdışı denenebilir (L6) |
| `s`'yi sayfanın kodundan almak | `s` WASM'da kalır, JavaScript'e verilmez (istenince gösterilen 24 kelime dışında); 10 dk boşta kalınca bellek bırakılır | K `crates/wasm`; T `apps/voter-web/test/session.test.mjs` (kilit) | Ele geçirilmiş site ya da tarayıcı (L8) |
| Sayfaya kod sokmak | CSP: betikler yalnızca SHA-256 ile, bağlantı yalnızca bilinen servislere | T `apps/voter-web/test/app.test.mjs` | |
| Doğrulama bağlantısının N_e'yi sızdırması | N_e `#` kısmındadır, sunucuya gitmez; kendi oyunu arama yereldir, hiçbir istekte N_e yoktur | T `crates/verify/tests/records.rs`, `apps/verifier-web/test/app.test.mjs` | Tarayıcı geçmişi (L7) |

### 4.8 Yönetimin bilgisayarı ve panel

| Tehdit | Önlem | Dayanak | Kalan |
|---|---|---|---|
| Sunucunun yönetim adına imzalaması | Yönetim API'si hiçbir şey imzalamaz; anahtar yönetimin bilgisayarındaki `admin-cli`'dadır (Argon2id + AES-256-GCM, 0600) | T `apps/admin-cli/tests/{network,panel}.rs` | |
| Gösterilenden başka bir şeyi imzalatmak | Tarayıcı içerik göndermez; tek kullanımlık onay yalnızca gösterilen içeriği imzalar | T `apps/admin-cli/tests/panel.rs` | Tarayıcı eklentisi (L9) |
| Başka bir sitenin panele istek göndermesi | Yalnızca loopback; `Host`, `Origin`, `Sec-Fetch-Site` denetimi, `SameSite=Strict` çerez, tek kullanımlık bağlantı | T `apps/admin-cli/tests/panel.rs`, `apps/setup-ui/test/server.test.mjs` | |
| Yönetim API'sinin oturumunu çalmak | Giriş ML-DSA imzasıyla; belirtecin yalnızca SHA-256'sı saklanır; süre ve boşta kalma sınırı; denetim kaydı (audit log) | T `services/admin-api/tests/login.rs` | |

### 4.9 Sırlar, para ve tedarik zinciri

| Tehdit | Önlem | Dayanak | Kalan |
|---|---|---|---|
| Sırrın günlüğe ya da hata iletisine düşmesi | Sırlar 0600 dosyada; iletiler anahtarın adını yazar, değerini yazmaz; düğüm adresleri gizlenir | T `services/arweave-writer/test/{config,signer}.test.mjs`, `scripts/test/envfile*.test.mjs`, `crates/chain/src/secret.rs` | |
| Sırrın repoya girmesi | gitleaks (commit, push, CI); CI'da sır yok | T `scripts/test/{hooks,check-workflows}.test.mjs` | |
| İstenmeyen harcama (Ethereum) | Her işlemden önce bütçe ve gas fiyatı tavanı; ana ağ, tavanlar 0 iken kapalı ve yazılı onay ister; Sepolia sınırı seçim başına, artırmak onay ister | T `crates/chain/tests/anvil.rs`, `crates/db/tests/spending.rs` | Geri dönen işlemin ücreti kaydedilmez (L27) |
| İstenmeyen harcama (Arweave) | Ana ağ bütçe, terminal ve yazılı onay ister; ücretli ilk yüklemede yazıcı durur | T `services/arweave-writer/test/{config,funding}.test.mjs` | Bütçe bir harcama sınırı değildir (L27) |
| Bozuk ya da kötü niyetli bağımlılık | Kilit dosyaları, `cargo deny`, lisans denetimi; GitHub eylemleri commit özetiyle, araçlar ve imajlar SHA-256 ile sabit; npm kurulum betikleri adıyla izinli ya da kapalı | K `deny.toml`, `.github/workflows`, `scripts/tool-versions`; T `scripts/test/install-scripts.test.mjs` | Ön sürüm kütüphaneler (L24), npm zinciri (L20) |

### 4.10 Kuantum bilgisayar

İmzalar ML-DSA-65 (FIPS 204), anahtar değişimi hibrit ML-KEM-768 (FIPS 203), ispatlar hash tabanlıdır; protokol eliptik eğriye
güvenmez. Klasik kalan parçalar L23'de, ispatların yarılanmış kuantum bitleri [`security-levels.md`](security-levels.md)'dedir (BabyBear⁴ oy ispatı ~51, birleşik ispat ~45,
BabyBear⁸ ~65 kanıtlanabilir).

## 5. Bilinen sınırlar

### Gizlilik

- **L1. Rüşvet ve baskı direnci yok.** İmzalı fiş oyu gösterir; seçmen onu başkasına verebilir ya da vermeye zorlanabilir. Ayrıca N_e'yi
  bilen herkes sunucudan o oyun fişini alabilir (`POST /v1/ballots/status`).
- **L2. Oylar sunucuya açık gelir (karar S5.2).** Ağ geçidini, oylama sunucusunu ya da `voting` veritabanını işleten, oylama sürerken
  sayımı görebilir. Panelin kapalı tutması işletmeciyi değil, paneli kullananı bağlar.
- **L3. Oyların zamanı dolaylı olarak kalabilir.** Veritabanı zaman tutmaz ama varış sırasını (`ballots.seq`) tutar. İsteğe bağlı metrikler
  açıksa (`make metrics-up`) Prometheus sayaçları 5 saniyede bir okur ve 7 gün saklar. İkisini birlikte gören, her oyun geldiği anı ~5
  saniyelik aralıkla bulabilir. PostgreSQL'in işlem günlüğü (WAL) de işlem zamanı taşır. Ağ kaydıyla birleşirse kimliğe yaklaştırır.
- **L4. Trafik analizi.** Aktarıcı ile ağ geçidi işbirliği yaparsa ya da biri aktarıcının iki yanını izlerse IP adresi oya bağlanabilir;
  rastgele bekleme bunu yalnızca bulanıklaştırır. Bu repoda ikisini tek işletmeci çalıştırır. İstek boyu ispat profilini belli eder.
- **L5. Oylama sunucusu tek başına, zamana bakarak eşleştirebilir.** Açık veriler (oylama listesi, ağaçlar, resimler, sonuç) aktarıcıdan
  geçmez; onları sunan servis indirenin IP adresini görür. Cihaz oy verirken N_e'yi aktarıcıdan sorar, oylama ağacını **doğrudan** indirir,
  ispatı üretir, oyu aktarıcıdan gönderir; ağaçtan ve oydan önce 0–10 s rastgele bekler (`apps/voter-web/src/core/flow.mjs`). O sırada az
  kişi oy veriyorsa ele geçirilmiş bir sunucu, ağacı indiren IP adresini kısa süre sonra gelen oyla eşleştirebilir. e-Devlet'te uygunluk
  ağacı ile izin isteği arasında aynı bağ vardır (IP ↔ C_e). Servisler IP adresi kaydetmez; sınır, kötü niyetli işletmeci içindir. Koddan
  çıkarıldı, denenmedi. Açık duran sayfa sayım sırasında ve takvimin bir saati geçince kendiliğinden de sorar; bir oylama sürerken onun için
  sormaz ve ne zaman soracağını cihazın yaptıkları belirlemez (`apps/voter-web/src/core/journey.mjs`).
- **L6. Cihazdaki kayıt PIN kadar güçlüdür.** Kayıt kopyalanırsa 8 haneli bir sayı en çok 10⁸ Argon2id denemesiyle bulunur. Yanlış PIN
  beklemesi yalnızca uygulamanın içinde geçerlidir.
- **L7. `s` sızarsa oy da açığa çıkar.** `s`'den N_e, N_e'den yayımlanan listedeki oy bulunur; oylama açıksa ilk varan geçerli oy sayılır.
  `s` ve 24 kelime kaybolursa oy verilemez; kurtarma yoktur. Doğrulama bağlantısındaki N_e tarayıcı geçmişinde kalabilir.
- **L8. Uygulamayı sunan site ve tarayıcı güvenilirdir.** Biri ele geçirilirse PIN, `s` ve oy korunmaz.
- **L9. Panelde bir tarayıcı eklentisi görüneni değiştirebilir.** En güvenli imza yolu terminaldeki `admin-cli sign`'dır.
- **L10. Gizlilik kalıcı değil, hesaplamaya dayalıdır.** Oy ispatları ve liste Arweave'de silinemez. Hash'ler ya da ispatın gizleme (hiding)
  payı ileride kırılırsa kimlik–K kaydıyla birlikte eski oylar açığa çıkabilir (BabyBear⁴'te taahhüt tuzu ~123,6 bit).
- **L11. Küçük gruplar.** e-Devlet 5'ten küçük sayıları gizler, ama tek gizli hücre toplamdan çıkarılarak bulunabilir. Oy birliğiyle biten bir
  oylama herkesin oyunu gösterir.

### Sonuç ve doğrulama

- **L12. e-Devlet'e güvenilir.** Kimin uygun olduğuna o karar verir. Kötü niyetli bir e-Devlet kendi ürettiği K'leri ekleyip oy kullanabilir;
  uygunluk listesi kimlik taşımadığı için dışarıdan görülmez. Repodaki e-Devlet bir taklittir ve K'nin parmak izini gösteren bir ekranı yoktur.
- **L13. Oylama sürerken bağımsız kayıt yok.** N_e listesi zincire kapanıştan sonra toplu yazılır. Düşürülen oy ancak liste yayımlanınca fişle
  yakalanır; hiç kabul edilmeyen oy kanıtlanamaz. Canlı sözleşme denetimi gelecek çalışmadır.
- **L14. Doğrulayıcı yalnızca yönetimin anahtarını sabitler.** e-Devlet'in ve sunucunun anahtarlarını imzalı bildirgeden okur ve parmak izlerini
  göstermez. Yönetim e-Devlet'in yerine kendi anahtarını yazarsa seçmen cihazları bildirgeyi reddeder, ama bağımsız doğrulayıcı fark etmez.
- **L15. Zincir kaydının sınırı.** Sözleşmeler ispat doğrulamaz, kurumun yazdığını değişmez biçimde saklar. Düğümün cevabının zincirin kendisi
  olduğu kanıtlanmaz; düğüm kaydı saklayabilir ya da eskisini gösterebilir, yönetimin imzasını uyduramaz. Listenin olay kayıtları (event log)
  düğümlerce silinebilir. BabyBear⁸'de Ethereum'da ispat yoktur; hiç oy yoksa iki profilde de ispat yoktur.
- **L16. Sıralama anahtarı 62 bit (yalnızca BabyBear⁴).** Birleştirme N_e'leri 62 bitlik bir anahtarla sıralar. Anlaşan iki uygun seçmen, kayıt
  kapanmadan ~2³¹ hash ile anahtarları çakışan iki sır bulup kaydederse birleştirme durur ve seçim sonuçlanmaz. Çift oy ya da yanlış sonuç
  doğmaz. Koddan çıkarıldı, denenmedi; düzeltmesi devre değişikliği ister.
- **L17. Birleştirmenin devre içi doğrulayıcısında açık bir düzeltme var** (Plonky3-recursion PR #484). Yalnızca birleşik ispata bakan denetimi
  etkiler. Önerilen yol tam yeniden sayımdır ([`proof-profiles.md`](proof-profiles.md)).
- **L18. Anket toplamlarında oylama sunucusuna güvenilir;** anket sonucun parçası değildir.
- **L19. Aynı N_e ile neredeyse aynı anda gelen iki oydan** hangisinin önce numara alacağı ağa bağlıdır.

### Erişilebilirlik

- **L20. Beş servis `voting` veritabanına aynı rolle bağlanır:** oylama sunucusu, doğrulama işçisi, birleştirici, yönetim API'si ve npm zinciri
  büyük olan `arweave-writer`. Biri ele geçirilirse oyları açık okuyabilir ve satırları değiştirebilir ya da silebilir. İmza öncesi yeniden
  sayım yanlış sonucu engeller; gizlilik (L2) ve erişilebilirlik kaybını engellemez.
- **L21. Bağlantı sınırı dinleyici başınadır, adres başına değil.** Tek adresten gelen bağlantı seli başkalarını bekletebilir. Herkese açık `GET`
  uçlarında hız sınırı yoktur. Aynı IP adresini paylaşan seçmenler (CGNAT) aktarıcının sınırını da paylaşır.
- **L22. Durma noktaları.** Kimliği bilinen birinin e-Devlet kaydı, yanlış parolalarla en çok 15 dakikalık beklemelere sokulabilir. Yönetim kökü
  imzalamazsa oylama açılmaz, sonucu imzalamazsa seçim bitmez. İşçisini her seferinde çökerten bir iş sonsuza kadar yeniden denenir; başarısız
  bir doğrulama işi, panelden yeniden kuyruğa alınana kadar kapanışı bekletir.

### Kriptografi ve kütüphaneler

- **L23. Klasik kalan parçalar.** TLS sertifikaları ve Ethereum (secp256k1), Solana (Ed25519) hesapları eliptik eğridir. Bunlara içerik için
  güvenilmez, ama kuantum bilgisayarla cüzdan ele geçirilebilir ve sunucu taklit edilebilir. ML-KEM bilmeyen TLS istemcisi X25519 kullanır.
- **L24. Ön sürüm ve taslak parçalar.** Plonky3 `0.9.0-rc.2`, Plonky3-recursion bir git commit'i, `libcrux-ml-dsa` 0.0.13; X-Wing ve
  HPKE'nin ML-KEM kullanımı IETF taslağıdır. alloy'un getirdiği `crypto-bigint` 0.5 için RUSTSEC-2026-0387 istisnası vardır (`deny.toml`).
  `arweave-writer`'ın npm zincirinde yaması olmayan iki uyarı kalır: `bigint-buffer` (açık yalnızca C kodunda; o derlenmez) ve `elliptic`
  (yalnızca ECDSA imzasında; yazıcı Ed25519 ile imzalar).
- **L25. Hedefin altındaki bitler.** BabyBear⁴ oy ispatı 101,5 tahmini (72,9 kanıtlanabilir), birleşik ispat 90,2 (74,0): 128 bit hedefinin altında.
  BabyBear⁸ 129,8 kanıtlanabilir; profilin geneli 128'dir. ePrint 2026/306'nın Poseidon2'nin 32 genişliğine etkisi doğrulanmadı.
- **L26. FIPS 140-3 modül doğrulaması yoktur;** uyum algoritma düzeyindedir. STARK, FRI ve Poseidon2 için NIST standardı yoktur.

### Para ve ağlar

- **L27. Harcama kaydının boşlukları.** `ARWEAVE_MAINNET_MAX_AR` ana ağı açan bir anahtardır, harcama sınırı değildir; orada ücretli yükleme
  yapılmaz (kredili cüzdan reddedilir, bayt sınırı gönderimden önce durdurur). Gönderimden sonra ama
  kayıttan önce çöken yüklemenin kredisi ve geri dönen (reverted) Ethereum işleminin ücreti veritabanına yazılmaz.
- **L28. Ana ağda uçtan uca seçim yapılmadı;** eksikler [`mainnet-runbook.md`](mainnet-runbook.md)'dedir.

### Kapsam

- **L29.** PostgreSQL bağlantısı TLS'sizdir; veritabanı servislerle aynı makinede olmalıdır.
- **L30.** 1.024'ten çok seçmen ve eşzamanlı birden çok seçim denenmedi; telefon desteklenmez.

## 6. Kurulum koşulları

Yukarıdaki önlemler ancak şu koşullarda geçerlidir:

1. `APP_ENV` `dev` olmamalı: geliştirme profili doğrudan erişime, türetilmiş anahtarlara ve hız sınırı muafiyetine izin verir.
2. Aktarıcı ile ağ geçidini birbirinden bağımsız iki işletmeci çalıştırmalı.
3. Yönetim anahtarı servislerin çalıştığı makinede durmamalı; açık anahtarın parmak izi bağımsız bir kanaldan yayımlanmalı.
4. Dışarıya açık dinleyicilerin önünde adres başına bağlantı sınırı koyan bir güvenlik duvarı ya da ters vekil (reverse proxy) olmalı; açık
   dosya sınırı (`ulimit -n`) 1.024'ün rahatça üstünde olmalı.
5. Gerçek bir seçimde Prometheus kapalı kalmalı ya da okuma aralığı çok uzatılmalı (L3).
6. Seçmen uygulaması ve doğrulayıcı, derlenmiş dosyalardan hesaplanan güvenlik başlıklarıyla (`apps/voter-web/scripts/headers.mjs`,
   `apps/verifier-web/scripts/headers.mjs`) sunulmalı.
7. Sonuç, tam yeniden sayımla denetlenmeli: `verifier-cli election … --admin-key <dosya> --recount`.

## 7. Güvenlik incelemesi (2026-12-23)

Oy sahteciliğine, çift oya ya da sır sızıntısına yol açan bir şey bulunmadı. Bulgular ve kararlar [`decisions.md`](decisions.md)'de ("Faz 15").

| # | Önem | Bulgu | Dayanak | Durum |
|---|---|---|---|---|
| 1 | yüksek | İspatın satır sayısı denetlenmiyordu: tek bir seçmen birleştirmeyi durdurabilirdi | denendi; servislerdeki etkisi koddan | düzeltildi (PR #57) |
| 2 | orta | 62 bitlik sıralama anahtarı | koddan | bilinen sınır (L16) |
| 3 | orta | Bağlantı ve gövde süresi sınırı yoktu | koddan | düzeltildi (PR #57); kalan: L21 |
| 4 | düşük | Metrikler ile varış sırası birlikte oyun zamanını verir | koddan | bilinen sınır (L3) |
| 5 | düşük | Oylama sunucusu fişin özel anahtarını gereksiz okuyordu | koddan | düzeltildi (PR #57) |
| 6 | düşük | İki yanlış kod yorumu | koddan | düzeltildi (PR #57) |
| 7 | düşük | Beş servis aynı veritabanı rolünü kullanıyor | koddan | bilinen sınır (L20) |
| 8 | düşük | Doğrulayıcı e-Devlet anahtarını sabitlemiyor ve göstermiyor | koddan | bilinen sınır (L14); düzeltmesi sonraya bırakıldı |
| 9 | orta | Oylama ağacı doğrudan indiriliyor: sunucu IP adresini zamanla oya eşleyebilir | koddan | bilinen sınır (L5) |

---

## English summary

**Unaudited research code. Do not use it in a real election.** Report vulnerabilities through GitHub's private vulnerability reporting
("Report a vulnerability" in the Security tab); if the button is missing, open an issue without details and ask for a private channel.

**Basis.** The code was read layer by layer on 2026-12-23 (`c05f942`). This was an internal review: no independent audit, penetration test or
formal verification. In the tables above, **T** names an automated test and **K** marks what was only confirmed by reading the code.

**What is protected.** Ballot secrecy, the voter's secret, the correctness of the result (eligible voters only, at most one vote each),
individual and universal verifiability, and the signing keys. No request carries an identity or an IP address together with a vote: e-Devlet
knows identities but no votes, the relay knows IP addresses but no contents, the gateway and the voting server see votes without the sender.
Two indirect ways remain (L4, L5). Every counted ballot has a published proof, the administration recounts all of them before it signs, and
anyone can repeat the recount.

**Main known limits.**
- No resistance to bribery or coercion: the signed receipt shows the vote (L1).
- The gateway, the voting server and its database see votes in the clear, so their operators can follow the count during voting (L2).
- Relay and gateway together, or an observer of both sides of the relay, can link an IP address to a vote (L4).
- The voting tree is downloaded directly, seconds before the ballot goes through the relay: when few people vote, a malicious voting server
  could match the two by time (L5, inferred from the code, not tested).
- With the optional metrics on, scraped counters and the stored arrival order give each ballot's time within about 5 seconds (L3).
- e-Devlet is trusted for eligibility (L12), and the independent verifier takes its key from the manifest the administration signed (L14).
- A ballot dropped during voting is caught only after the list is published; an outright refusal cannot be proven (L13).
- BabyBear⁴ only: two colluding voters could stop the aggregation, without a double vote or a wrong result (L16, inferred from the code, not
  tested); the pinned recursion library has an open upstream fix (L17); its proofs are below 128 bits (101.5 and 90.2 conjectured).
- TLS certificates and blockchain accounts are elliptic-curve based (L23); several libraries are pre-releases (L24).
- Ballot secrecy is computational, not everlasting: the published proofs cannot be deleted (L10).
