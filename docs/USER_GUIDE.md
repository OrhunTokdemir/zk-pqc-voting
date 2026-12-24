# Kullanım kılavuzu

> ⚠️ **Denetlenmemiş araştırma kodu. Gerçek bir seçimde kullanmayın.** e-Devlet bu projede bir taklittir: gerçek kimlik bilgisi girmeyin.

| Siz | Bölüm |
|---|---|
| Yalnızca denemek istiyorsunuz | [2. Beş adımda denemek](#2-beş-adımda-denemek) |
| Seçmensiniz | [3. Seçmen](#3-seçmen) |
| Oylamayı yönetiyorsunuz | [4. Yönetici](#4-yönetici) |
| Sonucu denetliyorsunuz | [5. Doğrulayan](#5-doğrulayan) |
| Sistemi kuruyorsunuz | [6. Kuran kişi](#6-kuran-kişi) |
| Bir şey ters gitti | [7. Sorun giderme](#7-sorun-giderme) |

Sistemin nasıl çalıştığı: [`architecture.md`](architecture.md). Neyi korumadığı: [`SECURITY.md`](SECURITY.md#5-bilinen-sınırlar).

## 1. Terimler

| Terim | Anlamı |
|---|---|
| Gizli değer | Cihazınızda üretilen ve cihazdan çıkmayan sayı. Oy hakkınız ona bağlıdır |
| 24 kelime | Gizli değerin tek yedeği |
| Parmak izi | Bir anahtarın kısa özeti; iki yerde aynı mı diye bakılır |
| Hazırlık | Kim olduğunuzu söylemeden seçmen olduğunuzu ispatladığınız dönem. **Hazırlanmayan oy veremez** |
| Bildirge (manifest) | Oylamanın yönetimce imzalanan içeriği: adaylar, takvim, ölçütler |
| N_e (nullifier) | Oyunuzun numarası. Kimliğinizi göstermez; oyunuzu listede bununla bulursunuz |
| Fiş (receipt) | Sunucunun "bu numarayla bu oyu saydım" diyen imzalı belgesi |

## 2. Beş adımda denemek

`make demo`, bütün bir oylamayı kendi bilgisayarınızda canlandırır. Seçmenler uydurmadır, ağlar yereldir, para harcanmaz (isterseniz
[deneme ağlarına da yazar](#64-gerçek-ağlar)). Önce
[gerekenleri kurun](#61-gerekenler).

1. Terminalde `make demo` çalıştırın. Tarayıcıda <http://127.0.0.1:3004> açılır. İlk seferde programlar derlenir.
2. Sahte seçmen sayısını (2–64) ve süreyi seçin. Yönetimin işini de yapmak isterseniz **Ben yapacağım**'ı işaretleyin.
3. **Sahte oylamayı başlat**'a basın.
4. **Seçmen olarak aç** ile seçmen uygulamasına geçin, sayfada yazan deneme kimliği ve parolasıyla
   [kayıt kapanmadan](#31-kayıt) kaydolun. Katılmak isteğe bağlıdır.
5. Oylama bitince **Doğrulayıcıda aç** ile sonucu denetleyin. **Durdur ve her şeyi kapat** her şeyi kapatır.

<img src="screens/demo.png" alt="Sahte oylama sayfası: seçmen sayısı, imzaları kimin atacağı, ispat profili ve süre" width="600">

"Ben yapacağım"ı seçtiyseniz: **Yönetici olarak aç** ile panele geçin, yeni oylamayı kurun (takvim **Hızlı deneme** olarak hazır gelir)
ve sayfada seçtiğiniz ispat profilinin aynısını seçin. Sahte seçmenler yalnızca o profildeki ilk oylamaya katılır.

Üç imza sizindir: oylamanın yayını, **oylama kökü** ve sonuç. Son ikisinin zamanı gelince sahte oylama sayfası sarı bir kutuyla uyarır; oylama
kökünü imzalamadan oylama başlamaz.

<img src="screens/demo-sign.png" alt="Sahte oylama sayfası: oylama kökünü şimdi imzalayın uyarısı" width="600">

## 3. Seçmen

Masaüstü tarayıcısında dört iş yaparsınız: **kaydolmak, hazırlanmak, oy vermek, oyunuzu denetlemek**. İlk üçünün son saati vardır; oylamanın
sayfasında **Adımlar** başlığında, sizin nerede olduğunuzla birlikte yazar. Sarı ve "Sıra sizde" yazan adım sizi bekler.

### 3.1 Kayıt

1. **Yeni gizli değer oluştur**'a basın.
2. **24 kelimeyi saklayın:** kâğıda yazın ya da dosya olarak indirin. Uygulama üçünü sorar.
   - Cihazı kaybeder ya da PIN'i unutursanız başka yol yoktur.
   - Kelimeleri bilen biri yerinize oy verebilir ve oyunuzu görebilir. İndirilen dosya şifreli değildir.
3. **PIN belirleyin** (en az 8 karakter). PIN sıfırlanamaz.
4. **e-Devlet ile kaydolun.** Yalnızca `TEST-` ile başlayan deneme hesapları çalışır.
5. **Parmak izini karşılaştırın.** e-Devlet hesabınızda görünenle aynıysa onaylayın. Taklit e-Devlet'in böyle bir ekranı yoktur; denemede
   uygulamanın gösterdiğini onaylamanız yeterlidir.

<img src="screens/02-recovery-words.png" alt="24 kurtarma kelimesi ve indirme düğmesi" width="480">
<img src="screens/05-fingerprint.png" alt="Kaydedilen anahtarın parmak izi ve onay düğmeleri" width="480">

Bu kimlikte başka bir anahtar kayıtlıysa uygulama uyarır. Devam ederseniz eski cihazın anahtarı geçersiz olur.

### 3.2 Hazırlık

Kayıt kapandıktan sonra, hazırlık süresi içinde oylamayı açıp **Hazırlan**'a basın. Sayfa açık kalsın: gizliliğiniz için istekler rastgele birkaç
saniye bekletilir. Yarıda kalırsa **Hazırlığa devam et** kaldığı yerden sürdürür.

"Hazırsınız" yazısını görmeden sayfadan ayrılmayın. Yönetim hazırlığı erken bitirebilir; son güne bırakmayın.

<img src="screens/07-prepared.png" alt="Hazırlığın tamamlandığını söyleyen ekran" width="480">

### 3.3 Oy verme

1. Oylama başlayınca oylamayı açın, seçiminizi yapıp **Devam et**'e basın. Sayfa açıksa oylama başlayınca kendi değişir.
2. Onay ekranında seçiminizi yeniden okuyun. **Gönderilen oy değiştirilemez.**
3. **Oyumu gönder**'e basın ve "Oyunuz sayıldı" yazısını bekleyin. Sayfa bu sırada ne yaptığını ve kaç saniye sürdüğünü gösterir.
4. İsterseniz **Fişi indir** ile fişi saklayın. Fiş oyunuzu gösterir: kimseyle paylaşmayın.

<img src="screens/08-choose.png" alt="Adaylar ve boş oy seçeneği" width="480">
<img src="screens/18-sending.png" alt="Oy gönderilirken: biten bölümler, süreleri ve süren bölüm" width="480">
<img src="screens/10-receipt.png" alt="Oy fişi: sayılan oy ve oy numarası" width="480">

Bağlantı koparsa yeniden oturum açıp **Fişi al**'a basın. Aynı oy yeniden gönderilir, iki kez sayılmaz.

| Uyarı | Ne demek |
|---|---|
| "Bu N_e ile başka bir oy sayıldı" | Gizli değerinizi taşıyan başka bir cihaz daha önce oy vermiş. Siz yapmadıysanız kelimeleriniz ele geçmiş olabilir: yönetime bildirin |
| "Resim doğrulanamadı" | Sunucunun gönderdiği resim imzalı olanla aynı değil. Adayın adına bakarak oy verebilirsiniz |
| "Bu oylamanın bildirgesi değişmiş" | **Oy vermeyin** ve yönetime bildirin |

### 3.4 Sonuç ve oyunuzu denetlemek

Oylama kapanınca sayfa sayımı kendiliğinden izler: kaç oy ispatının yüklendiğini, sonra sırada ne olduğunu yazar. Bir şeye basmanız gerekmez;
sayfayı kapatırsanız sayım yine sürer.

<img src="screens/19-count.png" alt="Sayım sürerken: biten adımlar, yüklenen oy ispatlarının çubuğu" width="480">

Sonuç açıklanınca oylamanın sayfasında **Sonucu gör**'e basın. Bağlantı ve anket oylamanın kendi sayfasında da vardır.

1. **Oyumu doğrulayıcıda denetle** bağlantısı [doğrulayıcıyı](#5-doğrulayan) kendi oy numaranızla açar. Numara sunuculara gönderilmez, ama
   tarayıcı geçmişinde kalabilir.
2. Sonra **ankete** yanıt verin: "Evet, doğru sayıldı" ya da "Hayır, itiraz ediyorum". İlk yanıt geçerlidir. İtiraz ederseniz fiş dosyanızı
   saklayın.

<img src="screens/11-result.png" alt="Sonuç ekranı: oyların dağılımı, denetleme bağlantısı ve anket" width="480">

### 3.5 Cihaz ve PIN

- Uygulama her açılışta ve 10 dakika işlem yapılmayınca (sayımı izlerken de) PIN ister. Beşinci yanlış PIN'den sonra bekletir: önce 30 saniye, sonra her seferinde iki
  katı, en çok bir saat.
- **Cihaz değiştirmek ya da PIN'i unutmak:** yeni cihazda **24 kelimem var, geri yükle**. Aynı kelimeler aynı oy hakkını taşır; sayılan
  oylarınızın fişleri **Verilmiş oyu ara** ile geri alınabilir.
- Uygulama aynı anda tek sekmede çalışır.

## 4. Yönetici

Panel bir web sitesi değildir: `admin-cli` onu yalnızca kendi bilgisayarınızda açar. Özel anahtarınız tarayıcıya girmez.

### 4.1 Paneli açmak

```bash
make panel
```

Terminal parolanızı sorar, sonra iki dakika geçerli, bir kez kullanılan bir bağlantı yazar ve tarayıcıyı açar. **Parolanızı yalnızca terminale
yazın;** panel hiçbir zaman parola sormaz.

İmza anahtarı 15 dakika imza atılmazsa bellekten silinir. Panelden bakmaya devam edebilirsiniz; yeniden imzalamak için terminalde Enter'a basın.
`make demo`'nun deneme anahtarı parolasızdır; o silinmez ve parola sorulmaz.

<img src="screens/panel-home.png" alt="Panelin ana sayfası: uyarılar, imza bekleyenler ve sıradaki tarihler" width="640">

Ana sayfa sıranın sizde olduğu işleri gösterir.

### 4.2 Yeni oylama

**Yeni oylama** dört adımdır:

1. **Ad ve adaylar.** Adaylar pusulada bu sırayla görünür. En az iki seçenek gerekir (boş oy da sayılır).
2. **Seçmenler.** Yaş aralığı, iller, en çok seçmen sayısı (en fazla 1.024) ve **ispat profili**:

   | Profil | Ne zaman |
   |---|---|
   | BabyBear⁴ (varsayılan) | Sonucun Ethereum'da tek bir ispatla durması isteniyorsa |
   | BabyBear⁸ | Yüksek kanıtlanabilir güvenlik isteniyorsa; her denetleyen bütün oy ispatlarını indirir |

   Fark: [`proof-profiles.md`](proof-profiles.md).
3. **Takvim.** Hazır bir takvimden başlayın ya da beş saati kendiniz yazın. Hazırlık ile oylama arasında **ara bırakın**: oylama kökünü o arada
   imzalarsınız.
4. **Özet.** **Taslağı oluştur** henüz hiçbir şey yayımlamaz.

<img src="screens/panel-new-election.png" alt="Yeni oylamanın ilk adımı: ad, adaylar ve resimleri" width="640">
<img src="screens/panel-schedule.png" alt="Takvim adımı: beş saat" width="640">

### 4.3 Üç imza

| İmza | Ne zaman | İmzalamazsanız |
|---|---|---|
| **Bildirge** | Taslak hazır olunca, kayıt için son andan önce | Oylama yayımlanmaz; son an geçerse taslak kullanılamaz |
| **Oylama kökü** (voting root) | Hazırlık bitince, oylama başlamadan | Oylama açılmaz; geç imzalarsanız geç açılır, bitişi değişmez |
| **Sonuç** | Oylama kapanıp sayım hazır olunca | Sonuç ilan edilmez |

Her imzada **İncele ve imzala**'ya basın. `admin-cli` içeriği indirir, kendi bilgisayarınızda denetler ve gösterir. Sonuçta bütün oy
ispatlarını yeniden doğrular; bu birkaç dakika sürebilir. Okuyup onaylayın; onay 5 dakika geçerlidir. **Hiçbir imza geri alınamaz.**

<img src="screens/panel-sign-result.png" alt="Sonucun imzadan önce gösterilen içeriği ve yapılan denetimler" width="640">

Aynı işi terminalden de yapabilirsiniz; pencere komutu gösterir (`admin-cli sign …`). Tarayıcı eklentileri görüneni değiştirebildiği için en
güvenli yol budur.

**Dördüncü imza,** seçim başına değil, ağ geçidinin anahtarı içindir: `admin-cli sign ohttp-keys`. Varsayılan geçerliliği 30 gündür; süresi
dolunca seçmen uygulaması hiçbir şey göndermez.

### 4.4 Hazırlığı erken bitirmek

Herkes hazırlandıysa oylamanın sayfasında **Hazırlığı erken bitir**'i kullanın. Yeni bitişe kadar hazırlanmayanlar oy **veremez**. Oylamanın
başlangıcı değişmez, karar bir kez verilir.

### 4.5 Canlı izleme

Oylamanın sayfasındaki **Canlı izleme** her adımın durumunu gösterir: kayıt, hazırlık, imzalar, oylama, yüklemeler, sayım, Ethereum yazımı ve ilan. Süren
adımda ne yapıldığı, kaçta kaçının bittiği, ne kadar sürdüğü ve tahmin edilebiliyorsa kalan süre yazar. Altındaki **Olay akışı** ne olduğunu saatiyle sıralar.
Sayfa kendini yeniler. 30 dakika hiçbir şeye basmazsanız oturum kapanır; iş yine sürer, paneli yeniden açınca kaldığı yeri görürsünüz.

<img src="screens/panel-live.png" alt="Canlı izleme: adımlar, süren sayımın çubuğu ve kalan süresi, altında saatli olaylar" width="640">

| İşaret | Anlamı |
|---|---|
| Yeşil onay | Bitti |
| Dönen halka | Sürüyor |
| Kesik çizgili daire | Sırası gelmedi |
| Sarı | Sizi bekliyor (imza ya da harcama onayı) ya da dış servis yanıt vermiyor; yazıcı kendiliğinden yeniden dener |
| Kırmızı | Beş kez denendi ve durdu; **Başarısız işleri aç**'a basın |

Sayım, bütün oy ispatları Arweave'e yüklenince başlar. En uzun bölümü oy gruplarının ispatıdır; o sırada bilgisayar yoğun çalışır.

### 4.6 Sonuç ve yayın

İmzadan sonra sonuç Ethereum'a ve Arweave'e yazılır; bitince oylama "Sonuçlandı" olur. İmzasız sayım **Resmî olmayan sayım** diye gösterilir.
Resmî sonucu CSV (yalnızca tablo) ya da JSON (imzanızla) olarak indirebilirsiniz.

<img src="screens/panel-result.png" alt="Resmî sonuç: oylar, katılım, anket ve indirme düğmeleri" width="640">

### 4.7 Öteki sayfalar

| Sayfa | Ne için |
|---|---|
| Raporlar | Bir oylamanın katılımı, zincir işlemleri, yüklemeleri ve maliyeti |
| Denetim kaydı | Panelde ve sunucuda yapılan işlemler |
| Cüzdanlar | Yayını ödeyen hesapların bakiyesi. Özel anahtar burada yoktur ve buradan girilmez |
| Anahtarlar | Açık anahtarların parmak izleri. Yönetim anahtarı sizinkinden farklıysa **hiçbir şey imzalamayın** |
| Başarısız işler | Beş kez denenip bitmeyen işler. Nedenini giderip **Yeniden dene**'ye basın |

Sepolia'ya yazım, izin verilen harcamada durursa oylamanın sayfasında **Sepolia harcaması** kutusu çıkar; onaylarsanız kaldığı yerden sürer.

## 5. Doğrulayan

Doğrulayıcı oylamanın hiçbir servisine sormaz; bütün servisler kapalıyken de çalışır. Güvendiği tek şey yönetimin açık anahtarıdır. **Bu
anahtarın parmak izini, yönetimin başka bir yoldan duyurduğuyla karşılaştırın** ("Bu sayfanın ayarları").

### 5.1 Tarayıcıda

1. Oylama kimliğini ya da seçmen uygulamasındaki bağlantıyı yapıştırıp **Denetle**'ye basın.
2. **Tam yeniden sayım** her oyun ispatını tek tek doğrular. 10 MB'a kadar kendiliğinden başlar; daha büyükse düğmesine basın.
3. Kendi oyunuz için bağlantıyla gelin ya da `receipt.json` dosyanızı seçin. Dosya sayfada okunur, gönderilmez; cevap alanın
   hemen altında çıkar. "Başka bir oylamanın" derse fişi o oylamanın sayfasından yeniden indirin.

<img src="screens/verifier-valid.png" alt="Doğrulayıcı: sonuç doğrulandı, denetimlerin listesi" width="560">

| Sonuç | Anlamı |
|---|---|
| **Sonuç doğrulandı** | Bütün kayıtlar tutarlı, her oyun ispatı geçerli |
| **Kayıtlar tutarlı, oyların ispatları henüz denetlenmedi** | Tam yeniden sayımı başlatın |
| **Tam denetlenemedi** | Yanlış bir şey yok, ama bir kayıt okunamadı. Sonra yeniden deneyin |
| **Sonuç bu kayıtlarla doğrulanamıyor** | En az bir kayıt yanlış; hangisi olduğu listede |

Denetimlerin altındaki kısa teknik ayrıntılar İngilizcedir.

### 5.2 Komut satırında

```bash
cargo build --release --locked -p zk-pqc-voting-verifier-cli
export ETH_RPC_URL=…     # bir Ethereum düğümü
target/release/verifier-cli election <oylama kimliği> --admin-key <yönetimin açık anahtarı> --recount
```

`--receipt <dosya>` kendi oyunuzu da arar. Web sayfasından farkı, Ethereum'daki birleşik ispatı da denetlemesidir. Seçenekler ve çıkış kodları:
[`verifier-cli`](../apps/verifier-cli/README.md).

### 5.3 İtiraz

Sunucunun imzaladığı fiş "Aday A" diyor ama yayımlanan listede oy yok ya da farklıysa doğrulayıcı **İtiraz kanıtı** gösterir. Fiş dosyasını
saklayın: sunucunun kendi imzası kanıttır. Dosya oyunuzu gösterir; kime vereceğinize buna göre karar verin.

<img src="screens/verifier-dispute.png" alt="Doğrulayıcı: imzalı fişteki oy listede yok, itiraz kanıtı" width="560">

Fiş hiç gelmediyse bu yolla kanıtlanamaz ([L13](SECURITY.md#sonuç-ve-doğrulama)).

## 6. Kuran kişi

### 6.1 Gerekenler

Linux (x86-64), Docker (yalnızca PostgreSQL için), Node.js 24 ya da üstü, Rust (sürüm `rust-toolchain.toml`'dan gelir), Foundry 1.10.1 ve en az
40 GB boş disk. Araç sürümleri [`scripts/tool-versions`](../scripts/tool-versions) dosyasında sabittir. Bir kez:

```bash
make install-tools                              # gitleaks, cargo-deny, wasm-bindgen… (SHA-256 ile denetlenir)
scripts/install-tools foundry                   # anvil, forge, cast (kurulu değilse)
npm ci                                          # Node paketleri
npm --prefix tools/arlocal ci --allow-git=all   # yerel Arweave
```

### 6.2 Yerel koşular

| Komut | Ne yapar |
|---|---|
| `make demo` | Tek sayfadan sahte oylama; yönetici ya da seçmen siz olabilirsiniz |
| `make e2e` | 8 sahte seçmenle bütün oylama, sonunda bağımsız doğrulama ve rapor |
| `make e2e-web ARGS=--manual` | Aynı oylama, bir seçmen de tarayıcıda sizsiniz |
| `make dev` | Yalnızca PostgreSQL, Anvil ve ArLocal |
| `make help` | Bütün hedefler |

`make demo` ve `make e2e` eksik geliştirme anahtarlarını kendileri üretir, `.env`'i açmaz ve kendi portlarını kullanır. Tek istisna:
`make demo`'da deneme ağı seçerseniz `.env`'deki ayarlar ve portlar kullanılır.

### 6.3 Anahtarlar ve ayarlar

Yerel denemeler için hiçbir sır girmeniz gerekmez.

| İş | Komut |
|---|---|
| Geliştirme anahtarları ve veritabanı parolaları | `make keys-dev` (`secrets/dev/`, izin 0600; var olanı sormadan değiştirmez) |
| Yönetimin gerçek anahtarı | `admin-cli keygen` (parolayla şifreli dosya) |
| Deneme ağlarının cüzdanları | `make setup-ui` |

`make setup-ui` yalnızca bu bilgisayarda açılan bir sayfadır. Kaydedilen sır bir daha gösterilmez, yalnızca adresi ve bakiyesi görünür. **İçinde
gerçek para olan bir hesabı kullanmayın** ve kurtarma kelimelerini hiçbir alana yazmayın.

<img src="screens/setup.png" alt="Kurulum sayfası: Sepolia cüzdanı, Solana cüzdanı, ağ seçimi ve koşuyu başlatma adımları" width="600">

`.env` ve `secrets/` git'e girmez. `make hooks` her commit'ten önce sır taraması yapan kancaları kurar.

### 6.4 Gerçek ağlar

**Tarayıcıdan (Sepolia, turbo-dev, Arweave ana ağı):** önce `make setup-ui` ile deneme cüzdanlarını girin. Sözleşmeler Sepolia'da kurulu değilse bir kez
`make deploy-contracts ARGS="--network sepolia"` çalıştırın. Sonra `make demo`'da:

1. **Kayıtlar gerçekten yazılsın mı?** altında Arweave için deneme servisini (turbo-dev) ya da ana ağı seçin, Ethereum'un deneme ağını (Sepolia) işaretleyin.
   Cüzdanlarınızın adresi ve bakiyesi görünür. Canlı bir ağ seçmezseniz her şey bu bilgisayarda kalır ve cüzdanlar açılmaz.
   turbo-dev seçiliyse sayfa önce onun çalışıp çalışmadığına bakar; çalışmıyorsa oylama başlamaz ve sayfa bunu söyler.
2. İspat profilini seçip başlatın. BabyBear⁴'te birleşik ispat Sepolia'ya yazılır; BabyBear⁸'de birleşik ispat yoktur, imzalı sonuç ve N_e'lerin
   özetleri yazılır.
3. Maliyet hesaplanınca sayfa sorar; kabul ediyorsanız **Evet, kabul ediyorum**'a basın. **10 dakika cevap vermezseniz oylama durur.**
4. Ücretsiz yükleme hakkı (cüzdan başına 100 MiB) biterse sayfa ücretli yükleme için yeniden sorar. Kredi terminalde `make turbo-dev-topup` ile
   alınır.
5. Sepolia harcama sınırına gelinirse yazım durur; panelde oylamanın **Sepolia harcaması** bölümünden izin verin.
6. Oylama kapanınca sayfa yüklenen oy ispatlarını sayar (ör. 37/44); sayım hepsi yüklenince başlar. turbo-dev bazen bir yüklemeye
   cevap vermez: aynı içerik birkaç saniye sonra yeniden gönderilir, bir şey yapmanız gerekmez.

<img src="screens/demo-networks.png" alt="Sahte oylama sayfası: deneme ağları işaretli, cüzdanların adresi ve bakiyesi" width="600">
<img src="screens/demo-question.png" alt="Sepolia'ya yazmadan önceki onay: tahmini maliyet, cüzdan ve Evet düğmesi" width="600">

Sepolia'ya yazılan silinemez; turbo-dev verileri yaklaşık üç gün durur. Doğrulayıcı yeni kayıtları birkaç dakika sonra görebilir.

**Arweave ana ağı kalıcıdır:** yazılan hiçbir şey silinemez ve herkes okuyabilir. Seçince:

- Oylama hazır adlarla kendiliğinden kurulur, sonuç Sepolia'ya yazılır, profil BabyBear⁴ olur. Siz seçmen olarak oy verebilirsiniz.
- Yalnızca ücretsiz hak kullanılır: cüzdan başına ömür boyu 10 MiB. Sayfa kalanını ve kaç sahte seçmenin sığdığını yazar. 8 seçmen en çok yaklaşık
  2,7 MB tutar. Turbo kredisi olan cüzdan kabul edilmez.
- Yazmadan önce sayfa ayrıca sorar: **Evet, kalıcı olarak yaz**. Yarıda durdurursanız yüklenen kısım kalır, kullanılan hak geri gelmez.
- Bitince rapor ve doğrulamak için gereken açık anahtar `reports/` altındaki yeni bir klasöre konur; sayfa yerini yazar.

<img src="screens/demo-permanent.png" alt="Sahte oylama sayfası: Arweave ana ağı seçili, kalıcılık uyarısı, kilitli seçenekler ve kalan ücretsiz hak" width="600">

- **Terminalden:** `make e2e-sepolia` ya da `make e2e-turbo-dev`. Komut maliyeti gösterir ve sorar; ölçüm raporu üretir.
- **Ethereum ana ağı:** orada uçtan uca bir seçim bugün mümkün değildir. Yapılabilenler, maliyetleri ve durma noktaları:
  [`mainnet-runbook.md`](mainnet-runbook.md).
- **Ayrı makinelere kurulum:** TLS, aktarıcı ile ağ geçidinin ayrı işletmecilerde olması ve öteki koşullar:
  [`SECURITY.md`, "Kurulum koşulları"](SECURITY.md#6-kurulum-koşulları). Hazır bir dağıtım paketi yoktur.

Uygulamaları derlemek ve sunmak: [`voter-web`](../apps/voter-web/README.md), [`verifier-web`](../apps/verifier-web/README.md),
[`admin-web`](../apps/admin-web/README.md). İzleme: `make metrics-up` ([`METRICS.md`](METRICS.md)).

## 7. Sorun giderme

| Belirti | Neden ve çözüm |
|---|---|
| "Hazırlık süresi bitti; bu cihaz hazırlanmadı" | Hazırlığı aynı 24 kelimeyle başka cihazda yapmadıysanız bu oylamada oy verilemez |
| "Bu oylamanın seçmen ağacında yoksunuz" | Ölçütlere uymuyorsunuz ya da kayıt kapandıktan sonra kaydoldunuz |
| "Uygulama başka bir sekmede açık" | Öteki sekmeyi kapatıp sayfayı yenileyin |
| "Tarayıcı deposuna yazılamadı" | Gizli pencere ya da dolu disk; normal pencerede açın |
| "Ağ geçidinin anahtarının süresi dolmuş" | Yönetim anahtarı yeniden imzalamalı (`admin-cli sign ohttp-keys … --replace`) |
| Panel "Oturum kapandı" diyor | Terminalde Enter'a basın, yeni bağlantıyı açın |
| Panel "İmza anahtarı kilitli" diyor | Terminalde Enter'a basıp parolayı yazın, düğmeye yeniden basın |
| "İmza yalnızca e-Devlet'e ulaştı" | Yeniden imzalayın; erken bitirmede aynı saatle |
| Oylama "Sayım"da bekliyor | Oylamanın sayfasındaki **Canlı izleme** hangi adımda olduğunu ve kimi beklediğini söyler |
| `port … is already in use` | Başka bir oylama ya da servis çalışıyor; onu kapatın |
| `ArLocal is not installed` | `npm --prefix tools/arlocal ci --allow-git=all` |
| `the Docker daemon is not reachable` | Docker'ı başlatın |
| Derleme disk yetersiz diye duruyor | 40 GB boş yer gerekir; `make clean-debug` geliştirme derlemesini siler (önce sorar) |

Güvenlik açığı bulduysanız: [`SECURITY.md`, "Açık bildirmek"](SECURITY.md#açık-bildirmek).
