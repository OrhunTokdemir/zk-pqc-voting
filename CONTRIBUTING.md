# Katkı rehberi

Katkılarınız için teşekkürler. Bu proje **denetlenmemiş araştırma kodudur**; güvenlik açısından önemli bir
bulgu fark ederseniz herkese açık bir issue yerine GitHub'ın "Report a vulnerability" (özel güvenlik bildirimi)
özelliğini kullanın.

## Lisans ve DCO

Proje `MIT OR Apache-2.0` lisanslıdır. Gönderdiğiniz her katkı aynı çift lisansla lisanslanır.

Her commit [Developer Certificate of Origin](https://developercertificate.org/) (DCO) imzası taşımalıdır:
katkının size ait olduğunu ya da bu lisansla gönderme hakkınız olduğunu beyan edersiniz. `-s` bayrağıyla
commit atın:

```sh
git commit -s -m "feat(core): add nullifier derivation"
```

Bu, mesajın sonuna `Signed-off-by: Ad Soyad <e-posta>` satırını ekler.

## Kurallar

- **Sırlar:** `.env`, `secrets/`, cüzdan, keystore ve JWK dosyaları asla commit edilmez. `make hooks`
  çalıştırın: commit öncesi kanca gitleaks ile tarama yapar. Sırları koda, teste, loga ya da komut satırı
  argümanına koymayın.
- **Yazarlık:** Commit mesajlarına yapay zekâ aracını yazar ya da ortak yazar olarak gösteren satırlar
  (`Co-Authored-By: Claude …`, "Generated with …") eklenmez; `commit-msg` kancası bunları reddeder.
- **Kriptografi:** Kendi kriptografinizi yazmayın. Eliptik eğri ve Groth16 kullanılmaz. Yeni bir kriptografi
  kütüphanesi önermeden önce bir issue açın; onaylı liste `docs/decisions.md`'dedir.
- **Lisans başlığı:** Her kaynak dosya `SPDX-License-Identifier: MIT OR Apache-2.0` satırıyla başlar.
- **Bağımlılık lisansları:** MIT, Apache-2.0, BSD-2/3-Clause, ISC, 0BSD, Unlicense, CC0-1.0, Zlib,
  Unicode-3.0, MPL-2.0. GPL/LGPL yalnızca `services/arweave-writer` içinde, Turbo SDK zinciri üzerinden.
- **Dil:** Kod, tanımlayıcılar ve commit mesajları İngilizce; belgeler Türkçe.
- **Dallar:** Faz çalışmaları `faz-N-kisa-ad` dallarında; diğer katkılar için kısa, açıklayıcı dal adları.
- **Testler:** Göndermeden önce `make ci-local` yeşil olmalı (biçim, lint, testler, lisans ve iş akışı denetimleri).
- **İş akışları:** `.github/workflows/` değişiklikleri `make check-workflows` kurallarına uymalıdır
  (sır referansı yok, eylemler tam commit SHA'sıyla sabit, en az yetki).

## Kararlar

Önemli teknik seçimler `docs/decisions.md`'ye tarih, seçenekler, karar ve gerekçeyle yazılır.
