# Ekran görüntüleri

Dört arayüzün 2026-12-23 ve 24'teki görünümü. Hepsi tarayıcı testlerinin uydurma verileriyle çekildi: oylama, hesap, kelimeler ve numaralar
gerçek değildir. Kullanımları [`USER_GUIDE.md`](../USER_GUIDE.md)'de adım adım anlatılır. Arayüzler Türkçe ve İngilizcedir.

## Seçmen uygulaması

[`apps/voter-web`](../../apps/voter-web/README.md)

| Dosya | Ekran |
|---|---|
| [`01-welcome.png`](01-welcome.png) | İlk açılış: yeni gizli değer ya da 24 kelimeyle geri yükleme |
| [`02-recovery-words.png`](02-recovery-words.png) | Kurtarma kelimeleri: gizli değerin tek yedeği |
| [`03-pin.png`](03-pin.png) | PIN belirleme; kolay tahmin edilen PIN reddedilir |
| [`04-register.png`](04-register.png) | e-Devlet ile kayıt (deneme benzetimi, yalnızca `TEST-` hesapları) |
| [`05-fingerprint.png`](05-fingerprint.png) | Kaydedilen anahtarın parmak izini onaylama |
| [`06-elections.png`](06-elections.png) | Oylama listesi: yalnızca imzası doğrulananlar |
| [`07-prepared.png`](07-prepared.png) | Hazırlık tamam |
| [`08-choose.png`](08-choose.png) | Oy verme; resmi olmayan adayda nötr bir çizim durur |
| [`09-confirm.png`](09-confirm.png) | Seçimin onayı |
| [`10-receipt.png`](10-receipt.png) | Oy fişi |
| [`11-result.png`](11-result.png) | Sonuç, yayın bilgisi ve anket |
| [`12-settings.png`](12-settings.png) | Ayarlar: PIN değiştirme, kelimeleri yeniden görme |
| [`13-unlock.png`](13-unlock.png) | Oturum açma |
| [`14-restore.png`](14-restore.png) | 24 kelimeyle geri yükleme |
| [`15-other-ballot.png`](15-other-ballot.png) | Aynı gizli değerle başka bir oy sayılmışsa uyarı |
| [`16-refused-picture.png`](16-refused-picture.png) | Resim imzalı özeti tutmuyorsa gösterilmez; oy verme durmaz |
| [`17-survey.png`](17-survey.png) | Ankette itiraz kaydedildi |
| [`18-sending.png`](18-sending.png) | Oy gönderilirken: işlemin bölümleri ve süreleri |
| [`19-count.png`](19-count.png) | Sayım sürerken adımlar ve yüklenen oy ispatları |

## Yönetim paneli

[`apps/admin-web`](../../apps/admin-web/README.md)

| Dosya | Ekran |
|---|---|
| [`panel-home.png`](panel-home.png) | Ana sayfa: uyarılar, imza bekleyenler, sıradaki tarihler |
| [`panel-new-election.png`](panel-new-election.png) | Yeni oylama: ad ve adaylar |
| [`panel-schedule.png`](panel-schedule.png) | Yeni oylama: takvim |
| [`panel-live.png`](panel-live.png) | Canlı izleme: sayım sürerken adımlar ve olay akışı |
| [`panel-sign-result.png`](panel-sign-result.png) | Sonuç imzalanmadan önce içerik ve denetimler |
| [`panel-result.png`](panel-result.png) | Resmî sonuç |

## Doğrulayıcı, sahte oylama ve kurulum

| Dosya | Ekran |
|---|---|
| [`verifier-valid.png`](verifier-valid.png) | Doğrulayıcı: sonuç geçerli, kendi oyunuz listede |
| [`verifier-dispute.png`](verifier-dispute.png) | Doğrulayıcı: imzalı fişteki oy listede yok (itiraz kanıtı) |
| [`demo.png`](demo.png) | `make demo`: sahte oylamanın başlangıcı |
| [`demo-networks.png`](demo-networks.png) | `make demo`: deneme ağları seçili, cüzdan bakiyeleri (uydurma) |
| [`demo-permanent.png`](demo-permanent.png) | `make demo`: Arweave ana ağı seçili, kalıcılık uyarısı ve kalan ücretsiz hak (uydurma) |
| [`demo-question.png`](demo-question.png) | `make demo`: Sepolia'ya yazmadan önceki onay |
| [`demo-sign.png`](demo-sign.png) | `make demo`: oylama kökünün imza zamanı uyarısı |
| [`setup.png`](setup.png) | `make setup-ui`: henüz hiçbir şey girilmemiş kurulum sayfası |

## Yeniden çekmek

Seçmen, panel ve doğrulayıcı testleri, `SCREENSHOTS` verilince her ekranı iki dilde kaydeder (dosya adları ve sıraları buradakinden
farklıdır):

```bash
make wasm-pkg voter-web verifier-web admin-web
cargo build --locked -p zk-pqc-voting-devtool --example voter_fixture
cargo build --locked -p zk-pqc-voting-verify --features aws-lc --example records_fixture
SCREENSHOTS=/tmp/ekranlar/secmen node --test apps/voter-web/browser/screens.test.mjs
SCREENSHOTS=/tmp/ekranlar/panel node --test apps/admin-web/browser/screens.test.mjs
SCREENSHOTS=/tmp/ekranlar/dogrulayici node --test apps/verifier-web/browser/verify.test.mjs
```

- `panel-new-election`, `panel-live`, `panel-sign-result` ve `panel-result` aynı sahte sunucuya (`apps/admin-web/browser/fake.mjs`) daha sade adlar
  verilerek ayrıca çekildi; testinkiler zararlı metin denemeleri içerir.
- `demo` ve `setup` tek kullanımlık bir betikle, boş ve geçici bir klasörde çekildi. Kurulum sayfasının görüntüsü gerçek ayarlarla
  alınmaz.
- `18-sending` saati işleyen bir tarayıcıda ayrıca çekildi; testlerde saat durur, bütün süreler 0 görünür.
- Dosyalar 256 renge indirilerek küçültüldü.
