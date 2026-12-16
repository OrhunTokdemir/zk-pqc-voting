# Seçmen uygulamasının ekranları

Tarayıcı testinin çektiği görüntüler (2026-12-16, Faz 9). Oylama, hesap, kelimeler ve numaralar deneme verisidir.
Uygulama: [`apps/voter-web`](../../apps/voter-web/README.md). Arayüz Türkçe ve İngilizcedir.

Yeniden çekmek için (bütün ekranlar, iki dilde):

```bash
make wasm-pkg voter-web && cargo build --locked -p zk-pqc-voting-devtool --example voter_fixture
SCREENSHOTS=/tmp/ekranlar node --test apps/voter-web/browser/screens.test.mjs
```

## 1. İlk açılış

Cihazda yeni bir gizli değer üretilir ya da 24 kelimeyle eskisi geri yüklenir.

<img src="01-welcome.png" alt="İlk açılış ekranı" width="600">

## 2. Kurtarma kelimeleri

Gizli değerin tek yedeği. Kâğıda yazılır ya da dosya olarak indirilir; sonraki ekranda üç kelime sorulur.

<img src="02-recovery-words.png" alt="Kurtarma kelimeleri ekranı" width="600">

## 3. PIN belirleme

Gizli değer cihazda bu PIN ile şifrelenir. Kolay tahmin edilen PIN'ler reddedilir.

<img src="03-pin.png" alt="PIN belirleme ekranı" width="600">

## 4. e-Devlet ile kayıt

Deneme benzetimi (mock): yalnızca TEST- hesaplarıyla çalışır. Kimlik yalnızca bu adımda kullanılır.

<img src="04-register.png" alt="e-Devlet ile kayıt ekranı" width="600">

## 5. Parmak izi onayı

Seçmen, kaydedilen anahtarın bu cihazın anahtarı olduğunu denetler.

<img src="05-fingerprint.png" alt="Parmak izi onayı ekranı" width="600">

## 6. Oylama listesi

Yalnızca seçim yönetiminin imzası doğrulanan oylamalar görünür.

<img src="06-elections.png" alt="Oylama listesi ekranı" width="600">

## 7. Hazırlık tamam

Cihaz, kimliği açıklamadan seçmen olduğunu ispatladı; oylama başlayınca oy verilebilir.

<img src="07-prepared.png" alt="Hazırlık tamam ekranı" width="600">

## 8. Oy verme

Adaylar ve boş oy seçeneği.

<img src="08-choose.png" alt="Oy verme ekranı" width="600">

## 9. Seçimin onayı

Oy gönderildikten sonra değiştirilemez.

<img src="09-confirm.png" alt="Seçimin onayı ekranı" width="600">

## 10. Oy fişi

Sunucunun imzaladığı fiş, gönderilen oyla karşılaştırılır ve cihazda şifreli saklanır.

<img src="10-receipt.png" alt="Oy fişi ekranı" width="600">

## 11. Sonuç

İmzası doğrulanan sayım, katılım ve yayın bilgisi. Seçmene oyunu listede denetlemesi hatırlatılır.

<img src="11-result.png" alt="Sonuç ekranı" width="600">

## 12. Ayarlar

PIN değiştirme ve kurtarma kelimelerini yeniden görme.

<img src="12-settings.png" alt="Ayarlar ekranı" width="600">

## 13. Kilit ekranı

Uygulama her açılışta ve 10 dakika boşta kalınca PIN ister; çok sayıda yanlış denemede bekletir.

<img src="13-unlock.png" alt="Kilit ekranı ekranı" width="600">

## 14. 24 kelimeyle geri yükleme

Cihaz değişince ya da PIN unutulunca kullanılır.

<img src="14-restore.png" alt="24 kelimeyle geri yükleme ekranı" width="600">

## 15. Başka bir oy sayıldıysa

Aynı gizli değerle başka bir cihazdan oy verilmişse seçmen uyarılır.

<img src="15-other-ballot.png" alt="Başka bir oy sayıldıysa ekranı" width="600">
