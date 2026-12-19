# Yönetim paneli (`apps/admin-web`)

Seçim yönetiminin oylama hazırladığı, imzaladığı ve izlediği panel. Türkçe ve İngilizce. **Denetlenmemiş araştırma kodudur; gerçek
bir seçimde kullanılmaz.**

Panel statik dosyalardan oluşur (Next.js `output: 'export'`). Bir web sunucusuna konmaz: `admin-cli panel` onu yönetimin kendi
bilgisayarında, yalnızca yerel adreste sunar ve imzaları kendi sürecinde atar. Özel anahtar, parola ve yönetim API'sinin oturumu
tarayıcıya girmez. Kararlar: [`docs/decisions.md`](../../docs/decisions.md), "Faz 10".

## Denemek

```bash
npm ci                                          # bir kez
npm --prefix tools/arlocal ci --allow-git=all   # bir kez: ArLocal
make demo
```

Tarayıcıda sahte oylama sayfası açılır. "Ben yapacağım"ı seçip başlatın, "Yönetici olarak aç" ile panele geçin ve yeni bir oylama kurun
(takvimde "Hızlı deneme"). Sihirbaz ispat profilini de sorar (BabyBear⁴ ya da BabyBear⁸,
[`docs/proof-profiles.md`](../../docs/proof-profiles.md)); sahte seçmenler sayfada seçilen profildeki oylamaya katılır. Aynı sayfadan
seçmen olarak da katılabilirsiniz. "Durdur" her şeyi kapatır.

## Kullanmak

```bash
make panel                    # paneli derler, parolayı terminalde sorar, bağlantıyı yazar
```

Adresler ve açık anahtarlar `admin-cli`'ın ayarlarından gelir (`ADMIN_PANEL_URL`, `ADMIN_API_URL` ve ötekiler).

## Klasörler

| Klasör | İçerik |
|---|---|
| `src/core` | tarayıcısız sınanabilen mantık: sihirbazın kuralları, saatler, tutarlar, istekler |
| `src/ui`, `app`, `messages` | ekranlar ve metinler; temel parçalar `apps/voter-web/src/ui`'den gelir |
| `scripts` | güvenlik başlıkları (`out/headers.json`) |
| `test`, `browser` | Node testleri ve gerçek tarayıcı testleri (`make browser-test`) |
