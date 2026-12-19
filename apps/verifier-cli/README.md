# verifier-cli

Bir oylamanın sonucunu bağımsız olarak doğrular. Oylamanın hiçbir servisine sorulmaz; hepsi kapalı olabilir.

## Yayımlanmış bir oylama

```sh
export ETH_RPC_URL=…   # Ethereum düğümü; adresinde erişim anahtarı olabilir, bu yüzden seçenek değildir
verifier-cli election <oylama kimliği> --admin-key <yönetimin açık anahtarı> --recount
```

Önerilen denetim `--recount` iledir (tam yeniden sayım, aşağıda "Bilinen sınır").

Güvenilen tek şey yönetimin ML-DSA açık anahtarıdır: onu güvendiğiniz bir kaynaktan alın. Öteki anahtarlar, Arweave
yayıncısı, zincir, sözleşmeler ve kurumun hesabı o anahtarla imzalı bildirgeden okunur.

| Seçenek | Anlamı |
|---|---|
| (yok) | imzalar, ağaçlar, oy listesi, Ethereum kayıtları ve birleşik ispat |
| `--all-layers` | birleşik ispatın altındaki bütün ispatlar da |
| `--recount` | **önerilen:** tam yeniden sayım, her oyun kendi ispatı (oy başına ~122 KB indirilir). BabyBear⁸ oylamasında seçenek olmadan da yapılır (oy başına ~403 KB) |
| `--receipt <dosya>` | kendi oyunuz: uygulamadan indirdiğiniz fiş listede aranır. Fişten hiçbir şey gönderilmez |
| `--gateway <adres>` | Arweave ağ geçidi (varsayılan `https://arweave.net`) |

Her denetimin sonucu `ok`, `FAIL` (kayıt yanlış) ya da `??`'dir (okunamadı, bir şey söylenemez).

| Çıkış kodu | Anlamı |
|---|---|
| 0 | geçerli |
| 1 | geçersiz |
| 2 | kullanım ya da girdi hatası |
| 3 | yanlış bir şey yok, ama her şey denetlenemedi |

**Bilinen sınır (Plonky3-recursion PR #484):** birleşik ispatın devre içi doğrulayıcısında upstream'de açık bir düzeltme var; sabitlenen
sürüm etkileniyor. `--recount` olmadan sonuç yalnızca birleşik ispata dayanır ve komut bunu çıktısında söyler. `--recount` her oy
ispatını doğal doğrulayıcıyla denetler ve bu düzeltmeden etkilenmez ([`docs/proof-profiles.md`](../../docs/proof-profiles.md)).

**BabyBear⁸ oylaması** ([`docs/proof-profiles.md`](../../docs/proof-profiles.md)): birleşik ispat yoktur, Ethereum'da yalnızca ispatsız
imzalı sonuç ve SHA-256(N_e) kaydı vardır. Oyların geçerliliğini yalnızca yeniden sayım gösterdiği için komut onu her zaman yapar;
oylamanın profilini imzalı bildirgeden okur ve çıktısında yazar.

**Sınırlar:** Ethereum düğümünün yanıtlarının zincirin kendisi olduğu ispatlanmaz; düğüm bir kaydı saklayabilir ya da eskisini
gösterebilir, ama yönetimin imzasını taşıyan bir sonuç uyduramaz. Birleşik ispatın
denetimi 32'lik gruplarda ~2,4 GB bellek ve yaklaşık yarım dakika ister.

## Diskteki sonuç klasörü

`verifier-cli verify <klasör> [--admin-key <dosya>]`, birleştiricinin klasörünü yayımlanmadan önce denetler; yönetim
sonucu imzalamadan önce bunu çalıştırır (admin-cli kendiliğinden çalıştırır). Denetim iki profilde de **tam yeniden sayımdır**: klasördeki
her oy öğesi (`ballots/ballot-<i>.bin`) yayımlanan listeyle (`ballot-list.bin`) eşleştirilir, ispatı doğrulanır, liste birleşik ispatla
aynı sonucu ve `nullifiers.bin`'i vermelidir. Oy içeren bir sonuç bu denetim geçmeden imzalanmaz. BabyBear⁸ klasöründe birleştirme
dosyası yoktur; sonuç yeniden sayımın kendisidir.
