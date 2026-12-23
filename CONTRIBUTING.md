# Katkı rehberi

Katkılarınız için teşekkürler. Bu proje **denetlenmemiş araştırma kodudur**; güvenlik açısından önemli bir
bulgu fark ederseniz herkese açık bir issue yerine GitHub'ın "Report a vulnerability" (özel güvenlik bildirimi)
özelliğini kullanın ([`docs/SECURITY.md`](docs/SECURITY.md)).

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
  çalıştırın: gitleaks her commit'ten önce eklenen değişiklikleri, her push'tan önce de gönderilecek
  commit'leri tarar. Sırları koda, teste, loga ya da komut satırı argümanına koymayın.
- **Kriptografi:** Kendi kriptografinizi yazmayın. Eliptik eğri ve Groth16 kullanılmaz. Yeni bir kriptografi
  kütüphanesi önermeden önce bir issue açın; onaylı liste `docs/decisions.md`'dedir.
- **Lisans başlığı:** Her kaynak dosya `SPDX-License-Identifier: MIT OR Apache-2.0` satırıyla başlar.
- **Bağımlılık lisansları:** MIT, Apache-2.0, BSD-2/3-Clause, ISC, 0BSD, Unlicense, CC0-1.0, Zlib,
  Unicode-3.0, MPL-2.0, BlueOak-1.0.0. GPL/LGPL yalnızca `services/arweave-writer` içinde, Turbo SDK zinciri üzerinden.
- **Dil:** Kod, tanımlayıcılar ve commit mesajları İngilizce; belgeler Türkçe.
- **Dallar:** Faz çalışmaları `faz-N-kisa-ad` dallarında; diğer katkılar için kısa, açıklayıcı dal adları.
- **Testler:** Göndermeden önce `make ci-local` yeşil olmalı (biçim, lint, testler, lisans ve iş akışı denetimleri).
  Yeni bir test dosyası [`docs/TESTS.md`](docs/TESTS.md)'ye neyi neden denetlediğiyle eklenir; eksik girdi
  CI'ı kırar. Test adları CI özet sayfasında okunur ad olarak görünür, bu yüzden ne denetlediğini söylemeli.
- **İş akışları:** `.github/workflows/` değişiklikleri `make check-workflows` kurallarına uymalıdır
  (sır referansı yok, eylemler tam commit SHA'sıyla sabit, en az yetki).

## Kararlar

Önemli teknik seçimler `docs/decisions.md`'ye tarih, seçenekler, karar ve gerekçeyle yazılır.
