# Seçmen uygulaması (`apps/voter-web`)

Seçmenin masaüstü tarayıcısında kayıt olduğu, hazırlandığı, oy verdiği, fişini sakladığı ve sonucu gördüğü uygulama.
Türkçe ve İngilizce. **Denetlenmemiş araştırma kodudur; gerçek bir seçimde kullanılmaz.**

Statik dosyalardan oluşur (Next.js `output: 'export'`); kendi sunucu kodu yoktur. Gizli değer (s) yalnızca Web
Worker'daki WebAssembly'de (`crates/wasm`) durur ve cihazda PIN ile şifreli saklanır. Kararlar:
[`docs/decisions.md`](../../docs/decisions.md), "Faz 9".
Ekran görüntüleri: [`docs/screens`](../../docs/screens/README.md).

## Denemek

```bash
npm ci                                          # bir kez
npm --prefix tools/arlocal ci --allow-git=all   # bir kez: ArLocal
make e2e-web ARGS=--manual
```

Bütün servisler ve 8 sahte seçmen bu makinede başlar; uygulama <http://127.0.0.1:3000> adresindedir. Deneme hesabınız
(`TEST-…` kimliği ve parolası) `data/e2e/run/guest.json` dosyasına yazılır. Kaydolunca oylama yayımlanır; hazırlık ve oylama
yaklaşık beşer dakika açık kalır. `ARGS` olmadan aynı adımları Playwright yapar (önce
`npx playwright install chromium`). `PROFILE=babybear8` aynı oylamayı BabyBear⁸ profilinde kurar
([`docs/proof-profiles.md`](../../docs/proof-profiles.md)): ispatlar daha büyük, oylama ekranı bunu söyler.

## Derlemek ve sunmak

```bash
make wasm-pkg
target/release/devtool voter-config --out apps/voter-web/voter-config.json   # geliştirme ayarları
npm run build -w apps/voter-web                                              # apps/voter-web/out
npm start -w apps/voter-web                                                  # 127.0.0.1:3000
```

`voter-config.json` uygulamaya gömülen açık ayarlardır: seçim yönetiminin ve e-Devlet'in ML-DSA açık anahtarları, dört
servisin adresi, isteğe bağlı doğrulayıcı adresi (`verifier`). Dosya yoksa ya da geçersizse derleme durur.

Uygulamayı başka bir sunucu verecekse `node apps/voter-web/scripts/headers.mjs` çıktısındaki başlıkları (CSP dahil) **bütün
dosyalarla** göndermeli, erişim günlüğü tutmamalıdır.

## Klasörler

| Klasör | İçerik |
|---|---|
| `src/core` | worker: adımların sırası, ağ kuralları, şifreli depo (kriptografi burada değil, `crates/wasm`'dadır); ekranlar için oylamanın adımları ve sayfanın ne zaman kendiliğinden soracağı (`journey.mjs`) |
| `src/ui`, `app`, `messages` | ekranlar ve metinler |
| `scripts` | çekirdeğin ve ayarların yerleştirilmesi, güvenlik başlıkları, yerel sunucu |
| `test` | Node testleri |
| `browser` | gerçek tarayıcı testleri (`make browser-test`, `make e2e-web`) ve süre ölçümü |
