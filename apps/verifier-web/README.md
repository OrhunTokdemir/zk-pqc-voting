# Doğrulayıcı sayfası (`apps/verifier-web`)

Bir oylamanın sonucunu tarayıcıda, yalnızca Arweave ve Ethereum'daki açık kayıtlardan denetler. Oylamanın hiçbir servisine bir şey
sorulmaz; hepsi kapalı olabilir. Türkçe ve İngilizce. **Denetlenmemiş araştırma kodudur.**

Statik dosyalardan oluşur. Denetimin kendisi Rust'tır (`crates/verify`), WebAssembly olarak bir Web Worker'da çalışır
(`crates/verify-wasm`). Komut satırındaki karşılığı [`apps/verifier-cli`](../verifier-cli/README.md)'dir. Kararlar:
[`docs/decisions.md`](../../docs/decisions.md), "Faz 11".

## Ne denetler

- yönetimin imzaladığı bildirge (anahtar sayfanın ayarındadır), e-Devlet'in ve yönetimin imzaladığı ağaçlar;
- sayılan oylar listesi, imzalı sonuç ve Ethereum'daki kayıtlar;
- **tam yeniden sayım:** her sayılan oyun kendi ispatı. 10 MB'a kadar kendiliğinden başlar, daha büyük oylamada bir düğmeyle. İndirme
  tahmini oylamanın ispat profilinden gelir (oy başına ~122 KB BabyBear⁴'te, ~403 KB BabyBear⁸'de).
- **kendi oyunuz:** seçmen uygulamasındaki "Oyumu doğrulayıcıda denetle" bağlantısı `/verify#e=<oylama>&n=<N_e>` adresini açar. `#`
  kısmı sunucuya gitmez; sayfa onu okur okumaz adresten siler. Oyunuz indirilen listede aranır. İsteğe bağlı fiş dosyası
  (`receipt.json`) sayfada okunur. Sunucunun imzaladığı bir fiş listede yoksa ya da başka oy gösteriyorsa sayfa bunu itiraz kanıtı olarak
  söyler.

Ethereum'daki **birleşik ispatın** matematiğini bu sayfa denetlemez (birkaç GB bellek ister); onu `verifier-cli` denetler. Sayfanın
sonucu bu yüzden birleşik ispata değil, oy ispatlarının yeniden sayımına dayanır; birleşik ispatın devre içi doğrulayıcısındaki açık
upstream düzeltmesinden (Plonky3-recursion PR #484) etkilenmez ([`docs/proof-profiles.md`](../../docs/proof-profiles.md)).

Sayfa oylamanın **ispat profilini** adıyla ve kısa açıklamasıyla gösterir. **BabyBear⁸** oylamasında birleşik ispat yoktur: oyların
geçerliliğini yalnızca yeniden sayım gösterir. Yeniden sayım çalışmadan sayfa sonucu "doğrulandı" diye göstermez; bunun yerine yeniden
sayımın gerektiğini söyler.

Her denetimin sonucu "geçti", "kaldı" (kayıt yanlış) ya da "denetlenemedi"dir (okunamadı). Okunamayan kayıt hiçbir zaman geçerli
sayılmaz.

## Denemek

```bash
make e2e-web ARGS=--manual   # oylama bitince seçmen uygulamasındaki bağlantı bu sayfayı açar
make demo                    # oylama bitince "Doğrulayıcı" düğmesi
```

Sayfa `http://127.0.0.1:3002` adresindedir ve yalnızca ArLocal ile Anvil'e bağlanır.

## Derlemek ve sunmak

```bash
make wasm-pkg
target/release/devtool verifier-config --out apps/verifier-web/verifier-config.json   # geliştirme ayarları
npm run build -w apps/verifier-web                                                    # apps/verifier-web/out
npm start -w apps/verifier-web                                                        # 127.0.0.1:3002
```

`verifier-config.json` sayfaya gömülen açık ayarlardır:

| Alan | Anlamı |
|---|---|
| `adminKey` | yönetimin ML-DSA açık anahtarı (base64); güvenilen tek şey |
| `gateway` | Arweave ağ geçidi (`https://…`, yolsuz) |
| `node` | isteğe bağlı Ethereum düğümü. Dosya her ziyaretçiye gider: adreste erişim anahtarı olmamalı |
| `recountBytes` | bu boyuta kadar yeniden sayım kendiliğinden başlar (varsayılan 10.000.000) |

Sayfayı başka bir sunucu verecekse `node apps/verifier-web/scripts/headers.mjs` çıktısındaki başlıkları (CSP dahil) **bütün dosyalarla**
göndermeli, erişim günlüğü tutmamalıdır. CSP sayfanın yalnızca ağ geçidine ve düğüme bağlanmasına izin verir.

## Klasörler

| Klasör | İçerik |
|---|---|
| `src/core` | worker, ayarlar, ağ kuralları, bağlantının okunması |
| `src/ui`, `app`, `messages` | ekran ve metinler |
| `scripts` | çekirdeğin ve ayarların yerleştirilmesi, güvenlik başlıkları, yerel sunucu |
| `test` | Node testleri |
| `browser` | gerçek tarayıcı testleri (`make browser-test`, `make e2e-web`) |
