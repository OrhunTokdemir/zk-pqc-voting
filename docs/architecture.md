# Mimari

> ⚠️ **Denetlenmemiş araştırma kodu. Gerçek bir seçimde kullanmayın.**

Bu belge sistemin parçalarını, aralarındaki güven sınırlarını ve bir oylamanın baştan sona nasıl işlediğini anlatır. Kod 2026-12-23'te
(`ebdb2f7`) okunarak yazıldı. Ayrıntılar kendi belgelerindedir ve burada yinelenmez:

| Konu | Belge |
|---|---|
| Uç noktalar, sınırlar, portlar | [`api.md`](api.md) |
| Tablolar ve ER diyagramları | [`database.md`](database.md) |
| Tehditler, önlemler, bilinen sınırlar (L1–L30) | [`SECURITY.md`](SECURITY.md) |
| Güvenlik düzeyleri ve standartlar | [`security-levels.md`](security-levels.md) |
| İki ispat profili | [`proof-profiles.md`](proof-profiles.md) |
| Adım adım kullanım | [`USER_GUIDE.md`](USER_GUIDE.md) |

**İçindekiler:** [1. Bir bakışta](#1-sistem-bir-bakışta) · [2. Bileşenler](#2-bileşenler) · [3. Aktörler](#3-aktörler) ·
[4. Güven sınırları](#4-güven-sınırları) · [5. Veriler](#5-veriler) · [6. Aşamalar](#6-seçimin-aşamaları) · [7. Akışlar](#7-akışlar) ·
[8. İki profil](#8-iki-ispat-profili) · [9. İşler ve hatalar](#9-işler-ve-hata-durumları) · [10. Kod haritası](#10-kod-haritası)

## 1. Sistem bir bakışta

Seçmenin cihazı bir gizli değer üretir ve iki sıfır bilgi ispatı (zero-knowledge proof) verir: önce "uygun seçmenlerden biriyim", sonra
"hazırlananlardan biriyim, oyum geçerli". Kimliği yalnızca e-Devlet bilir, oyu yalnızca oylama tarafı görür; ikisini bağlayan değer
cihazdan çıkmaz. Sonuç, oylamanın hiçbir servisine sorulmadan Arweave ve Ethereum'daki kayıtlardan doğrulanır.

```mermaid
flowchart TB
  subgraph device["Seçmenin bilgisayarı"]
    voter["Seçmen uygulaması<br/>voter-web"]
  end
  subgraph path["Kimliksiz yol (OHTTP)"]
    relay["Aktarıcı<br/>relay-mock"]
    gateway["Ağ geçidi<br/>ohttp-gateway"]
  end
  subgraph gov["e-Devlet (taklit)"]
    edevlet["edevlet-mock"]
    edb[("edevlet<br/>veritabanı")]
  end
  subgraph voting["Oylama tarafı"]
    server["Oylama sunucusu<br/>voting-server"]
    vdb[("voting veritabanı<br/>ve iş kuyruğu")]
    worker["Doğrulama işçisi<br/>verifier-worker"]
    aggregator["Birleştirici<br/>aggregator"]
    writer["Arweave yazıcı<br/>arweave-writer"]
    adminapi["Yönetim API'si<br/>admin-api"]
  end
  subgraph office["Yönetimin bilgisayarı"]
    admincli["admin-cli ve panel<br/>(imza anahtarı burada)"]
  end
  subgraph public["Açık kayıtlar"]
    arweave[("Arweave")]
    ethereum[("Ethereum")]
  end
  verifier["Bağımsız doğrulayıcı<br/>verifier-web, verifier-cli"]

  voter -->|"şifreli istekler"| relay --> gateway
  gateway -->|"izin isteği"| edevlet
  gateway -->|"taahhüt, oy, anket"| server
  voter -->|"kayıt ve uygunluk ağacı, doğrudan"| edevlet
  voter -->|"açık veriler, doğrudan"| server
  server -->|"uygunluk ağacı"| edevlet
  edevlet --- edb
  server --- vdb
  vdb --- worker
  vdb --- aggregator
  vdb --- writer
  vdb --- adminapi
  admincli -->|"taslaklar, sonuç dosyaları"| adminapi
  admincli -->|"imzalı içerik"| server
  admincli -->|"imzalı içerik"| edevlet
  writer --> arweave
  aggregator --> ethereum
  arweave --> verifier
  ethereum --> verifier
```

## 2. Bileşenler

Portlar [`api.md`, "Portlar"](api.md#11-portlar) tablosundadır.

### Servisler (`services/`)

| Servis | İşi | İmzası ya da özel anahtarı |
|---|---|---|
| `edevlet-mock` | Kimlikli kayıt; kesimde uygunluk ağacını kurup imzalar; izin (permit) imzalar. Kimlikli ve kimliksiz istekleri ayrı portlarda dinler | e-Devlet'in ML-DSA anahtarı |
| `relay-mock` (aktarıcı) | Şifreli isteği ağ geçidine iletir. IP adresini görür, içeriği göremez | – |
| `ohttp-gateway` (aynı klasörde, ayrı program) | İsteği açar, izinli yola iletir. İçeriği görür, seçmenin IP adresini göremez | OHTTP özel anahtarı |
| `voting-server` | Oylamaları yayımlar, taahhüt ve oy alır, aşamaları ilerletir, oylama ağacını dondurur | – (fişin anahtarına dokunmaz) |
| `verifier-worker` | Her taahhüdü ve oyu doğrular, hangi oyun sayılacağına karar verir, fişi imzalar | Oylama sunucusunun ML-DSA anahtarı |
| `aggregator` | Oy ispatlarını birleştirir (BabyBear⁴) ya da tek tek yeniden doğrular (BabyBear⁸); imzalı sonucu Ethereum'a yazar | Ethereum hesabı |
| `arweave-writer` (Node.js) | Kuyruktaki açık kayıtları Turbo ya da yerelde ArLocal üzerinden Arweave'e yükler | Solana hesabı |
| `admin-api` | Panelin verileri, taslaklar, sonuç dosyaları, başarısız işler. Hiçbir şey imzalamaz | – |

e-Devlet ve aktarıcı bu projede **taklittir** (mock): gerçek e-Devlet'e bağlanılmaz, aktarıcı ile ağ geçidini gerçekte ayrı kurumlar
işletmelidir.

### Uygulamalar (`apps/`)

| Uygulama | Kullanan | İşi |
|---|---|---|
| `voter-web` | Seçmen | Kayıt, hazırlık, oy, fiş, sonuç, anket. Statik dosyalar; gizli değer ve ispatlar bir Web Worker'daki WebAssembly'dedir |
| `admin-cli` | Yönetim | İmza aracı. İçeriği kendi ayarlarıyla denetler, gösterir, imzalar; `panel` komutu paneli yalnızca bu bilgisayarda sunar |
| `admin-web` | Yönetim | Panelin sayfaları. `admin-cli` sunar; özel anahtar tarayıcıya girmez |
| `verifier-web`, `verifier-cli` | Herkes | Bağımsız doğrulama. Hiçbir servise sorulmaz |
| `setup-ui` | Kuran kişi | Sırların girildiği yerel sayfa |
| `devtool` | Geliştirici | Sahte seçmenlerle bütün bir oylama, ölçüm ve rapor |

### Dış sistemler

| Sistem | Ne için | Yerelde |
|---|---|---|
| PostgreSQL | İki ayrı veritabanı ve iş kuyruğu | Docker |
| Arweave (Turbo üzerinden) | Bütün açık kayıtlar: bildirge, ağaçlar, oy ispatları, liste, sonuç | ArLocal |
| Ethereum | Sonuç paketi ve sayılan oyların N_e kaydı | Anvil |

Sözleşmeler ([`contracts/src`](../contracts/src)): `SSTORE2Store` büyük veriyi parçalar hâlinde saklar, `ProofRegistry` sonuç paketini,
`NullifierRegistry` N_e kaydını tutar. Kayıt bir kez yazılır; yönetici yetkisi yoktur. **Sözleşmeler ispat doğrulamaz**, yazılanı
değişmez biçimde saklar.

## 3. Aktörler

| Aktör | Yapar | Yapamaz |
|---|---|---|
| Seçmen | Kaydolur, hazırlanır, oy verir, oyunu listede arar | Oyunu değiştirmek, iki kez saydırmak |
| e-Devlet | Kimin uygun olduğuna karar verir, kimliksiz izin imzalar | Bir iznin ya da oyun kime ait olduğunu görmek |
| Seçim yönetimi | Bildirgeyi, oylama kökünü ve sonucu imzalar; hazırlığı erken bitirebilir | İmzaladığı bildirgeyi değiştirmek |
| Aktarıcının işletmecisi | Seçmenin IP adresini gizler | İsteğin içeriğini görmek |
| Oylama tarafının işletmecisi | Servisleri, veritabanını ve cüzdanları çalıştırır | Yönetim ya da e-Devlet adına imza atmak |
| Doğrulayan (herkes) | Sonucu açık kayıtlardan yeniden kurar | – |

"Yapamaz" sütunu, tarafların anlaşmadığını varsayar. Anlaşmaların ve ele geçirilmiş servislerin sonuçları:
[`SECURITY.md`, 4. bölüm](SECURITY.md#4-saldırganlar-ve-tehditler).

## 4. Güven sınırları

```mermaid
flowchart LR
  subgraph z1["Seçmenin cihazı"]
    s["gizli değer s"]
  end
  subgraph z2["Kimliği bilen taraf"]
    ed["e-Devlet<br/>kimlik ve K"]
  end
  subgraph z3["IP adresini gören taraf"]
    rl["Aktarıcı"]
  end
  subgraph z4["Oyu gören taraf"]
    gw["Ağ geçidi"]
    vs["Oylama servisleri<br/>C_e, N_e, oy"]
  end
  subgraph z5["İmza yetkisi"]
    ad["Yönetimin bilgisayarı"]
  end
  subgraph z6["Kimseye güvenmeyen taraf"]
    vr["Doğrulayıcı"]
  end
  s -->|"K, kimlikle"| ed
  s -->|"şifreli zarf"| rl
  rl -->|"içerik kapalı"| gw
  gw --> vs
  gw -->|"C_e, kimliksiz"| ed
  s -.->|"açık veriler doğrudan: IP adresi görünür (L5)"| vs
  ad -->|"imza"| vs
  vs -->|"Arweave ve Ethereum"| vr
```

Dört ayrım sistemin temelidir:

1. **Kimlik ile oy ayrı veritabanlarındadır.** Kimlik ↔ K bağı yalnızca `edevlet` veritabanındadır; `voting` rolü ona bağlanamaz.
2. **IP adresi ile içerik ayrı ellerdedir.** Aktarıcı adresi, ağ geçidi içeriği görür.
3. **İmza yetkisi servislerin dışındadır.** Yönetimin özel anahtarı yalnızca `admin-cli` sürecindedir.
4. **Doğrulayan servislere güvenmez.** Yalnızca yönetimin ML-DSA açık anahtarını sabitler; öteki anahtarları, sözleşmeleri ve yayıncıyı o
   anahtarla imzalı bildirgeden okur.

**Açık kalan bağ (L5).** Açık veriler aktarıcıdan geçmez; onları sunan servis indirenin IP adresini görür. Uygulama açılınca oylama listesi,
oylama açılınca aday resimleri, **oydan hemen önce de oylama ağacı** oylama sunucusundan doğrudan indirilir. Ağaç isteği, aynı N_e'yi
taşıyan iki aktarıcı isteğinin (önceki oyu sorma ve oyu gönderme) arasındadır. Kötü niyetli bir oylama sunucusu, o sırada az kişi oy
veriyorsa, IP adresini zamana bakarak oyla eşleştirebilir. Rastgele bekleme (0–10 s) bunu zorlaştırır, kaldırmaz. Açık duran sayfa sayım sırasında ve
takvimin bir saati geçince listeyi ve yayın durumunu kendiliğinden de sorar; oylama sürerken sormaz. e-Devlet'te uygunluk ağacı
ile izin isteği arasında aynı bağ vardır (IP ↔ C_e). Bu, bilinen sınır olarak bırakıldı.

Bir sınır daha: oylama tarafındaki beş servis veritabanına aynı rolle bağlanır (L20); biri ele geçirilirse ötekilerin verisi de açıktır.

Kimin tam olarak neyi gördüğü: [`SECURITY.md`, "Kim neyi görür"](SECURITY.md#3-kim-neyi-görür).

## 5. Veriler

H, Poseidon2 özetidir; her kullanım kendi alan etiketini (domain tag) taşır, etiketler burada adıyla yazıldı
([`crates/core/src/derive.rs`](../crates/core/src/derive.rs)). `e` oylama kimliğidir. `s`'den türeyen değerler alan elemanlarına çevrilmiş `s` ile
hesaplanır.

| Değer | Nasıl oluşur | Kim görür | Nerede kalır |
|---|---|---|---|
| **s**, gizli değer | Cihazda 32 rastgele bayt; yedeği 24 kelime | Yalnızca cihaz | Cihazda, PIN'den türetilen anahtarla şifreli (Argon2id, AES-256-GCM) |
| **K**, kayıt anahtarı | H(s, `REGISTRATION`) | e-Devlet, kimlikle birlikte | `edevlet` veritabanı |
| Uygunluk yaprağı | H(K, e, `ELIGIBILITY`) | Herkes, kimliksiz | Uygunluk ağacı |
| **C_e**, taahhüt (commitment) | H(s, e, `COMMITMENT`) | e-Devlet ve oylama tarafı kimliksiz; ağaçla herkes | Oylama ağacı |
| İzin (permit) | e-Devlet'in C_e üzerindeki imzası | Oylama tarafı; ağaçla herkes | Oylama ağacı |
| **N_e**, oy numarası (nullifier) | H(s, e, `NULLIFIER`) | Oylama tarafı; kapanıştan sonra herkes | Oy listesi, Ethereum kaydı, fiş |
| Oy | Seçmenin seçimi | Ağ geçidi, oylama tarafı; kapanıştan sonra herkes, N_e ile | Oy listesi, fiş |
| 1. ispat | "s'den türeyen yaprak uygunluk ağacında, C_e aynı s'den" | e-Devlet, oylama tarafı | Yayımlanmaz |
| 2. ispat | "C_e'm oylama ağacında, N_e aynı s'den, oy aralıkta" | Oylama tarafı; kapanıştan sonra herkes | Arweave |
| Fiş (receipt) | Sunucunun (N_e, oy) üzerindeki imzası | Seçmen; N_e'yi bilen herkes sunucudan alabilir (L1) | Cihazda şifreli; isteyen dosya olarak indirir |

- **N_e, K'den değil s'den türer.** e-Devlet bütün K'leri bilir; N_e K'den türeseydi kimin ne oy verdiğini yayımlanan listeden bulurdu.
- **Aynı s her oylamada aynı N_e'yi verir**, bu yüzden ikinci oy sayılmaz. Farklı oylamaların N_e'leri birbirine bağlanamaz, çünkü `e` farklıdır.
- Birinci ispatın açık girdilerinde yaprak ve K yoktur, ikincisinde C_e yoktur. Hazırlanan cihaz ile oy arasındaki bağı bu keser.
- BabyBear⁸ profili aynı `s`'den daha geniş değerler türetir (32 yerine 60 bayt). Kayıtta iki profilin K'si birlikte gönderilir.

## 6. Seçimin aşamaları

Aşamaları oylama sunucusunun zamanlayıcısı ilerletir
([`services/voting-server/src/scheduler.rs`](../services/voting-server/src/scheduler.rs), 2 saniyede bir bakar). Takvimin beş saati imzalı
bildirgededir ve değiştirilemez.

```mermaid
stateDiagram-v2
  state "Kayıt (registration)" as registration
  state "Hazırlık (preparation)" as preparation
  state "Oylama (voting)" as voting
  state "Sayım (counting)" as counting
  state "Sonuçlandı (final)" as final

  [*] --> registration: yönetim bildirgeyi imzaladı
  registration --> preparation: kayıt kesimi geçti, uygunluk ağacı alındı
  preparation --> preparation: süre bitti, oylama ağacı donduruldu
  preparation --> voting: oylama kökü imzalı ve başlangıç saati geldi
  voting --> counting: bitiş saati geçti, bekleyen oy kalmadı
  counting --> counting: ispatlar birleştirildi, yönetim sonucu imzaladı
  counting --> final: Ethereum ve Arweave yazımı tamam
  final --> [*]
```

| Geçiş | Koşul | Koşul sağlanmazsa |
|---|---|---|
| Kayıt → hazırlık | Kesim geçti; e-Devlet'in imzalı ağacı alındı ve denetlendi | Sunucu yeniden dener; hazırlık gecikir, bitişi değişmez |
| Ağacın dondurulması | Hazırlık bitti (ilan edilen ya da imzalı erken saat), bekleyen taahhüt yok | Doğrulanmayı bekleyen iş bitene kadar beklenir |
| Hazırlık → oylama | Yönetim oylama kökünü imzaladı, başlangıç saati geldi | İmza gecikirse oylama geç açılır; bitişi yine ilan edilen saattir |
| Oylama → sayım | Bitiş geçti, bekleyen oy yok | Başarısız doğrulama işi, panelden yeniden kuyruğa alınana kadar bekletir (L22) |
| Sayım → sonuçlandı | Sonuç imzalı, zincir yazımı tamam, bütün öğeler Arweave'de | Sonuç imzasız ya da yazım eksikse oylama "sayım"da kalır |

Erken bitirme yalnızca ağacın dondurulmasını öne çeker; oylama yine ilan edilen saatte açılır.

## 7. Akışlar

Diyagramlardaki "aktarıcı" okları OHTTP'dir: istek cihazda ağ geçidinin anahtarıyla şifrelenir ve sabit boyutlara doldurulur. Ağ geçidinin
anahtarını yönetim imzalar; imza doğrulanmazsa cihaz hiçbir şey göndermez. Cihaz her kimliksiz istekten ve her ağaç indirmesinden önce
0–10 s rastgele bekler; diyagramlarda yalnızca ağaçtan önceki bekleme gösterildi.

### 7.1 Oylamanın kurulması

```mermaid
sequenceDiagram
  actor A as Yönetim
  participant P as admin-cli ve panel
  participant I as Yönetim API'si
  participant E as e-Devlet
  participant S as Oylama sunucusu
  participant W as Arweave yazıcı

  A->>P: ad, adaylar, ölçütler, takvim, ispat profili
  P->>I: taslağı kaydet
  I-->>P: oylama kimliği
  P->>I: taslağı al
  P->>P: kendi ayarlarıyla karşılaştır (anahtarlar, ağlar)
  P-->>A: imzalanacak içerik
  A->>P: onay
  P->>P: bildirgeyi ML-DSA ile imzala
  P->>E: imzalı bildirge
  P->>S: imzalı bildirge ve aday resimleri
  S->>W: bildirge kuyruğa (jobs)
  W->>W: Arweave'e yükle ve geri oku
```

e-Devlet önce gelir: yalnızca birine ulaşırsa aynı imza yeniden gönderilerek tamamlanır, iki servis de elindekini kabul eder. Hazırlığın erken
bitirilmesi aynı yolu izler.

### 7.2 Kayıt

```mermaid
sequenceDiagram
  actor V as Seçmen
  participant D as Seçmenin cihazı
  participant E as e-Devlet (kimlikli port)

  V->>D: yeni gizli değer
  D->>D: s üret, 24 kelimeyi göster, PIN ile şifrele
  V->>D: deneme kimliği ve parola
  D->>E: kimlik, parola, K (iki profil için)
  E->>E: parolayı denetle, K'yi kimliğe bağla
  E-->>D: imzalı kayıt belgesi
  D->>D: imzayı ve K'yi denetle
  D-->>V: K'nin parmak izi
  V->>D: e-Devlet hesabındakiyle aynı
```

Kimlik yalnızca bu adımda geçer. Seçmen anahtarını kesime kadar değiştirebilir. Taklit e-Devlet'in parmak izini gösteren bir ekranı yoktur; son
karşılaştırma gerçek bir kurulumda anlam taşır (L12).

### 7.3 Hazırlık

```mermaid
sequenceDiagram
  participant D as Seçmenin cihazı
  participant R as Aktarıcı ve ağ geçidi
  participant E as e-Devlet (kimliksiz port)
  participant S as Oylama sunucusu
  participant K as Doğrulama işçisi

  Note over E,S: kesimde e-Devlet ağacı kurar, sunucu alır
  D->>D: 0–10 s rastgele bekle
  D->>E: uygunluk ağacı (doğrudan)
  E-->>D: imzalı kök ve yapraklar
  D->>D: ağacı denetle, 1. ispatı üret
  D->>R: C_e ve 1. ispat
  R->>E: izin isteği
  E->>E: ispatı doğrula, C_e'yi imzala
  E-->>D: izin (aktarıcı üzerinden)
  D->>R: C_e, izin, 1. ispat
  R->>S: taahhüt
  S->>K: verify_commitment işi
  K->>K: izni ve ispatı doğrula
  K-->>S: kabul ya da ret
  S-->>D: karar (aktarıcı üzerinden)
```

Hazırlık bitince sunucu kabul edilen C_e'leri sıralayıp **oylama ağacını** dondurur. `admin-cli` ağacı indirir, her yapraktaki e-Devlet iznini
denetler, kökü yeniden hesaplar; yönetim kökü imzalar. İmzadan sonra yalnızca bu ağaçtakiler oy verebilir.

### 7.4 Oy verme

```mermaid
sequenceDiagram
  actor V as Seçmen
  participant D as Seçmenin cihazı
  participant R as Aktarıcı ve ağ geçidi
  participant S as Oylama sunucusu
  participant K as Doğrulama işçisi

  V->>D: seçim ve onay
  D->>R: bu N_e ile oy var mı
  R->>S: durum sorgusu
  S-->>D: yok
  D->>D: 0–10 s rastgele bekle
  D->>S: oylama ağacı (doğrudan, L5)
  S-->>D: yönetim imzalı kök, C_e'ler ve izinler
  D->>D: imzaları denetle, kendi C_e'ni bul, 2. ispatı üret
  D->>D: oyu şifreli kaydet
  D->>R: N_e, oy, 2. ispat
  R->>S: oy
  S->>K: verify_ballot işi
  K->>K: ispatı doğrula, sayılacak oya karar ver
  K->>K: fişi sunucunun anahtarıyla imzala
  D->>R: karar soruluyor
  R->>S: durum sorgusu
  S-->>D: imzalı fiş
  D->>D: fişi gönderdiği oyla karşılaştır, sakla
```

- Aynı N_e ile gelen **ilk geçerli** oy (en küçük sıra numarası) sayılır. Geçersiz ispat N_e'yi tüketmez; sonraki oylar reddedilir.
- Oy gönderilmeden önce kaydedilir. Bağlantı koparsa cihaz önce sunucuya sorar, gerekirse aynı oyu yeniden gönderir; iki kez sayılmaz.
- Karar kısa sürede çıkarsa ilk yanıtla gelir; çıkmazsa cihaz aralıklarla sorar.

### 7.5 Sayım ve birleştirme

```mermaid
sequenceDiagram
  actor A as Yönetim
  participant S as Oylama sunucusu
  participant W as Arweave yazıcı
  participant G as Birleştirici
  participant P as admin-cli

  S->>S: oylamayı kapat, oyları N_e'ye göre sırala
  S->>W: her oy ispatı ve oy listesi
  W-->>S: hepsi Arweave'de
  S->>G: aggregate işi
  alt BabyBear⁴
    G->>G: grupları ispatla, ikişer ikişer birleştir
    G->>G: tek birleşik ispat
  else BabyBear⁸
    G->>G: her oy ispatını tek tek doğrula
  end
  G->>S: imzasız sonuç (results tablosu)
  A->>P: sonucu incele
  P->>P: sonuç klasörünü indir, her oy ispatını yeniden doğrula
  P-->>A: sayılar ve denetimler
  A->>P: onay
  P->>S: imzalı sonuç
```

Yönetim sonucu görmeden önce bilgisayarı bütün oy ispatlarını yeniden doğrular (tam yeniden sayım, full recount). Birleştirici yanlış bir sonuç
üretirse imza aşamasında durur.

### 7.6 Yayın

```mermaid
sequenceDiagram
  participant S as Oylama sunucusu
  participant G as Birleştirici
  participant C as Ethereum sözleşmeleri
  participant W as Arweave yazıcı

  S->>G: chain_write işi (sonuç imzalandı)
  G->>C: sonuç paketi (SSTORE2Store, ProofRegistry)
  G->>C: N_e kaydı (NullifierRegistry), sonra kapat
  G->>C: geri oku
  C-->>G: yazılanlar
  G->>G: bayt bayt karşılaştır
  G->>W: aynı paket, varsa ara katman ispatları
  W-->>S: hepsi Arweave'de
  S->>S: oylamayı sonuçlandır
```

| Kayıt | Arweave | Ethereum |
|---|---|---|
| Bildirge, uygunluk ağacı, oylama ağacı, varsa erken bitiş | ✓ | – |
| Sayılan her oyun ispatı ve oy listesi | ✓ | – |
| Sonuç paketi: imzalı sonuç; BabyBear⁴'te birleşik ispatla | ✓ | ✓ |
| Ara katman ispatları (yalnızca BabyBear⁴, birden çok grup varsa) | ✓ | – |
| Sayılan N_e'ler (BabyBear⁸'de SHA-256 özetleri) | listede | ✓ |

100.000 bayttan büyük kayıt parçalara bölünür, yanına bir dizin konur. Sepolia yazımları oylama başına onaylanan harcama sınırında durur ve
yönetimi bekler. **Ana ağa hiçbir servis kendiliğinden yazmaz** ([`mainnet-runbook.md`](mainnet-runbook.md)).

### 7.7 Bağımsız doğrulama

```mermaid
sequenceDiagram
  actor H as Doğrulayan
  participant V as Doğrulayıcı
  participant A as Arweave ağ geçidi
  participant E as Ethereum düğümü

  H->>V: oylama kimliği (yönetimin açık anahtarı ayarda)
  V->>A: bu kimliğin kayıtları
  A-->>V: bildirge, ağaçlar, oy listesi, paket
  V->>V: bildirgenin imzası sabit anahtarla
  V->>V: ağaçların kökleri, imzaları, izinler
  V->>E: sonuç paketi ve N_e kaydı
  E-->>V: yazılanlar
  V->>V: iki kopya aynı mı, sonuç listeyle aynı mı
  V->>A: her oy ispatı (tam yeniden sayım)
  A-->>V: ispatlar
  V->>V: ispatları doğrula, oyları yeniden say
  V-->>H: geçerli, geçersiz ya da eksik
  H->>V: fiş ya da doğrulama bağlantısı (isteğe bağlı)
  V->>V: N_e'yi indirilen listede ara
  V-->>H: oyunuz listede
```

- Okunamayan kayıt "denetlenemedi" sayılır, hiçbir zaman "geçti" sayılmaz.
- Kendi oyunu aramak yereldir; N_e hiçbir isteğe konmaz.
- **Tam yeniden sayım iki profilde de önerilen yoldur**, BabyBear⁸'de zorunludur. Birleşik ispatın matematiğini yalnızca `verifier-cli`
  denetler; web sayfası onun yerine yeniden sayar.

Oylama sonuçlanınca sayılan oyun sahibi **ankete** (oyum doğru sayıldı ya da itiraz) yanıt verebilir. Yanıt aktarıcıdan geçer ve o oyun
sahibinin üretebileceği yeni bir ispat taşır. Yalnızca toplamlar yayımlanır; sonucun parçası değildir (L18).

## 8. İki ispat profili

Profili yönetim oylamayı kurarken seçer; imzalı bildirgede yazar.

```mermaid
flowchart TB
  subgraph narrow["BabyBear⁴ ve birleştirme (varsayılan)"]
    direction TB
    n1["Oy ispatları<br/>her biri yaklaşık 121 KB"] --> n2["Grup ispatları<br/>en çok 32 oy"]
    n2 --> n3["İkişer ikişer birleştirme"]
    n3 --> n4["Tek birleşik ispat"]
    n4 --> n5["Ethereum: imzalı sonuç,<br/>birleşik ispat, N_e listesi"]
  end
  subgraph wide["BabyBear⁸, birleştirmesiz"]
    direction TB
    w1["Oy ispatları<br/>her biri yaklaşık 403 KB"] --> w2["Her ispat tek tek<br/>yeniden doğrulanır"]
    w2 --> w3["Sayım"]
    w3 --> w4["Ethereum: imzalı sonuç,<br/>SHA-256(N_e) kaydı; ispat yok"]
  end
  n1 -.-> r["Arweave'deki oy ispatlarından<br/>tam yeniden sayım"]
  w1 -.-> r
```

| | BabyBear⁴ | BabyBear⁸ |
|---|---|---|
| Ne kazandırır | Ethereum'a yazılabilecek tek bir ispat | En az 128 bit **kanıtlanabilir** sağlamlık |
| Bedeli | Bilinen sınır: oy ispatı 101,5, birleşik ispat 90,2 bit (tahmini) | Doğrulayan her oyun ispatını indirir |
| Değerlerin boyu (K, C_e, N_e) | 32 bayt | 60 bayt |
| Yeniden sayım | Önerilir | Zorunlu |

Sayıların dayanağı ve seçimin gerekçesi: [`proof-profiles.md`](proof-profiles.md).

## 9. İşler ve hata durumları

Servisler birbirini HTTP ile çağırmak yerine `voting` veritabanındaki `jobs` kuyruğunu kullanır. Bir iş, onu doğuran değişiklikle aynı
veritabanı işleminde (transaction) kuyruğa girer; biri olmadan öteki kaydedilmez.

| İş | Kim ekler | Kim yapar |
|---|---|---|
| `verify_commitment` | Oylama sunucusu, taahhüt gelince | Doğrulama işçisi |
| `verify_ballot` | Oylama sunucusu, oy gelince | Doğrulama işçisi |
| `arweave_upload` | Oylama sunucusu ve birleştirici, açık kayıt oluşunca | Arweave yazıcı |
| `aggregate` | Oylama sunucusu, bütün oy ispatları Arweave'e çıkınca | Birleştirici |
| `chain_write` | Oylama sunucusu, sonuç imzalanınca | Birleştirici |

- Beş denemede bitmeyen iş `failed` olur, panelde "Başarısız işler"de görünür ve oradan yeniden kuyruğa alınır.
- Sepolia harcama sınırında duran iş panelde onay bekler; onaylanınca kaldığı yerden sürer.
- Bütün adımlar yinelenebilir: aynı bildirge, taahhüt, oy ya da imzalı sonuç ikinci kez gelirse yeni kayıt oluşmaz.

Bir oyun durumları:

```mermaid
stateDiagram-v2
  [*] --> pending: oy alındı
  pending --> verified: ispat geçerli, bu N_e'nin ilk geçerli oyu
  pending --> rejected: ispat geçersiz ya da N_e zaten sayıldı
  verified --> stored: ispatı Arweave'de
  stored --> grouped: sonuca girdi
  grouped --> final: oylama sonuçlandı
  final --> [*]
  rejected --> [*]
```

Hata kodları: [`api.md`](api.md#2-hata-kodları). Metrikler: [`METRICS.md`](METRICS.md).

## 10. Kod haritası

Rust kütüphaneleri (`crates/`):

```mermaid
flowchart BT
  core["core<br/>türler, türetme, ağaç"]
  pq["pq-crypto<br/>ML-DSA, Argon2id, AES-GCM"]
  circuits["circuits<br/>STARK devreleri"]
  ohttp["ohttp<br/>şifreli zarf"]
  api["api<br/>istek türleri, denetimler"]
  verify["verify<br/>bağımsız doğrulama"]
  wasm["wasm<br/>seçmenin cihazı"]
  vwasm["verify-wasm<br/>doğrulayıcı sayfası"]
  chain["chain<br/>Ethereum"]
  db["db<br/>göçler, kuyruk"]

  circuits --> core
  core --> pq
  api --> core
  api --> ohttp
  verify --> api
  verify --> circuits
  wasm --> api
  wasm --> circuits
  vwasm --> verify
  chain --> core
  db --> api
```

Ok "kullanır" demektir; yalnızca ana bağımlılıklar gösterildi. Ayrıca `config` ayarları okur, `net` TLS ve HTTP sunumunu, `metrics` ölçüm
adlarını verir.

| Ne arıyorsunuz | Nerede |
|---|---|
| Değerlerin türetilmesi | `crates/core/src/derive.rs` |
| Bildirge | `crates/core/src/manifest.rs` |
| Seçmen ispatlarının devreleri | `crates/circuits/src/voter.rs` |
| Birleştirme devreleri | `crates/circuits/src/aggregate.rs`, `merge.rs` |
| Cihazın adım sırası | `apps/voter-web/src/core/flow.mjs` |
| Aşamalar | `services/voting-server/src/scheduler.rs` |
| Oy kararı ve fiş | `services/verifier-worker/src/lib.rs` |
| Birleştirme ve yeniden sayım işi | `services/aggregator/src/worker.rs`, `recount.rs` |
| İmza öncesi denetimler | `apps/admin-cli/src/flow.rs`, `sign.rs` |
| Bağımsız denetimlerin sırası | `crates/verify/src/election.rs` |
| Arweave kayıt türleri | `crates/api/src/publication.rs` |
| Testler | [`TESTS.md`](TESTS.md) |
