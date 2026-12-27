# Sürüm notları

Sürüm numaraları [Semantic Versioning](https://semver.org/lang/tr/) düzenindedir. 1.0'dan önce veri biçimleri ve arayüzler değişebilir.

## Yayımlanmadı

- **`make demo` deneme ağlarında:** kayıtlar istenirse gerçekten Arweave'in deneme servisine (turbo-dev) ve Sepolia'ya yazılır. Sayfa cüzdanların
  adresini ve bakiyesini gösterir, göndermeden önce maliyeti yazar ve onay ister. Seçilmezse her şey eskisi gibi bu bilgisayarda kalır.
- **`make demo` Arweave ana ağında:** oy ispatları, listeler ve sonuç istenirse Arweave'e **kalıcı** olarak yazılır. Yalnızca cüzdanın ücretsiz hakkı kullanılır,
  para harcanmaz. Sayfa kaç seçmenin sığdığını gösterir ve yazmadan önce ayrıca onay ister. Henüz gerçek bir koşu yapılmadı.
- **Anket** artık oylamanın kendi sayfasında da görünür; önceden yalnızca "Sonucu gör" ekranındaydı.
- **Sahte oylama sayfası** imza zamanı gelince uyarır (oylama kökü imzalanmadan oylama başlamaz) ve Arweave'e yüklenen oy ispatlarını sayar.
- **turbo-dev bir yüklemeye cevap vermezse** aynı içerik 8 saniye sonra yeni bir kimlikle yeniden gönderilir. Bir parça ancak Turbo onu gerçekten
  gösterince yüklenmiş sayılır; önceden makbuzu gelen bazı parçalar kaybolabiliyordu. Ana ağda davranış değişmedi.
- **turbo-dev kapalıyken** `make demo` bunu en başta, derlemeden ve onay istemeden önce söyler. Kısa süre cevapsız kalan fiyat ve bakiye soruları
  yeniden sorulur; önceden ilk cevapsız fiyat sorusu oylamayı durduruyordu.
- **Panelde canlı izleme:** oylamanın sayfası her adımın nerede olduğunu gösterir: yüklenen oy ispatları, ispatlanan oy grupları, Ethereum işlemleri,
  bekleyen imza; geçen ve tahmini kalan süreyle. Altında saatli bir olay akışı durur.
- **Seçmen sayfasında adımlar:** kayıttan sonuca kadar nerede olduğunuz, gönderilen oyun hangi bölümde olduğu ve sayımın ilerlemesi görünür. Sayfa
  sayım sırasında ve takvimin saatleri gelince kendini yeniler; oylama sürerken gizlilik için hiçbir şey sormaz.
- **Panel:** imzadan önce resimlerin yanında aday adları yazar. Deneme anahtarıyla parola sorulmaz ve yeni oylama "Hızlı deneme" takvimiyle başlar.
  İmza penceresi siz kapatana kadar açık kalır; önceden "İmzalandı" yazısı okunmadan kapanabiliyordu.
- **Doğrulayıcı sayfası** fişin cevabını dosya alanının hemen altında gösterir; komut satırı sayfanın adresleriyle hazır yazılır.
- **Açık ve koyu tema:** beş sayfanın üst çubuğunda bir düğme vardır; dil seçimi de oraya taşındı. Seçim yapılmadıkça sayfa cihazın temasına uyar.

## 0.1.0 — 2026-12-23 (ön sürüm)

> ⚠️ **Denetlenmemiş araştırma kodudur. Gerçek bir seçimde kullanmayın.**

İlk sürüm: araştırma ve bitirme projesinin uçtan uca çalışan kavram kanıtı (proof of concept).

### Ne yapabiliyor

- **Seçmen** tarayıcıda kaydolur, kim olduğunu söylemeden seçmen olduğunu ispatlar, oy verir, imzalı fişini alır ve oyunu yayımlanan
  listede bulur. İstekleri IP adresini içerikten ayıran bir aktarıcıdan (Oblivious HTTP) geçer. e-Devlet bir taklittir.
- **Yönetim** oylamayı panelden kurar ve yürütür. İmza anahtarı kendi bilgisayarından çıkmaz; sonuç ancak bütün oylar yeniden sayıldıktan
  sonra imzalanır.
- **Herkes** sonucu tarayıcıda ya da komut satırında, sistemin servislerine güvenmeden, Ethereum ve Arweave'deki kayıtlardan yeniden sayar.
- **Denemek isteyen** `make demo` ile bütün bir sahte oylamayı kendi bilgisayarında oynatır; sır ve para gerekmez.
- **Kuran kişi** cüzdanları ve anahtarları `make setup-ui` ile girer; ölçüm koşuları rapor üretir.

İspatlar hash tabanlı zk-STARK (Plonky3), imzalar ML-DSA-65'tir (FIPS 204).

### İki ispat profili

| | BabyBear⁴ (varsayılan) | BabyBear⁸ |
|---|---|---|
| Sayımın ispatı | Bütün oylar tek bir birleşik ispatta | Yok; her oy ispatı tek tek doğrulanır |
| Güvenlik | Oy ispatı 101,5, birleşik ispat 90,2 bit (tahmini) | En az 128 bit (kanıtlanabilir) |
| Bir oy ispatının boyutu | ~121 KB | ~403 KB |
| Ethereum'a yazılan | Birleşik ispat, imzalı sonuç, N_e listesi | İmzalı sonuç, N_e'lerin SHA-256 özetleri |

Ayrıntı: [`docs/proof-profiles.md`](docs/proof-profiles.md).

### Ölçülen durum

Aşağıdaki koşular tek bir dizüstü bilgisayarda, sahte seçmenlerle yapıldı. Koşular bilerek geçersiz istekler de gönderir; sayılan oy bu yüzden
seçmen sayısından azdır.

| Koşu | Profil | Seçmen | Sayılan oy | Bağımsız doğrulayıcı |
|---|---|---:|---:|---|
| Yerel (Anvil, ArLocal) | BabyBear⁴ | 1.024 | 1.014 | geçerli, tam yeniden sayımla |
| Yerel (Anvil, ArLocal) | BabyBear⁸ | 1.024 | 1.014 | geçerli, tam yeniden sayımla |
| Sepolia ve turbo-dev, iki koşu | BabyBear⁴ | 64 | 63 | geçerli, tam yeniden sayımla |

BabyBear⁸ gerçek bir ağda, 64'ten çok seçmen de Sepolia'da denenmedi. Süreler, boyutlar ve maliyetler: [`docs/METRICS.md`](docs/METRICS.md).

### Ana ağ

- **Ethereum:** uçtan uca bir ana ağ seçimi yapılamaz; beş eksik [`docs/mainnet-runbook.md`](docs/mainnet-runbook.md#uçtan-uca-seçim-için-eksikler)'dedir.
- **Arweave:** 64 seçmenlik bir sahte seçimi ana ağa yükleyen komut hazır, ama koşu yapılmadı.
- **26 Ocak 2027:** Ethereum ana ağının gas kuralları değişiyor. Bu sürüm o tarihten sonra ana ağa BabyBear⁴ paketi yazamaz.

### Bilinen sınırlar

Tamamı: [`docs/SECURITY.md`](docs/SECURITY.md#5-bilinen-sınırlar). Öne çıkanlar:

- Bağımsız güvenlik denetimi yapılmadı.
- Rüşvete ve baskıya karşı koruma yok: imzalı fiş oyu gösterir (L1).
- Oylama sunucusu oyları açık görür; kötü niyetliyse zamana bakarak bir IP adresini oyla eşleştirebilir (L2, L5).
- N_e listesi zincire kapanıştan sonra yazılır; oylama sürerken bağımsız kayıt yoktur (L13).
- Birleşik ispatın devre içi doğrulayıcısı upstream'de açık bir düzeltme bekliyor; önerilen denetim tam yeniden sayımdır (L17).
- Telefon desteklenmez (L30). Doğrulayıcının denetim ayrıntıları Türkçe sayfada da İngilizcedir.

---

## English summary

### 0.1.0 — 2026-12-23 (pre-release)

> ⚠️ **Unaudited research code. Do not use it in a real election.**

First release: an end-to-end proof of concept of an anonymous, verifiable, post-quantum e-voting system, built as a research and graduation
project. Voters register, prove eligibility and vote in the browser; the administration runs an election from a local panel; anyone can
recount every ballot from the records on Ethereum and Arweave. `make demo` plays a mock election on one machine.

- **Two proof profiles.** BabyBear⁴ (default) aggregates all ballots into one proof: 101.5 (ballot) and 90.2 (aggregate) conjectured bits.
  BabyBear⁸ gives at least 128 provable bits, without aggregation.
- **Measured** with fake voters on one laptop: 1,024 voters locally in both profiles, 64 voters on Sepolia and turbo-dev (BabyBear⁴ only).
  The independent verifier accepted each result with a full recount.
- **Mainnet.** An end-to-end election on Ethereum mainnet is not possible yet, and nothing has been uploaded to Arweave mainnet. After
  Ethereum's gas changes on 26 January 2027, this version cannot write a BabyBear⁴ result to mainnet.
- **Known limits.** No independent audit, no resistance to bribery or coercion, votes visible to the voting server, and more:
  [`docs/SECURITY.md`](docs/SECURITY.md#english-summary).
