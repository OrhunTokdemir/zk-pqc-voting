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
make e2e-admin ARGS=--manual
```

Bütün servisler ve 8 sahte seçmen bu makinede başlar. İkinci bir terminalde:

```bash
ZKV_CONFIG=e2e target/release/admin-cli --dev-seed --lang tr panel
```

Yazılan bağlantıyı tarayıcıda açın ve bir oylama hazırlayın. Birinci terminal, denemeye uygun bir takvim önerir; oylama yayımlanınca
sahte seçmenler hazırlanır ve oy verir. Oylama kökünü ve sonucu siz imzalarsınız.

## Kullanmak

```bash
make admin-web                # apps/admin-web/out
admin-cli panel               # parolayı terminalde sorar, bağlantıyı yazar
```

Adresler ve açık anahtarlar `admin-cli`'ın ayarlarından gelir (`ADMIN_PANEL_URL`, `ADMIN_API_URL` ve ötekiler).

## Klasörler

| Klasör | İçerik |
|---|---|
| `src/core` | tarayıcısız sınanabilen mantık: sihirbazın kuralları, saatler, tutarlar, istekler |
| `src/ui`, `app`, `messages` | ekranlar ve metinler; temel parçalar `apps/voter-web/src/ui`'den gelir |
| `scripts` | güvenlik başlıkları (`out/headers.json`) |
| `test`, `browser` | Node testleri ve gerçek tarayıcı testleri (`make browser-test`) |
