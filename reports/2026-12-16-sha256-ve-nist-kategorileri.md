# SHA-256 hedef değil, kategori 2'nin ölçütüdür

> **Sonraki karar (2026-12-18):** bu rapor 2026-12-16'da yazıldı. Önerdiği genişlik-24 ve 12 elemanlı düzen yerine ek profil BabyBear⁸, genişlik-32 Poseidon2 ve 15 elemanlı özetle yapılıyor ([karar kaydı](../docs/decisions.md), "Ek ispat profili" ve "Faz 11b"; [BabyBear⁸ raporu](2026-12-18-babybear8-profil-karari.md)).

**Hüküm: iddia kısmen doğru, ama ifadesi yanlış.** NIST, SHA-256'yı "hedef hash" olarak göstermez ve "kuantum dayanıklı" diye de nitelendirmez. SHA-256, NIST'in kuantum sonrası güvenlik **kategori 2'sini tanımlayan referans ilkeldir**. Kategori 2'nin tanımı "256 bitlik bir hash fonksiyonunda çakışma araması (ör. SHA256/SHA3-256)" kadar maliyetli saldırıdır. Ekim 2026'da yayımlanan son sürüm **NIST IR 8547**, hash fonksiyonlarının bilinen kuantum saldırılarına karşı "belirgin biçimde daha az savunmasız" olduğunu söyler. NIST bu standartlardan **geçiş beklemediğini** de belirtir. Yani iddianın özü doğrudur: SHA-256 kuantum geçişinde yerinde kalır. Yanlış olan nitelemelerdir. Projeye etkisi somut. zk-pqc-voting'in 8 elemanlı BabyBear Poseidon2 özeti **yaklaşık 123,6 bit** çakışma direnci verir. Bu, hem projenin kendi "her bileşende ≥128 bit" hedefinin hem de SHA-256'nın 128 bitlik düzeyinin **yaklaşık 4,4 bit altındadır**. SHA-256 düzeyine çıkmak için en az **9 elemanlı özet ve 9 elemanlı kapasite** gerekir. Bunun pratik yolu **genişlik-24 Poseidon2 ile 12 elemanlı özet ve 12 elemanlı kapasitedir** (yaklaşık 185 bit). Poseidon2 standart bir hash olmadığı için, belgelerde "NIST kategori 2'ye denk çakışma direnci hedefi" ifadesi kullanılmalıdır.

## SHA-256, beş kategorili cetvelde ikinci çizgidir

NIST 2016'daki çağrı metninde beş kategoriyi referans simetrik ilkellere saldırmanın maliyetiyle tanımlar ([NIST CFP 2016](https://csrc.nist.gov/CSRC/media/Projects/Post-Quantum-Cryptography/documents/call-for-proposals-final-dec-2016.pdf)). Son sürüm IR 8547'nin Tablo 1'i aynı eşlemeyi yineler ([NIST IR 8547](https://nvlpubs.nist.gov/nistpubs/ir/2026/NIST.IR.8547.pdf)):

| Kategori | Referans saldırı | Klasik kapı maliyeti (CFP) |
|---|---|---|
| 1 | AES-128 anahtar araması | 2^143 |
| **2** | **SHA-256 / SHA3-256 çakışma araması** | **2^146** |
| 3 | AES-192 anahtar araması | 2^207 |
| 4 | SHA-384 / SHA3-384 çakışma araması | 2^210 |
| 5 | AES-256 anahtar araması | 2^272 |

Yani SHA-256 bir **ölçü birimidir**. Bir PQC şemasının saldırı maliyeti, SHA-256 çakışması bulma maliyetiyle karşılaştırılır. NIST'in SSS sayfasına göre kategori 2 ve 4, 128 ve 192 bit klasik güvenlikle ulaşılabilecek en yüksek kuantum güvenliğini temsil eder. Aynı sayfa kategori 2 ve 3'ü "öngörülebilir gelecekte muhtemelen güvenli", 4 ve 5'i ise "muhtemelen aşırı" sayar ([NIST PQC SSS](https://csrc.nist.gov/projects/post-quantum-cryptography/faqs)). NIST'in kendi seçimleri SHA-256'nın sınırını da gösterir. SLH-DSA, SHA-256'yı yalnızca kategori 1'de kullanır. Kategori 3 ve 5'te ise kategori 5'i hedeflerken "keşfedilen zayıflıklar" nedeniyle SHA-512'ye geçer ([FIPS 205](https://nvlpubs.nist.gov/nistpubs/FIPS/NIST.FIPS.205.pdf)).

**IR 8547 son sürümü (27 Ekim 2026)** hash fonksiyonlarını geçiş kapsamının dışında tutar ([CSRC IR 8547](https://csrc.nist.gov/pubs/ir/8547/final)). Bölüm 4.1.3'teki Tablo 8 (taslakta Tablo 7) SHA-256'ya şu değerleri verir: **çakışmada 128 bit (kategori 2)**, **ön-görüntüde 256 bit (kategori 5)**. 2030'da yasaklanacak olanlar yalnızca 112 bit düzeyindeki SHA-224 ailesi ve SHA-1'dir ([NIST IR 8547](https://nvlpubs.nist.gov/nistpubs/ir/2026/NIST.IR.8547.pdf)). Belgede "quantum-resistant" ifadesi yeni açık anahtar standartları ve hash tabanlı **imza şemaları** için kullanılır. Hash fonksiyonlarının kendisi için bu ifade geçmez.

## Grover ve BHT kağıt üstünde yarıya indirir, pratikte indiremez

"Kuantum güvenliği yarıya düşer" kuralı, iki saldırının da maliyetini olduğundan düşük gösterir. **Grover** bir ön-görüntüyü nominal olarak 2^128 sorguda bulur. Ancak bu hızlanma tek ve çok uzun bir seri hesaplama gerektirir. Paralelleştirildiğinde toplam iş büyür ([Valsorda 2026](https://words.filippo.io/128-bits/), [Zalka 1997](https://arxiv.org/abs/quant-ph/9711070)). Hata düzeltmeli bir makine için yapılan somut tahmin, bir SHA-256 ön-görüntüsünü **yaklaşık 2^166 mantıksal-kübit-döngüsü** olarak verir ([Amy vd. 2016](https://arxiv.org/abs/1603.09383)).

NIST bu nedenle **MAXDEPTH** kavramını getirir. Kuantum saldırısının seri derinliği şu üç değerden biriyle sınırlanır ([NIST CFP 2016](https://csrc.nist.gov/CSRC/media/Projects/Post-Quantum-Cryptography/documents/call-for-proposals-final-dec-2016.pdf)):

- **2^40**: yakın gelecek donanımının yaklaşık bir yılda yapabileceği,
- **2^64**: bugünkü klasik bilgisayarların on yılda yapabileceği,
- **2^96**: atom ölçeğindeki kübitlerle yaklaşık bin yılda yapılabilecek.

Bu sınır altında AES-128 için kuantum maliyeti 2^170/MAXDEPTH olur. NIST, kategorilerin "saf bir analizin düşündürdüğünden belirgin biçimde daha fazla" kuantum güvenliği sağladığını söyler.

Çakışma tarafında **BHT** algoritması 2^(n/3) sorgu vaat eder; 256 bit için bu yaklaşık 2^85 sorgudur. Fakat bunun için yaklaşık 2^85 boyutunda, kuantumla erişilebilir bir tablo gerekir. Bernstein, 2^(n/6) boyutunda klasik bir paralel rho makinesinin aynı süreye zaten ulaştığını gösterdi ([Bernstein 2009](https://cr.yp.to/hash/collisioncost-20090823.pdf)). Küçük kuantum belleğiyle çalışan CNS algoritması 2^(2n/5) sürede, yani yaklaşık 2^102'de sonuç verir. Ancak bu yalnızca tek işlemcili senaryoda klasik yöntemi geçer ([CNS 2017](https://eprint.iacr.org/2017/847)). NIST de SHA çakışmaları için **kuantum kapı sayısı vermez**, yalnızca klasik maliyeti (2^146) listeler. NIST SSS'sinde SHA-256 çakışmasının AES-192'den pahalı sayılması da bir koşula bağlıdır: saldırganın derinliği yaklaşık **2^87** mantıksal kapının altında olmalıdır. Bu eşik, 2^233/MAXDEPTH > 2^146 eşitsizliğinden doğar. Muhafazakâr kurumlar daha geniş bir pay ister. CNSA 2.0, SHA-384/512 şartı koyar ([NSA](https://media.defense.gov/2022/Sep/07/2003071836/-1/-1/0/CSI_CNSA_2.0_FAQ_.PDF)). ANSSI ise 384 bitlik çıktı önerir ([ANSSI](https://messervices.cyber.gouv.fr/guides/en-anssi-views-post-quantum-cryptography-transition)). Bu tavsiyeler somut bir saldırıya değil, güvenlik payına dayanır.

## 8 BabyBear elemanı 128 bite yetmez, en az 9 gerekir

BabyBear asal sayısı p = 2^31 − 2^27 + 1 olduğundan her eleman yaklaşık **30,9 bit** taşır. Genel doğum günü sınırı, özet bit sayısının yarısıdır. Aynı sınır, sponge kapasitesi c eleman olduğunda yaklaşık c·30,9/2 bit olarak işler (yerel hesap; ayrıntılar notlardaki [Plonky3 kodu](https://github.com/Plonky3/Plonky3/blob/main/baby-bear/src/poseidon2.rs) bağlamında):

| Özet / kapasite (eleman) | Toplam bit | Genel çakışma / kapasite sınırı | Mümkün genişlik |
|---|---|---|---|
| 8 (projenin şu anki ayarı) | 247,3 | **123,6 bit** (<128) | 16 |
| 9 | 278,2 | **139,1 bit** (SHA-256 düzeyinin üstü) | 24 |
| 12 | 370,9 | **185,4 bit** | 24 |

2'den 1'e kesilmiş permütasyonla sıkıştırma için 2·özet ≤ genişlik koşulu sağlanmalıdır. Bu nedenle genişlik 16 özeti en fazla 8 elemanla sınırlar. Plonky3 **16, 24 ve 32** genişlikleri sunar. Genişlik 24'te 8 tam tur ve 21 kısmi tur kullanılır; genişlik 16'da kısmi tur sayısı 13'tür ([Plonky3](https://github.com/Plonky3/Plonky3/blob/main/baby-bear/src/poseidon2.rs)). Kod yorumlarına göre tur sayıları permütasyon için 128 bit güvenliği hedefler ([p3-poseidon2](https://docs.rs/crate/p3-poseidon2/0.5.2/source/src/round_numbers.rs)). Burada iki ayrı "128 bit" kavramına dikkat edilmeli. Tur sayısı cebirsel ve istatistiksel saldırılara karşı güvenliği belirler. Genel çakışma sınırını ise yalnızca **özet ve kapasite boyutu** belirler.

**Öneri:** Merkle sıkıştırması `TruncatedPermutation<Poseidon2BabyBear<24>, 2, 12, 24>` biçiminde kurulmalı; bu, 12 elemanlı özet verir. Yaprak sponge'u ve Fiat-Shamir duplex'i de **oran 12 / kapasite 12** ile çalışmalı. Sadece özeti büyütmek yetmez, çünkü genişlik 16'da kapasite 8 kalırsa transkript güvenliği yine 123,6 bitte takılır. Genişlik 24'te oran 16 / kapasite 8 seçmek de sorunu çözmez. Bu değişikliğin bir bedeli var: SP1 ve OpenVM gibi yaygın yığınlar 16 genişlik ve 8 eleman kullandığından hazır uyumluluk kaybolur ([SP1](https://docs.rs/sp1-stark/5.2.4/src/sp1_stark/bb31_poseidon2.rs.html), [OpenVM](https://github.com/openvm-org/stark-backend/blob/v1.2.0/crates/stark-sdk/src/config/baby_bear_poseidon2.rs)). Ayrıca durum yaklaşık 1,5 kat büyür ve kısmi tur sayısı artar. Bir ayrıntı daha: NIST 128 bit klasik güvenliği kategori 1 için alt sınır sayar ([IR 8547](https://nvlpubs.nist.gov/nistpubs/ir/2026/NIST.IR.8547.pdf)). 123,6 bit bu sınırın da altında kalır, yani proje kendi koyduğu "kategori 1+" hedefini de karşılamaz.

## Poseidon2 standart değil ve 2026'da güvenlik payı aşındı

NIST, IETF veya ISO'nun Poseidon/Poseidon2'yi standartlaştırdığına dair hiçbir kanıt bulunamadı. Poseidon2'nin dayanağı bir akademik makale ([ePrint 2023/323](https://eprint.iacr.org/2023/323)) ve ZK ekosistemindeki fiilî kullanımdır. Bu yüzden "SHA-256'ya eşdeğer" demek bir standart iddiası olamaz. Ancak genel sınırlar ve yayımlanmış kriptanalize dayanan bir **hedef** ifadesi olabilir.

2026'da tam turlu, önerilen parametreleri kıran bir saldırı yayımlanmadı, ama güvenlik payı daraldı. **ePrint 2026/306**, Poseidon2'nin MDS olmayan iç matrisini kullanarak tur atlayan saldırılar sundu. Önerilen 128 bitlik bir parametre setinde cebirsel çakışma saldırılarını **2^106 kat** iyileştirdi. Yazarlar bunun iddia edilen güvenlik düzeyinin altına düşmek anlamına gelmediğini ve saldırının verim kaybı olmadan giderilebileceğini belirtiyor ([ePrint 2026/306](https://eprint.iacr.org/2026/306)). Ethereum Vakfı girişiminin sunumu bu saldırıyı "güvenlik payını ciddi biçimde aşındıran" bir sonuç olarak niteledi. Girişim 2026 ödüllerini Poseidon1/KoalaBear'a taşıdı ([Khovratovich 2026](https://pis147879.github.io/SPRING2026/slides/khovratovich.pdf)). Bu sırada azaltılmış turlu 31 bitlik Poseidon2 ödül örnekleri (M31 ve KoalaBear, yani BabyBear'ın kardeş alanları) çözüldü ([ePrint 2026/150](https://eprint.iacr.org/2026/150)). Ağustos 2026'da Ethereum Vakfı, L1 için Poseidon'u bırakıp "SHA veya BLAKE"e geçeceğini duyurdu. Gerekçe güvenlik değil, performanstı ([Cointelegraph](https://cointelegraph.com/news/ethereum-foundation-drops-poseidon-post-quantum-plan)).

Bulguların proje için anlamı şu: Poseidon2-BabyBear kırılmış değil. Ancak aşınma, projenin kullandığı mekanizmalara (iç matris, sıkıştırma ve sponge modları) ve aynı 31 bitlik tur tablosuna dokunuyor. Tez belgesinde bu açıkça yazılmalı. Mümkünse Plonky3'ün 2026/306 sonrası bir parametre güncellemesi yapıp yapmadığı izlenmeli.

## Belirsizlikler ve doğrulanması gerekenler

NIST PDF'leri doğrudan indirilemedi. İçerik, metni özetleyen bir WebFetch aracıyla okundu ve üsler düzleşti; örneğin "2170" ifadesi 2^170 olarak yorumlandı. **2^87 eşiği** de bu şekilde çıkarıldı. IR 8547 Tablo 8'in SHA-2 satırlarının metni bozuk çıktı. SHA-256 için 128/kat. 2 ve 256/kat. 5 değerleri taslak, son sürüm ve SP 800-107r1 ile tutarlı olsa da tablonun düzeni PDF'ten kontrol edilmeli. SHAKE128 ön-görüntüsü için bildirilen "kategori 2" değeri şüphelidir; mantıksal olarak kategori 1 olmalıdır.

Güncel SHA-2/SHA-3 kuantum devre tahminlerini veren **ePrint 2024/513** Şubat 2025'te geri çekildi ([ePrint 2024/513](https://eprint.iacr.org/2024/513)). Bu yüzden ona atfedilen rakamlara güvenilmemeli. Standart referans hâlâ Amy vd. 2016'dır.

ePrint 2026/306'nın tam metni okunmadı. 2^106 iyileşmenin hangi alan ve genişlikte elde edildiği ve BabyBear t=16 ya da t=24 için kaç tur atlandığı bilinmiyor. Buterin'e atfedilen "ek tur gerekebilir" sözü yalnızca ikincil bir kaynaktan geliyor. BabyBear'a özgü bir saldırı makalesi de bulunamadı. Son olarak, Plonky3'te genişlik 24 için hazır MMCS veya sponge tür takma adları olup olmadığı doğrulanmadı.

## Sonuç

Kullanıcı için doğru cümle şudur: *"NIST, SHA-256 çakışma aramasını kuantum sonrası güvenlik kategori 2'nin ölçütü olarak kullanır. IR 8547'ye göre hash fonksiyonları kuantum saldırılarına belirgin biçimde daha az savunmasızdır ve geçiş gerektirmez."* Projede asıl düzeltilmesi gereken ilkel değil, **boyuttur**. 123,6 bitlik açık kuantum kaynaklı değildir; tamamen klasik bir doğum günü sınırı sorunudur. Genişlik 24, 12 elemanlı özet ve 12 elemanlı kapasite ile bu açık kapanır ve yaklaşık 57 bit pay kalır. Bu pay, 2026'daki aşınmaya karşı da rahatlık sağlar. Bu değişiklikle proje SP1 ve OpenVM'nin kabul ettiği 123,6 bit uzlaşısının ötesine geçer. Değişiklik yapılmazsa dürüst ifade şu olur: "≥128 bit hedefi, hash bileşeninde yaklaşık 4,4 bit eksikle karşılanıyor."
