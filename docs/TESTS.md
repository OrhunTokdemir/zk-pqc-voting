# Test kataloğu

Bu dosya repodaki her test dosyasının **neyi** ve **neden** denetlediğini anlatır. Testlerin tek tek adları
ve sonuçları CI'da her test işinin özet sayfasında (job summary) dosyaya göre gruplanmış bir tabloda görünür;
oradaki her dosya başlığı buradaki girdisine bağlanır ve girdinin **Özet** satırını gösterir.

- **Kural:** test içeren her dosya (`#[test]`, `#[tokio::test]` … içeren `.rs`, her `*.test.mjs`, her `*.t.sol`) burada
  `` ### `yol` `` başlığı ve bir `**Özet:**` satırıyla yer alır. Eksik ya da artık var olmayan bir dosya
  `scripts/test/tests-catalog.test.mjs` testini, dolayısıyla CI'ın `node` işini kırar. Tek istisna
  `scripts/e2e`: test dosyası değildir, ama denetimleri CI özetinde bir dosya gibi görünür.
- **İşler:** *Rust* = `cargo test --workspace` (ci.yml `rust`); *PostgreSQL* = `#[ignore]` işaretli
  veritabanı testleri, `make test-db` (ci.yml `db`); *Ağır* = `#[ignore]` işaretli özyinelemeli ispat
  testleri, `make test-heavy` (e2e.yml); *WebAssembly* = `make wasm-test` ve *Tarayıcı* =
  `make browser-test` (Playwright ile Chromium; ikisi de ci.yml `wasm`); *Node* =
  `npm test` (ci.yml `node`); *Foundry* = `make forge-test`, *Zincir* = `#[ignore]` işaretli Anvil
  testleri, `make test-chain` (ikisi de ci.yml `foundry`); *Arweave* = PostgreSQL ve kendi başlattığı
  ArLocal ile yazıcı testi, `make test-arweave` (e2e.yml `e2e`); *Birleştirici* = PostgreSQL ve Anvil ile
  birleştiricinin kuyruk döngüsü, release derlemesiyle, `make test-aggregator` (e2e.yml `e2e`); *Uçtan uca* =
  `make e2e`, sahte seçmenlerle bütün bir oylama, iki ispat profilinde (e2e.yml `e2e`); `make e2e-web`, aynısı
  tarayıcıdaki bir seçmenle, iki ispat profilinde (e2e.yml `e2e-web`); `make e2e-admin`, panelden kurulan bir oylama (e2e.yml
  `e2e-admin`). Üç uçtan uca iş aynı anda, ayrı koşucularda çalışır. Rust işinde PostgreSQL ve ağır testler,
  Node işinde Arweave testi "atlandı" görünür; asıl işlerinde çalışırlar.
- Kararlar [`docs/decisions.md`](decisions.md)'de; aşağıda ilgili bölüm adıyla anılır.
- Test adları kodda İngilizcedir; tablodaki adlar onlardan otomatik üretilir (`_` → boşluk).

---

## Ortak çekirdek: `crates/core`

Seçmen, sunucu ve doğrulayıcının paylaştığı veri biçimleri ve türetmeler. Burada bir hata, ispatlarla
devre dışı hesapların ayrışmasına ya da imzalı verinin başka biçimde okunmasına yol açar.

### `crates/core/src/codec.rs`
**Özet:** Kanonik postcard kodlaması gidip dönüyor; fazla, eksik ya da kanonik olmayan bayt reddediliyor.

İmzalanan ve hash'lenen her ileti tek bir bayt biçimine sahip olmalı; aksi hâlde aynı içerik iki farklı
imza ya da hash alabilir. *İş:* Rust. *Karar:* Faz 1, "Teknik kararlar".

### `crates/core/src/derive.rs`
**Özet:** Gizli değer, parmak izi ve hükümsüzleştirici (nullifier) türetmeleri sabit değerlere ve bağımsız referansa uyuyor.

`N_e`'nin K'den değil s'den geldiğini, oylamalar ve seçmenler arasında değerlerin ayrıştığını, `Debug`
çıktısının gizli değer göstermediğini denetler. Devreler bu türetmelerin aynısını ispatlar; sabitlenmiş
değerler (pinned values) sessiz bir değişikliği yakalar. BabyBear⁸ profilinin geniş türetmeleri (aynı s'den
genişlik-32 hash'le K, C_e, N_e) ayrıca sabitlenir ve dar olanlarla hiçbir ortak parça taşımadıkları denetlenir.
*İş:* Rust. *Karar:* Faz 1, "Kesinleşen kararlar"; Faz 11b, "Devre içi hash".

### `crates/core/src/domains.rs`
**Özet:** Alan ayırma (domain separation) etiketleri birbirinden farklı ve geçerli.

Aynı hash farklı amaçlar için kullanıldığında çakışma olmaması için. *İş:* Rust.

### `crates/core/src/election.rs`
**Özet:** Oylama kimlikleri rastgele, kanonik ve doğru uzunlukta; serde biçimleri sabit.

*İş:* Rust.

### `crates/core/src/field.rs`
**Özet:** Alan elemanı (field element) kodlaması kanonik: metinde hex, ikilide 32 bayt (geniş özet 60 bayt), sıralama kanonik değere göre.

Kanonik olmayan bir kodlama aynı değeri iki farklı baytla temsil eder. Dar ve geniş özetin baytları birbirinin yerine
okunmaz. *İş:* Rust.

### `crates/core/src/h2f.rs`
**Özet:** Alana hash (hash-to-field) RFC 9380 test vektörleriyle uyumlu.

*İş:* Rust. *Karar:* Faz 1, "Kriptografik parametre incelemesi".

### `crates/core/src/manifest.rs`
**Özet:** Oylama bildirgesi doğrulama kuralları, ML-DSA imzası, kanonik bayt denetimi; sürüm 3'ten başka biçim reddediliyor; iki ispat profili de imzalanıp okunuyor.

Bildirge oylamanın kamuya açık tanımıdır; bozuk ya da imzasız bir bildirge kabul edilmemeli. Sözleşme
adları yalnızca bilinen üç addan biri olabilir; yanlış yazılmış bir ad reddedilir. Aday resminin özeti de imzanın
altındadır: eklenen, silinen ya da değişen özet imzayı bozar. İspat profili (`babybear4` grup boyuyla ya da `babybear8`) de
imzanın altındadır. *İş:* Rust. *Karar:* Faz 11b, "Bildirge sürüm 3".

### `crates/core/src/packet.rs`
**Özet:** Zincir paketi gidip dönüyor ve imzası doğrulanıyor; başka sürüm, fazla bayt ve kesik paket reddediliyor; sayım değişince imza tutmuyor; BabyBear⁸'in ispatsız paketi (sürüm 2) ile öteki profilin paketi birbirinin yerine okunmuyor; zincir okuyucusunun iki sürümlü paketi ilk bayta göre doğru türü seçiyor, bilinmeyen sürümü reddediyor.

Paket, doğrulayıcının sonucu zincirden okuyup denetlediği tek kaynaktır. *İş:* Rust. *Karar:* Faz 7,
"Zincir paketi".

### `crates/core/src/merkle.rs`
**Özet:** Merkle ağacı kökü elle hesaplananla aynı; her yol doğrulanıyor, oynanmış yol reddediliyor; geniş takımın ağacı etiketli düğümlerle aynı biçimde çalışıyor.

Uygunluk ve oylama ağaçları bu kodla kurulur; izin ve oy ispatları bu köklere bağlanır. *İş:* Rust.

### `crates/core/src/poseidon2.rs`
**Özet:** Poseidon2 permütasyonu Plonky3'ün bilinen cevabına (known answer) uyuyor; alan etiketleri ayrışıyor.

Devre içindeki hash ile devre dışındaki aynı olmalı. *İş:* Rust. *Karar:* Faz 1, "Kriptografik parametre incelemesi".

### `crates/core/src/poseidon2_wide.rs`
**Özet:** Genişlik-32 Poseidon2 permütasyonu Plonky3'ün bilinen cevabına uyuyor; fiş yaprağının düzeni ve alan etiketleri ayrışıyor.

BabyBear⁸ profilinin bütün devre içi hash'leri bu permütasyonla hesaplanır; sabitler değişirse bütün değerler ve
devreler de değişirdi. *İş:* Rust. *Karar:* Faz 11b, "Devre içi hash".

### `crates/core/src/profile.rs`
**Özet:** STARK profil adları metne çevrilip geri okunuyor.

*İş:* Rust. *Karar:* Faz 1, "Varsayılan profil".

### `crates/core/src/statement.rs`
**Özet:** İmzalı iletiler ve fiş: alan ayırmalı ML-DSA imzası, fişin hükümsüzleştirici ve oya bağlanması, OHTTP anahtar yapılandırmasının imzası ve sıkı JSON biçimi; erken bitirme iletisinin yalnızca ilan edilen hazırlığı kısaltabilmesi; BabyBear⁸ iletilerinin kendi alan etiketleri.

Dar bir iletinin imzası geniş bir iletiye (ya da tersine) taşınamaz. *İş:* Rust. *Karar:* Faz 1, "Kapanış soruları" (imzalı fiş);
Faz 6, "Ağ geçidi anahtar yapılandırması"; Faz 11b.

### `crates/core/src/suite.rs`
**Özet:** İki hash takımının girdi düzeni: alanlar çakışmıyor, dar takım `poseidon2` modülünün değerlerini aynen veriyor, geniş takımda s sıfırla dolduruluyor ve Merkle düğümü etiketli.

Ağaç ve devreler bu takımlar üzerinden genel yazıldı; dar takımın aynılığı varsayılan profilin değişmediğini gösterir.
*İş:* Rust. *Karar:* Faz 11b, "Devre içi hash".

---

## Kuantum sonrası kriptografi: `crates/pq-crypto`

### `crates/pq-crypto/src/mldsa/tests.rs`
**Özet:** ML-DSA-65: iki arka uç (aws-lc-rs, libcrux) birbirinin imzasını doğruluyor; ACVP ve Wycheproof vektörleri.

Sunucu aws-lc-rs ile imzalar, tarayıcı libcrux ile doğrular; ikisinin aynı sonucu verdiği burada sabitlenir.
Resmî test vektörleri (ACVP keygen/siggen/sigver, Wycheproof) ve oynanmış imzanın iki arka uçta da
reddi denetlenir. *İş:* Rust. *Karar:* "Önceden alınmış kararlar" (kriptografi kütüphaneleri).

### `crates/pq-crypto/src/aead.rs`
**Özet:** AES-256-GCM: GCM belirtimindeki test durumları, gidiş-dönüş ve oynanmış şifreli metnin reddi.

*İş:* Rust.

### `crates/pq-crypto/src/hash.rs`
**Özet:** SHA-256 ve SHA3-256 bilinen cevapları.

*İş:* Rust.

### `crates/pq-crypto/src/kdf.rs`
**Özet:** Argon2id: OWASP alt sınırının altındaki parametreler ve kısa tuz (salt) reddediliyor; sonuç her girdiye duyarlı.

*İş:* Rust. *Karar:* Faz 1, "Teknik kararlar".

---

## API türleri ve ayarlar: `crates/api`, `crates/config`

### `crates/api/src/lib.rs`
**Özet:** Hata gövdeleri, sürüm alanı ve ispat baytlarının JSON biçimi.

*İş:* Rust.

### `crates/api/src/admin.rs`
**Özet:** Admin girişi: ML-DSA meydan okuma ve yanıt (challenge-response) imzası gidip dönüyor; belirteçler `Debug`'da görünmüyor; sonuç klasöründeki dosya adları klasörün dışına çıkamıyor.

*İş:* Rust. *Karar:* "Önceden alınmış kararlar" (admin girişi); Faz 10, "Yönetim API'si".

### `crates/api/src/edevlet.rs`
**Özet:** e-Devlet istekleri: bilinmeyen alan ve büyük harfli hex reddi, parola basılmıyor, istemcinin onay, izin ve uygunluk ağacı denetimleri; kayıt iki profilin K'sini taşıyor ve iki onay da denetleniyor.

İstemci, sunucunun döndürdüğü kayıt onayını ve izni kendisi doğrular (`verify_registration_ack`,
`verify_permit`); ağdaki bir bit çevirme böyle yakalanır. Uygunluk ağacı denetimi
(`verify_eligibility_tree`) başka anahtarla imzalı, başka oylama ya da derinlik için, yaprağı eksik,
yer değiştirmiş, tekrarlanmış ya da değiştirilmiş ağacı yakalar; oylama sunucusu ağacı e-Devlet'ten
çekerken bunu kullanır. *İş:* Rust. *Karar:* Faz 4, "Tehdit modeli"; Faz 5.

### `crates/api/src/images.rs`
**Özet:** Aday resimleri: yalnızca JPEG ve PNG, boyut sınırlı ve bildirgedeki özetle aynı; eksik, fazla ya da yeri değişmiş resim reddediliyor.

Aynı denetimi sunucu, yönetimin aracı ve seçmen cihazı kullanır. SVG, GIF ve WebP, imzalı bile olsa kabul edilmez.
*İş:* Rust. *Karar:* Faz 10, "Aday resminin türü, boyutu ve yeri".

### `crates/api/src/ohttp.rs`
**Özet:** Cihaz, ağ geçidi anahtarını yalnızca yönetimin imzaladığı, süresi geçmemiş, tek anahtarlı ve izinli takımlı bir yapılandırmadan kabul ediyor.

Başka anahtarla imzalanmış (ör. kendi anahtarını sunan bir aktarıcı), imzadan sonra anahtarı değiştirilmiş,
süresi geçmiş ya da iki KEM içeren yapılandırma reddedilir. *İş:* Rust. *Karar:* Faz 6, "Ağ geçidi
anahtar yapılandırması".


### `crates/api/src/wide.rs`
**Özet:** BabyBear⁸ gövdeleri: iki profilin gövdesi uzunluğundan ayırt ediliyor; geniş uygunluk ağacı, izin, oylama ağacı ve fiş denetimleri başka imzayı, oylamayı, derinliği ve oynanmış, eksik ya da yeri değişmiş yaprağı yakalıyor; geniş (N_e, oy) listesi gidip dönüyor, sırasız, tekrarlı ya da fazla baytlı liste reddediliyor.

Bir uç iki profilin gövdesini aynı JSON'dan okur (`Profiled`); 64 ve 120 karakterlik hex aynı alana
sığmaz, bu yüzden bir gövde iki türe birden uymaz. *İş:* Rust (`--features aws-lc`). *Karar:* Faz 11b,
"Servisler — teknik (PR 3b)".

### `crates/api/src/profile.rs`
**Özet:** Seçmen cihazının iki profili: her profil kendi bildirgesininki ve isteklerini kendi kova sayısına dolguluyor (BabyBear⁴ 1, BabyBear⁸ 2); C_e ve N_e profilin kendi değerleri (64 ve 120 hex); geniş bir oy isteği dar gövde olarak okunmuyor.

Cihazın adımları bu arayüz üzerinden bir kez yazılır (`crates/wasm/src/device.rs`, devtool); bir profilin değeri
öteki profilin isteğine karışırsa burada yakalanır. *İş:* Rust (`--features aws-lc`). *Karar:* Faz 11b, "PR 4b'nin bölünmesi".

### `crates/api/src/publication.rs`
**Özet:** Arweave öğeleri: (N_e, oy) listesi kesin artan ve tekrarsız, kanonik olmayan bayt reddediliyor; index alanları birbiriyle tutarlı; etiket adları Node yazıcısıyla aynı; `Proof-Id` 64 hex (BabyBear⁴) ya da 120 hex (BabyBear⁸) okunuyor, başka uzunluk ve büyük harf reddediliyor.

Liste imzasızdır ve kendi kendini doğrular; bu yüzden sırası ve kanonikliği okurken denetlenir. Index'te
boyutlar toplanmalı, parça 100.000 baytı aşmamalı, `Proof-Id` yalnızca oy ispatında, `Layer` yalnızca ara
katman ispatında olmalı. Etiket ve tür
adları `crates/api/fixtures/publication.json` üzerinden Node yazıcısıyla paylaşılır. *İş:* Rust.
*Karar:* Faz 8, "Etiketler ve Kind değerleri", "Öğe biçimi", "(N_e, oy) listesi".

### `crates/api/src/voting.rs`
**Özet:** Oy istekleri gidip dönüyor, bilinmeyen alan reddediliyor; fiş ve oylama ağacı denetimi sahte ya da eksik olanı yakalıyor.

Cihaz fişte kendi N_e'sini ve oyunu, sunucunun imzasını ve fiş yaprağının tutarlılığını denetler. Oylama
ağacı denetimi her yaprağın e-Devlet izniyle (permit) geldiğini, sıralı ve tekil olduğunu, kökün
yapraklardan yeniden kurulabildiğini gösterir: sunucunun ağaca kendi C_e'sini sokması (ballot stuffing)
yakalanır. Veritabanındaki durum ve neden adları serde adlarıyla aynı. *İş:* Rust. *Karar:* Faz 5,
"Oylama ağacı yayını".

### `crates/config/src/lib.rs`
**Özet:** Rust ayar yükleyicisi Node'unkiyle aynı ortak fikstürleri geçiyor; CI'da ve e2e katmanında `.env` hiç açılmıyor; demonun ağ katmanları Ethereum ana ağına çıkamıyor, Arweave ana ağını yalnızca onun için adlandırılmış katman açıyor.

Rust ve Node aynı `.env` kurallarını uygulamalı (`scripts/test/fixtures/envfile/cases.json`); sır alanları
yalnızca dosya yolu olarak okunur. `ZKV_CONFIG=e2e` repodaki açık `.env.e2e`'yi seçer, yalnızca anvil ve
arlocal'ı kabul eder; `demo-sepolia`, `demo-turbo-dev`, `demo-sepolia-turbo-dev` ve `demo-sepolia-arweave-mainnet`, `.env`'in ağ satırlarının yerine
seçilen ağları koyar ve CI'da reddedilir; bilinmeyen katman adı hatadır. *İş:* Rust. *Karar:* Faz 1, "Teknik kararlar";
Faz 8, "e2e ayarları".

---

## Devreler (STARK): `crates/circuits`

İzin ispatı (1. ispat), oy ispatı (2. ispat), özyinelemeli birleştirme (recursive aggregation) ve güvenlik
hesabı. Ağır testler bellek ve süre yüzünden `#[ignore]` işaretlidir ve e2e işinde, AVX2 ile çalışır.

### `crates/circuits/src/aggregate.rs`
**Özet:** Birleştirme devresinin parçaları: seçim göstergesi, açık değer (statement) düzeni, devre içi Poseidon2'nin yerel olanla aynılığı.

*İş:* Rust.

### `crates/circuits/src/election.rs`
**Özet:** Seçim planı: grup aralıkları her oyu tam bir kez kapsıyor, grup boyutu gerçek doluluğa uyuyor.

*İş:* Rust.

### `crates/circuits/src/merge.rs`
**Özet:** Birleştirme ağacının planı: son ispatın altındaki her ispat bir kez sayılıyor; kısa denetimin istediği örnekler her şeklin ilk iki çocuğu.

Hangi ara ispatların yayımlanacağı ve indirileceği bu plandan çıkar. *İş:* Rust. *Karar:* Faz 11, "Ara katman
ispatları".

### `crates/circuits/src/receipts.rs`
**Özet:** Fiş taahhüdü (commitment) sırayla katlanıyor; her fiş doğrulanıyor, oynanmış fiş reddediliyor; BabyBear⁸'in geniş fiş taahhüdü elle katlananla aynı, sıra ya da oy değişince değişiyor.

Seçmen, oyunun sayıldığını kendi fişiyle denetler. *İş:* Rust. *Karar:* Faz 1, "Kapanış soruları".

### `crates/circuits/src/security.rs`
**Özet:** İspat güvenlik hesabı: profiller hedef bit düzeyine en az sorguyla ulaşıyor, AIR şekilleri devreden okunuyor.

Bilinen sınır (oy ispatı 101,5 bit, birleştirme 90,2 bit tahmini) buradaki hesapla üretilir ve `docs/security-levels.md`'deki
sayılarla tutarlı kalmalı. BabyBear⁸ profili için test, kanıtlanabilir sağlamlık, devre içi özetin ve iç katmanın
çakışma sınırı, sponge ve sorgucu kapasitesi ya da tuz 128 bitin altına düşerse, ya da buradaki parametreler ispatı
üreten yapılandırmadan (`stark_bb8`) ayrılırsa kırılır. *İş:* Rust. *Karar:* Faz 1, "Kriptografik parametre
incelemesi"; Faz 2, "Birleştirme ispatının güvenliği"; Faz 11b, "FRI parametreleri".

### `crates/circuits/src/voter.rs`
**Özet:** Seçmen ispatlarının iki profil için ortak arayüzü: izin ve oy ispatı her profilde kendi açık değerleriyle doğrulanıyor; başkasının C_e'si ya da N_e'si, başka oylama, başka oy ve bozuk bayt reddediliyor; seçenek dışı oy ispatlanmıyor.

Arayüz yalnızca profilin kendi ispatlayıcısını ve doğrulayıcısını çağırır; devreler değişmez. Cihaz ve devtool ispatlarını
buradan üretir. *İş:* Rust. *Karar:* Faz 11b, "PR 4b'nin bölünmesi".

### `crates/circuits/tests/voter_proofs.rs`
**Özet:** İki seçmen ispatı: dürüst ispatlar doğrulanıyor; yanlış kök, oylama kimliği, C_e, N_e, seçenek dışı oy ve değiştirilmiş açık girdi reddediliyor.

Hile yapan ispatlayıcı (cheating prover), kısıtları sağlamayan bir iz (trace) üzerinde çalıştırılarak
modellenir. Her devre değeri devre dışı referansla (`zkv_core::derive`) karşılaştırılır; oynanmış ispat
baytları da reddedilir. Servislerin ispat baytlarını aldığı tek kapı `decode_canonical` de burada sınanır
(sondaki fazla bayt, kesik ya da aşırı büyük girdi reddedilir). *İş:* Rust (~1 dk). *Karar:* Faz 2 kabul ölçütleri (PROGRESS.md).

### `crates/circuits/tests/voter_proofs_bb8.rs`
**Özet:** BabyBear⁸ profilinin seçmen ispatları: devre değerleri geniş türetmelerle aynı; dürüst ispatlar doğrulanıyor; olumsuz durumlar ve öteki profilin ispatları reddediliyor.

Olumsuz durumlar: yanlış kök, oylama kimliği, başkasının C_e'si ve N_e'si, seçenek dışı oy, değiştirilmiş açık girdi,
bozuk ispat baytları, oy yerine anket ispatı ve tersi. Geniş takımda dar takımda olmayan girdi hücreleri var
(s'nin sıfır dolgusu, oylama kimliğinden sonraki sıfırlar, Merkle düğümünün sıfırı ve etiketi). Test her birine
sıfır dışı bir değer yazar, permütasyonu dürüstçe yeniden hesaplar ve açık değeri yeni çıktıya taşır; bunu yalnızca
o hücrenin kısıtı reddedebilir. Bu kısıtlar olmasaydı aynı s için ikinci bir N_e verilebilirdi. *İş:* Rust.
*Karar:* Faz 11b.

### `crates/circuits/tests/trace_height.rs`
**Özet:** Doğrulayıcılar yalnızca 2⁸ satırlık izin (trace) ispatını kabul ediyor: başka yükseklikteki geçerli bir oy ya da izin ispatı reddediliyor.

Yüksekliği ispat taşır, yani ispatlayıcı seçer. Hak sahibi bir seçmen dolgu satırlarını çoğaltarak ya da keserek başka
yükseklikte geçerli bir ispat üretebilir; böyle tek bir oy sayılsaydı bütün seçimin birleştirmesi başarısız olurdu. Test
önce Plonky3'ün kendi doğrulayıcısının ispatı kabul ettiğini gösterir, sonra bizimkinin yalnızca yüksekliği yüzünden
reddettiğini. İki profilde izin, oy ve anket doğrulayıcılarının altısı da denetlenir. *İş:* Rust. *Karar:* Faz 15, "İz yüksekliği".

### `crates/circuits/tests/survey.rs`
**Özet:** Anket ispatı yalnızca N_e'nin sahibi için ve yalnızca kendi yanıtı için doğrulanıyor; yayımlanmış oy ispatı anket yanıtı, anket ispatı da oy olarak geçmiyor.

Başkasının N_e'si (sonuçtan sonra herkese açık), öteki yanıt, başka oylama kökü ve başka oylama kimliği reddedilir. Seçenek
sayısının anket ispatını oylamaya bağlamadığı da yazılıdır (açık girdideki oy hep 0'dır); bağlayan, imzalı oylama kökü ve oylama
kimliğidir. *İş:* Rust. *Karar:* Faz 11, "Ankette başkasının adına yanıt".

### `crates/circuits/tests/aggregation.rs`
**Özet:** Bir grubun oy ispatlarının özyinelemeli birleştirilmesi: dürüst birleşim doğrulanıyor; çift N_e, geçersiz alt ispat, karışık oylama, yanlış sayı reddediliyor.

Birleşik ispat, sayımın her oy ispatından doğru türetildiğini gösterir; doğrulama anahtarının şablona bağlı
olmadığı ve her seçmenin fişini doğrulayabildiği de burada denetlenir. *İş:* Ağır.

### `crates/circuits/tests/groups.rs`
**Özet:** Bütün seçim: grupların zincirlenmesi ve birleştirilmesi, grup sınırını aşan çift oyun reddi, tek sayıda katılım; son ispatın anahtarı yalnızca şekle bağlı.

Son ispatı az sayıda ara ispatla denetlemek, o ispatlar anahtarı değiştiremediği için güvenlidir: bir oylamanın
ispatlarından kurulan anahtar öteki oylamanın son ispatını kabul eder; eksik, oynanmış ya da iki oylamadan
karışık örnek reddedilir. *İş:* Ağır. *Karar:* Faz 11, "Ara katman ispatları".

### `crates/circuits/tests/bb5_trial.rs`
**Özet:** BabyBear⁵ hiding oy ispatlarını birleştirme denemesi: tanık düzeyinde çalışıyor, sabitlenmiş recursion sürümünde dış ispat kurulamıyor.

Bir kanarya (canary) testidir: recursion kütüphanesi bu desteği kazanırsa test kırılır ve profil kararı
yeniden açılır. *İş:* Ağır. *Karar:* Faz 2, "BabyBear⁵ birleştirme denemesi".

---

## Bağımsız doğrulama çekirdeği: `crates/verify`

Bir oylamayı yalnızca Arweave ve Ethereum'daki açık kayıtlardan denetler; ağ kodu içermez, isteği çağıran yapar.
Testlerde ağ geçidi ve Ethereum düğümü bellektedir; kayıtlar gerçek imzalar ve gerçek oy ispatlarıdır.

### `crates/verify/src/lib.rs`
**Özet:** Denetimlerin ortak hükmü: okunamayan kayıt "geçerli" sayılmıyor, yanlış kaydı da gizlemiyor.

*İş:* Rust. *Karar:* Faz 11, "Doğrulayıcının iki yolu".

### `crates/verify/tests/records.rs`
**Özet:** Dürüst oylama geçiyor; bozulan, eksik, başka yayıncıdan gelen ve birbiriyle çelişen her kayıt ayırt ediliyor; hiçbir istekte N_e yok.

Yayıncı, sözleşme ve kurum adresleri yalnızca sabitlenmiş admin anahtarıyla imzalı bildirgeden gelir. Yanlış kayıt
"kaldı", okunamayan kayıt "denetlenemedi" sonucunu verir. Fiş sunucunun anahtarıyla denetlenir; listeyle çelişen
geçerli fiş itiraz kanıtı olarak ayrılır. Oy listesi imzalı değildir: imzalı sonuçla aynı bulunmadan kimsenin oyu
hakkında bir şey söylenmez. Sıfır oylu oylama ve hazırlığın erken bitişi de sınanır. *İş:* Rust.
*Karar:* Faz 11, "Doğrulayıcının iki yolu".

### `crates/verify/tests/records_bb8.rs`
**Özet:** BabyBear⁸ oylaması: dürüst oylama yalnızca tam yeniden sayımla "geçerli"; ispatsız sonuç paketi, SHA-256(N_e) kaydı ve geniş fiş denetleniyor; yeniden sayım yanlış oyu, çift kaydı, bozuk ispatı ve eksik ispatı buluyor.

Birleşik ispat olmadığı için yeniden sayım çalışmadan hüküm "tam denetlenemedi" kalır. Öteki profilin paketi ve ağaçları,
oynanmış ispatsız paket, N_e yerine SHA-256'sı olmayan kayıt reddedilir. Yeniden sayımda: başka oy taşıyan öğe "uyuşmuyor",
aynı N_e için iki farklı öğe "çelişki", çevrilmiş ispat baytı "ispat geçersiz", yer değiştirmiş öğe ve dar adla yayımlanmış ispat
"uyuşmuyor", yayımlanmamış ispat "denetlenemedi" verir. Sıfır oylu BabyBear⁸ oylaması da sınanır. *İş:* Rust. *Karar:* Faz 11b,
"PR 4'ün bölünmesi".

### `crates/verify/tests/final_proof.rs`
**Özet:** Üç gruplu bir oylamanın son ispatı yalnızca yayımlanan kayıtlardan doğrulanıyor (kısa yol ve bütün katmanlar); eksik, oynanmış ya da başka oylamanın katmanı ve başka sonuç söyleyen ispat reddediliyor.

Eksik katman "denetlenemedi", bozuk katman "kaldı" sonucunu verir. Sıfır oylu oylamada denetlenecek ispat yoktur
(bu test ağır değildir). *İş:* Ağır. *Karar:* Faz 11, "Ara katman ispatları".

---

## Veritabanı: `crates/db`

### `crates/db/src/migrate.rs`
**Özet:** Göçlerdeki CHECK listeleri API'deki durum türlerinin hepsini kapsıyor.

Bütün göç dosyaları servislerin kullandığı listeden okunur; yeni bir dosya testte ayrıca yazılmaz. *İş:* Rust.

### `crates/db/src/audit.rs`
**Özet:** Denetim kaydının eylem adları birbirinden farklı, sabit ve veritabanı kuralına uygun sözcükler.

Kaydın zamanı vardır; bu yüzden içinde bir seçmenin yaptığı hiçbir şey yer almaz. *İş:* Rust.
*Karar:* Faz 10, "Denetim kaydı".

### `crates/db/src/arweave.rs`
**Özet:** Arweave yükleme işinin yükü yalnızca `arweave_items` satırının numarasını taşıyor.

İş yükü seçmen verisi taşımaz; baytları Rust hazırlayıp `arweave_items`'a yazar, yazıcı oradan okur. Oylama
sunucusu ve birleştirici aynı yardımcıyı kullanır. *İş:* Rust. *Karar:* Faz 5, S5.2; Faz 8, "Kuyruk işleri".

### `crates/db/src/connect.rs`
**Özet:** Şema adı ayardan geliyor ve yalnızca düz tanımlayıcı olabiliyor; şema sıfırlama `public`'i ve dev dışını reddediyor.

Uçtan uca test kendi `e2e` şemasını sıfırlar; geliştirme verisi (`public`) ve dev dışı ortamlar bu komuta
kapalıdır. Şema adı SQL'e yapıştırıldığı için tırnak, büyük harf ve ayırıcı reddedilir. *İş:* Rust.
*Karar:* Faz 8, "e2e ayarları".

### `crates/db/src/progress.rs`
**Özet:** Canlı izlemenin notları: çok parçalı bir adım en çok 40 not üretiyor ve sonuncusu hep var; sözcükler birbirinden farklı ve veritabanı kuralına uygun.

*İş:* Rust. *Karar:* "Panelde canlı izleme".

### `crates/db/src/queue.rs`
**Özet:** İş kuyruğu hata türleri düz sözcük; tür adları gidip dönüyor.

Başarısız denemenin hata türü veritabanına yazılır; istek verisi taşıyabilecek serbest bir ileti
asla yazılmaz. *İş:* Rust.

### `crates/db/src/voting.rs`
**Özet:** Katılım sayıları durumlara ve ret nedenlerine doğru gruplanıyor.

*İş:* Rust. *Karar:* Faz 5, S5.2.

### `crates/db/tests/access.rs`
**Özet:** Erişim ayrımı: her rol yalnızca kendi veritabanına bağlanıyor ve kendine yetki veremiyor.

Oylama servisleri e-Devlet'in kimlik ↔ K tablosunu hiçbir koşulda okuyamamalı. *İş:* PostgreSQL.
*Karar:* Faz 3, "Teknik kararlar".

### `crates/db/tests/migrations.rs`
**Özet:** Göçler uygulanıyor ve ikinci kez çalışınca bir şey değişmiyor; IP sütunu yok; zaman damgası yalnızca yönetim tablolarında ve canlı izlemenin notlarında; eski biçimli bildirge varsa göç duruyor.

Oy işlemede zaman damgası yoktur (gizlilik); bunu şema düzeyinde testle sabitler. *İş:* PostgreSQL.
*Karar:* "Önceden alınmış kararlar" (oy işleme).

### `crates/db/tests/progress.rs`
**Özet:** Canlı izlemenin notları verildikleri sırayla yazılıyor ve yeniden eskiye, yalnızca kendi oylaması için okunuyor; yazılamayan not işi durdurmuyor; tablo sabit sözcük ve toplamdan başkasını kabul etmiyor.

Tablo zaman tuttuğu için bir oyu ya da seçmeni anlatabilecek bir değer giremez. *İş:* PostgreSQL. *Karar:* "Panelde canlı izleme".

### `crates/db/tests/queue.rs`
**Özet:** İş kuyruğu: eşzamanlı işçiler her işi tam bir kez alıyor, çöken işçi iş kaybettirmiyor, NOTIFY ile uyanma, başarısızlık sayacı; yönetimin geri koyduğu iş sıfırdan sayılıyor ve bekleyen işçiyi uyandırıyor.

Çökme, gerçek bir alt sürecin `SIGKILL` ile öldürülmesiyle denenir (`crash child` testi o alt süreçtir).
İşin yazımları işle birlikte onaylanır ya da geri alınır. *İş:* PostgreSQL. *Karar:* Faz 3, "Teknik kararlar".

### `crates/db/tests/spending.rs`
**Özet:** Oylamanın harcamaları: Ethereum işleminin ücreti bir kez kaydediliyor ve aynen okunuyor (bigint'i aşan tutarlar dahil); Arweave kredisi öğe türüne göre toplanıyor; kurala uymayan satırı veritabanı reddediyor; Sepolia sınırına verilen onay bir kez sayılıyor ve bekleyen yazımı kuyruğa geri koyuyor.

Ücret gas × etkin gas fiyatına eşit olmak zorunda; yerel kopyanın (`anvil-fork`) işlemi ve veritabanında olmayan oylama kaydedilmez. *İş:* PostgreSQL. *Karar:* Faz 12, "Harcamaların kaydı"; Faz 14, "Sepolia harcama sınırı".

### `crates/db/tests/uniqueness.rs`
**Özet:** Tekillik: C_e oylama başına bir kez kabul, N_e bir kez sayılıyor, izin bir kez saklanıyor, kimlik başına tek etkin kayıt, Arweave öğesi bir kez var.

Çift oy ve çift izin veritabanı indeksleriyle de engellenir; uygulama hatası tek başına yetmez. Arweave
öğesi oylama ve tür başına (oy ispatında N_e, ara katman ispatında yer başına) bir kez bulunur; yüklenmeden baytı silinemez, index ve
parça kimlikleri birlikte yazılır. *İş:* PostgreSQL. *Karar:* Faz 8, "Kuyruk işleri".

### `crates/db/tests/voting.rs`
**Özet:** Sayılan oyun her zaman geçerli ispatı ve fişi var; takvim sıralı; karar bildirimi işlemle gidiyor; aday başına sayım kapanıştan önce yok.

Göç `0002`'nin kısıtları: geçerliliği henüz bilinmeyen (`NULL`) bir ispatla oy sayılamaz (SQL'de `NULL`
bir CHECK'i geçirdiği için açıkça sınanır). Bekleyen isteği uyandıran `NOTIFY` yalnızca iç satır numarasını
taşır. Admin oylama sürerken yalnızca katılımı görür; aday başına sayım `counting` evresinde açılır ve
yalnızca sayılan oyları içerir. *İş:* PostgreSQL. *Karar:* Faz 5, S5.2.

---

## Ağ ve TLS: `crates/net`

### `crates/net/src/lib.rs`
**Özet:** Şifresiz HTTP yalnızca loopback'te; kuantum sonrası grup öncelikli; bozuk PEM içeriği yankılanmadan reddediliyor.

*İş:* Rust. *Karar:* Faz 4, "Teknik kararlar" (TLS ortak modülü).

### `crates/net/src/client.rs`
**Özet:** Servisler arası istemcinin uç adresi ayrıştırması: yalnızca `şema://ana-makine[:port]`; TLS ile şema uyumlu olmalı.

Yol, sorgu ya da kullanıcı bilgisi içeren bir adres reddedilir: istemci yalnızca yapılandırılmış eşe gider.
*İş:* Rust. *Karar:* Faz 5, "Teknik kararlar".

### `crates/net/src/http/guard.rs`
**Özet:** CSRF katmanının parçaları: izinli Origin listesi, JSON ve OHTTP (`message/ohttp-req`) içerik türleri.

e-Devlet mock'tan taşındı; e-Devlet ve oylama sunucusu aynı kapıyı kullanır. *İş:* Rust. *Karar:* Faz 4,
"Tehdit modeli"; Faz 5, "Ortak HTTP kodu".

### `crates/net/src/http/limiter.rs`
**Özet:** Adres başına hız kovası (token bucket) doluyor, IPv6 /64 ile gruplanıyor, sınırlar pozitif olmalı; büyüyen tablo temizleniyor, ama her istekte değil.

Bellekte tutulur; adres hiçbir yere yazılmaz. *İş:* Rust. *Karar:* Faz 4, "Teknik kararlar".

### `crates/net/src/http/peers.rs`
**Özet:** Ağ geçidi adres listesi yalnızca tam IP kabul ediyor; dev dışında ağ geçidi dışından gelen seçmen isteği reddediliyor; ağ geçidi ile doğrudan adreslerin sınırları ayrı.

Seçmenin cihazı doğrudan bağlanırsa kendi IP'sini gösterir; bu kural yanlış ayarlı bir istemcinin
kimliksizliğini sessizce kaybetmesini önler. *İş:* Rust. *Karar:* Faz 6, "Ağ geçidi ve kimliksiz uçlar".

### `crates/net/src/http/mod.rs`
**Özet:** Sıkı gövde ayrıştırma: bilinmeyen alan ve yanlış sürüm reddediliyor, hata iletisi girdiyi yankılamıyor.

*İş:* Rust. *Karar:* Faz 4, "Bayt testleri ve istemci denetimleri".

### `crates/net/tests/client.rs`
**Özet:** Servisler arası istemci: loopback'te düz HTTP, başka adrese düz HTTP bağlanmadan reddediliyor, gövde sınırı, TLS'te yalnızca yapılandırılmış güven çapası, POST'ta yalnızca en az başlık (web uygulamasının yerine geçen istemci, ör. devtool, yalnızca sabit bir `Origin` ekleyebiliyor).

Oylama sunucusu uygunluk ağacını e-Devlet'ten bununla çeker; içerik ayrıca ML-DSA imzasıyla denetlenir.
Aktarıcı ve ağ geçidi istekleri POST ile iletir; gönderilen başlıklar asıl göndereni ele vermez.
*İş:* Rust. *Karar:* Faz 5, "Teknik kararlar"; Faz 6.

### `crates/net/tests/limits.rs`
**Özet:** Dinleyicinin sınırları: yavaş gelen gövde bırakılıyor, sınırın üstündeki bağlantı reddedilmeyip sırasını bekliyor, cevabını okumayan istemci yerini kaybediyor, ömrü dolan bağlantıda süren istek bitiriliyor.

İstekler TCP üzerinden elle yazılır; düzgün bir istemci bunların hiçbirini yapmaz. Sınırlar testte kısadır; servislerin değerleri
`Limits::default`'tadır. *İş:* Rust. *Karar:* Faz 15, "Bağlantı sınırları".

### `crates/net/tests/tls.rs`
**Özet:** Gerçek el sıkışma X25519MLKEM768 kullanıyor; TLS 1.2 reddediliyor; oturum devamı (resumption) kapatılabiliyor.

Oturum devamı, aynı istemcinin iki isteğini bağlayabilecek bir iz bırakır; kimliksiz uçta kapalıdır.
*İş:* Rust. *Karar:* Faz 4, "Tehdit modeli".

---

### `crates/net/src/metrics.rs`
**Özet:** İstekler yol şablonuyla sayılıyor (yoldaki oylama kimliği etikete girmiyor); metrik dinleyicisi yalnızca `GET /metrics` cevaplıyor.

*İş:* Rust. *Karar:* Faz 12, "Canlı metrikler".

## Canlı metrikler: `crates/metrics`

### `crates/metrics/src/lib.rs`
**Özet:** Prometheus metin biçimi (sayaç, gösterge, histogram) birebir yazılıyor; etiket değerleri gizlilik kuralından geçiyor: uzun hex dizisi (N_e, C_e, K, oylama kimliği, adres), IP adresi ve `@` etikete giremiyor; HTTP yolları yalnızca şablon olarak ve sınırlı sayıda.

Etiket değerleri program metnindeki sabitlerdir (`&'static str`); çalışma anındaki tek etiket, yönlendiricinin yol
şablonudur. `check_private` testlerin bütün bir metrik çıktısına uyguladığı denetimdir. *İş:* Rust. *Karar:* Faz 12,
"Canlı metrikler".

---

## Oblivious HTTP: `crates/ohttp`

Seçmenin kimliksiz isteklerini aktarıcı (relay) ve ağ geçidi (gateway) üzerinden taşıyan RFC 9458
çerçevesi. Burada bir hata, isteğin aktarıcıya açık görünmesine, başka bir anahtara gitmesine ya da
boyutundan ne olduğunun anlaşılmasına yol açar. Testler crate'in içindedir (`src/tests/`), çünkü RFC
örneği ve çapraz test yalnızca test derlemesinde bulunan takımları (X25519, AES-128-GCM) kullanır.

### `crates/ohttp/src/suite.rs`
**Özet:** KEM, KDF ve AEAD kimlikleri kayıtlı değerlerle uyuşuyor; sunulmayan algoritmalar ve test takımları yapılandırmadan seçilemiyor.

X-Wing `0x647a`, ML-KEM-768 `0x0041`; açık anahtar ve kapsüllenmiş anahtar (encapsulated key) boyutları
taslaklardaki değerler. *İş:* Rust. *Karar:* Faz 6, "KEM".

### `crates/ohttp/src/config.rs`
**Özet:** Anahtar yapılandırması (key config) ve listesi gidip dönüyor; kesilmiş, fazla baytlı, bilinmeyen algoritmalı ya da yinelenen girdi reddediliyor.

Liste yönetimin imzaladığı içeriktir; tek bir okuması olmalı. *İş:* Rust. *Karar:* Faz 6, "Ağ geçidi
anahtar yapılandırması".

### `crates/ohttp/src/padding.rs`
**Özet:** İstek ve yanıtlar sabit kova boyutuna dolguluyor; dolgu yalnızca sıfır; aktarıcının kabul ettiği boyutlar doğru; BabyBear⁸ oylamasının küçük ve büyük isteği aynı iki kovayı alıyor.

Durum sorgusu ile oy aynı boyutta görünür. Bilinmeyen uzunluklu biçim (indeterminate-length) ve kova
dışı boyut reddedilir. *İş:* Rust. *Karar:* Faz 6, "Dolgu, hız sınırı, zamanlama".

### `crates/ohttp/src/delay.rs`
**Özet:** İstemcinin rastgele beklemesi `[0, en çok]` aralığında kalıyor ve sabit değil.

*İş:* Rust. *Karar:* Faz 6, "Dolgu, hız sınırı, zamanlama".

### `crates/ohttp/src/tests/rfc9458.rs`
**Özet:** RFC 9458 Ek A örneği bayt bayt: yapılandırma, `info`, isteğin çözülmesi, dışa aktarılan sır (exported secret), yanıt anahtarı ve şifreli yanıt.

İstemci tarafının geçici anahtarı (ephemeral key) `hpke-rs`'te dışarıdan verilemediği için istemci
`info` dizisiyle ve çapraz testle denetlenir. *İş:* Rust. *Karar:* Faz 6, "Teknik kararlar".

### `crates/ohttp/src/tests/interop.rs`
**Özet:** RFC yazarının `ohttp` crate'iyle iki yönde çapraz test: aynı tohumdan aynı X-Wing anahtarı, onların istemcisi bizim ağ geçidimize, bizim istemcimiz onların ağ geçidine.

O crate X-Wing için RustCrypto'yu kullanır; bu, libcrux'ın X-Wing'ini bağımsız ikinci bir uygulamayla
karşılaştırır. *İş:* Rust. *Karar:* Faz 6, "S6.1 OHTTP kütüphanesi".

### `crates/ohttp/src/tests/tampering.rs`
**Özet:** Gerçek takımlarla (X-Wing, ML-KEM-768, AES-256-GCM) gidiş-dönüş; bit çevirme, başka anahtar, başka KEM, düşürülmüş takım ve başka isteğin yanıtı reddediliyor.

KEM değişince eski yapılandırmayla gelen istek "bilinmeyen anahtar" alır. *İş:* Rust. *Karar:* Faz 6, "KEM".

---

## e-Devlet mock: `services/edevlet-mock`

### `services/edevlet-mock/src/counters.rs`
**Özet:** e-Devlet'in sayaçları metrik olarak okunma anında yayımlanıyor; etiketlerde istekten gelen bir değer yok.

Sayaçlar servisin trafiğe dair tuttuğu tek kayıttır; metrikler onları olduğu gibi gösterir. *İş:* Rust. *Karar:* Faz 4;
Faz 12, "Canlı metrikler".

### `services/edevlet-mock/src/accounts.rs`
**Özet:** Yalnızca `TEST-` kimlikleri; Argon2id maliyet alt sınırı; parola hash'leme ve doğrulama.

*İş:* Rust.

### `services/edevlet-mock/src/elections.rs`
**Özet:** Sayı bantları ve küçük hücrelerin gizlenmesi.

Küçük sayılar tek tek seçmenleri belli edebilir. *İş:* Rust. *Karar:* Faz 4, "Teknik kararlar".

### `services/edevlet-mock/src/limiter.rs`
**Özet:** Hız sınırı: adres kovası e-Devlet değerleriyle (20 / dakikada 20), kimlik başına bekleme artıyor ve üst sınırlı; geliştirme muafiyeti yalnızca adres kovasını atlıyor (kimlik beklemesi kalıyor) ve APP_ENV=dev dışında reddediliyor.

Adres kovasının kendisi `crates/net/src/http/limiter.rs`'de sınanır.

*İş:* Rust. *Karar:* Faz 4, "Teknik kararlar".

### `services/edevlet-mock/tests/registration.rs`
**Özet:** Kayıt ucu: yalnızca TEST kimlikleri, tek etkin K ve K'nin bir daha kullanılamaması, hız sınırı, CSRF, sıkı ayrıştırma, bit çevirme; her kayıt iki profilin K'sini birlikte taşıyor ve iki onay alıyor.

Yanlış parola ile bilinmeyen kimlik dışarıdan ayırt edilemez. *İş:* PostgreSQL. *Karar:* Faz 4, "Tehdit modeli".

### `services/edevlet-mock/tests/permits.rs`
**Özet:** Oylama yolu: uygunluk talebi, kesimde ağaç, kimliksiz uç kuralları, izinler ve sayılar, bit çevrilmiş izin istekleri; hazırlığın yönetim imzasıyla erken bitmesi; BabyBear⁸ oylamasında geniş ağaç ve geniş izin, öteki profilin izin isteğinin reddi.

Kimliksiz uç Cookie/Authorization başlığı kabul etmez; bir izin isteğinin hiçbir biti bozulmuşken izin
verilmez. Erken bitirmede başka imza, geçmiş ya da ilan edilen aralığın dışındaki an, başka oylama ve farklı ikinci
ileti reddedilir; imzalı andan sonra izin verilmez. *İş:* PostgreSQL. *Karar:* Faz 4, "Tehdit modeli"; Faz 10.

### `services/edevlet-mock/tests/gateway.rs`
**Özet:** Dev dışında izin isteği yalnızca ağ geçidinin adresinden kabul ediliyor, doğrudan bağlanan cihaz 403 alıyor; uygunluk ağacı herkese açık; iki hız sınırı uygulanıyor.

Faz 6'dan önce izin ucunda adres sınırı yoktu. *İş:* PostgreSQL. *Karar:* Faz 6, "Ağ geçidi ve
kimliksiz uçlar".

---

## Oylama sunucusu ve doğrulama işçisi: `services/voting-server`, `services/verifier-worker`

### `services/voting-server/tests/elections.rs`
**Özet:** Bildirge yalnızca admin imzasıyla ve bir kez yayımlanıyor; uygunluk ağacı ancak doğrulanınca alınıyor; oylama ağacı dondurulup imzalanıyor; oylama listesi imzalı bildirgeleri en son bitenden başlayarak veriyor; aday resimleri bildirgeyle birlikte gelip topluca veriliyor; uç kuralları ve hız sınırı.

Faz 4'ten devreden iş: oylama sunucusu e-Devlet'in ağacını kesimden sonra çeker; sahte imzalı, yaprağı
değiştirilmiş ya da eksik, başka derinlikli ağaç saklanmaz, her sorun bir kez loglanır. Bekleyen bir
taahhüt ağacın dondurulmasını bekletir; admin'in kökü taslakla birebir aynı olmalıdır; yayımlanan ağaçta
her yaprak e-Devlet izniyle doğrulanır (ballot stuffing'e karşı). Kimliksiz dinleyici Cookie/Authorization
ve yabancı Origin kabul etmez; POST'lar adres başına sınırlıdır. Resmi eksik, başka ya da fazla olan bildirge hiç
yayımlanmaz; resimler Arweave kuyruğuna girmez. *İş:* PostgreSQL. *Karar:* Faz 5, Faz 10.

### `services/voting-server/tests/commitments.rs`
**Özet:** Taahhüt gerçek uygunluk ispatıyla bir kez kabul ediliyor; ucuz denetimler kaydetmeden reddediyor; geçersiz ispat geçerliyi engellemiyor; aynı anda iki kopyadan biri kabul; hazırlık yönetim imzasıyla erken bitiyor.

Bozuk izin, sonda fazladan baytlı ya da çöp ispat hiç kaydedilmez; başka seçmenin ispatı kaydedilip
`invalid_proof` ile reddedilir. Bekleyen sınırı aşılınca cevap "meşgul"dür. Durum, C_e URL'de değil
gövdede sorulur. Erken bitirmede kabul edilmiş taahhütler dondurulan ağaçtadır, imzalı andan sonra gelen alınmaz ve
oylama ilan edilen saatten önce açılmaz. *İş:* PostgreSQL. *Karar:* Faz 5, Faz 10.

### `services/voting-server/tests/ballots.rs`
**Özet:** Kabul ölçütleri: önce geçersiz sonra geçerli oyda geçerli sayılıyor; iki geçerli oyda büyük numara önce doğrulansa da küçük numara sayılıyor; biri sayılınca aynı N_e'nin öteki ispatları doğrulanmıyor; kaydı süren oyu aynı N_e'li sonraki oy geçemiyor; fiş sunucu anahtarıyla doğrulanıyor; kapanış.

Sıralı karar kuralı (task.md §3.5) gerçek oy ispatları ve gerçek işçiyle sınanır: işçi bir işi
atlayacak biçimde tutulur ve doğrulama sırası tersine çevrilir. Testin şemasındaki bir tetikleyici (trigger) bir oyu sıra
numarasını aldıktan sonra bekletir: aynı N_e'li ikinci oy onu beklemelidir. Kapanışta reddedilen ispatlar silinir
(S5.1), sayılan oylar Arweave kuyruğuna N_e sırasıyla (oy verme sırasıyla değil) girer ve aday başına
sayım ancak o zaman görünür (S5.2). Loglarda N_e ve C_e yoktur. *İş:* PostgreSQL. *Karar:* Faz 5, S5.1,
S5.2; Faz 8, "Etiketler ve Kind değerleri".

### `services/voting-server/tests/tampering.rs`
**Özet:** Bit çevrilmiş taahhüt ve oy istekleri asla kabul edilmiyor ya da sayılmıyor; bozulmamış istek sonra çalışıyor.

İmza ve ispat dışındaki her bit, onların içinde yayılmış örnekler çevrilir. Her sonuç ya kaydetmeden ret
ya da kaydedilip işçinin reddidir. *İş:* PostgreSQL. *Karar:* Faz 5.

### `services/voting-server/tests/gateway.rs`
**Özet:** Dev dışında seçmen uçları (anket dahil) yalnızca ağ geçidine yanıt veriyor (doğrudan istemci 403); uçtan uca gerçek ispatlarla taahhüt ve oy aktarıcı ile ağ geçidi üzerinden gidiyor, fiş doğrulanıyor; aynı s'li iki cihazdan ilk varan geçerli oy sayılıyor.

Okuma uçları ve yönetimin uçları doğrudan erişilebilir kalır; ağ geçidinin ortak tavanı ve adres başına
sıkı sınır ayrı ayrı sınanır. Aynı s'li iki cihaz aktarıcı üzerinden, belirgin arayla oy gönderir: ilk varan
geçerliyse sayılır ve ikinci cihaz onun fişini görür; ilk varanın ispatı geçersizse ikinci sayılır.
*İş:* PostgreSQL. *Karar:* Faz 6, "Ağ geçidi ve kimliksiz uçlar"; Faz 9, "Aynı N_e'li iki oy, farklı cihazlar".

### `services/voting-server/tests/result.rs`
**Özet:** Birleştirme her oy ispatı ve liste Arweave'e çıkınca bir kez kuyruğa giriyor; admin tam olarak birleştirilen sonucu imzalıyor; imzalı sonuç ve yayın bilgisi N_e içermeden okunuyor; oylama zincir ve Arweave bitince `final` oluyor; hiç oy kullanılmamış oylama da aynı yoldan `final` oluyor.

Sonuç imzalanmadan önce tam yeniden sayımın verisi Arweave'de olmalıdır. Başka anahtarla, başka oylama
için ya da değiştirilmiş sayımla imzalanmış sonuç reddedilir; aynı sonucun tekrarı bir şey değiştirmez ve
zincir yazımı bir kez kuyruğa girer. Birleştirici, zincir ve Arweave adımları SQL ile taklit edilir.
Cihazın sonuç denetimi (imza, oylama, seçenek sayısı, toplamlar) da burada sınanır. Sıfır oylu oylamada
yayımlanan oy listesi boştur ve sayım sıfırdır; imza geçidi ve zincir yazımı yine aynıdır. O oylamanın
denetim kaydı baştan sona okunur: yönetimin her imzası ve sistemin her evre geçişi bir kez, reddedilen imza hiç.
*İş:* PostgreSQL. *Karar:* Faz 8, "Kuyruk işleri"; Faz 9, "Oylama sunucusuna üç okuma ucu"; Faz 10, "Sıfır oy".

### `services/voting-server/tests/survey.rs`
**Özet:** Anket yalnızca sonuç ilan edilince ve yalnızca sayılmış N_e için açılıyor; başkasının ispatı, öteki yanıtın ispatı ve yayımlanmış oy ispatı reddediliyor; ilk geçerli yanıt kesin; yalnızca toplamlar yayımlanıyor.

Reddedilen hiçbir istek veritabanına girmez; tablo yalnızca (oylama, N_e, yanıt) tutar; hiçbir log satırında N_e yoktur. Sonuç
öncesi adımlar `result.rs`'te sınandığı için oylama `final`'e SQL ile getirilir. *İş:* PostgreSQL.
*Karar:* Faz 11, "Anket — teknik".

### `services/voting-server/tests/babybear8.rs`
**Özet:** Bir BabyBear⁸ oylaması kesimden kapanışa: geniş uygunluk ağacı alınıyor (dar ağaç alınmıyor), geniş izinli taahhütler ve BabyBear⁸ ispatları kabul ediliyor, başka seçmenin ispatı reddediliyor, geniş oylama ağacı imzalanıp açılıyor, oylar BabyBear⁸ fişi alıyor, kapanışta her oy 60 baytlık N_e'siyle ve geniş liste Arweave kuyruğuna giriyor; öteki profilin gövdesi her uçta reddediliyor.

İspatlar gerçektir (stark_bb8). *İş:* PostgreSQL. *Karar:* Faz 11b, "Servisler — teknik (PR 3b)".

### `services/verifier-worker/src/metrics.rs`
**Özet:** Kuyruktaki en eski işin yaşı, veritabanına zaman yazmadan, örneklerin en büyük iş numarasından doğru hesaplanıyor; bir işin süresinin her anı tam bir adıma yazılıyor (alma, okuma, ispat denetimi, imza, karar, commit).

`jobs` tablosu bilerek zaman tutmaz (oy başına zaman kaydı yok); yaş bellekteki örnek noktalarından çıkarılır, bir örnek
aralığı içinde doğrudur. *İş:* Rust. *Karar:* Faz 12, "Canlı metrikler"; Faz 14, "İşçinin eşzamanlılığı ve Postgres ayarı".

### `services/verifier-worker/tests/crash.rs`
**Özet:** İşçi işin ortasında SIGKILL ile öldürülüp yeniden başlatılınca hiçbir iş kaybolmuyor, her şey kurala göre karara bağlanıyor ve çıktısında N_e/C_e yok.

İşçi gerçek bir alt süreçtir; ikinci süreç bütün bekleyenleri bitirir: bir C_e bir kez kabul, her N_e'nin
ilk geçerli oyu sayılır, fişler doğrulanır, kuyrukta iş kalmaz. Alt süreçlerin stderr'i hex ve base64
olarak seçmen değeri için taranır. *İş:* PostgreSQL. *Karar:* Faz 5.

---

## Yönetim API'si: `services/admin-api`

Panelin ve admin CLI'ın sorduğu servis. Özel anahtar tutmaz ve hiçbir geçidi kendisi açmaz; imzaları e-Devlet ve
oylama sunucusu kendileri doğrular.

### `services/admin-api/src/auth.rs`
**Özet:** Giriş sorusu bir kez kullanılıyor ve süresi doluyor; bekleyen soru sayısı sınırlı; oturum çerezi iki kez gelirse kabul edilmiyor.

*İş:* Rust. *Karar:* Faz 10, "Panel oturumu".

### `services/admin-api/src/files.rs`
**Özet:** Sonuç klasöründen yalnızca sonuç dosyaları listeleniyor; bağlantı (symlink), gizli dosya ve derin klasör atlanıyor.

*İş:* Rust. *Karar:* Faz 10, "Sonuç imzası".

### `services/admin-api/src/prices.rs`
**Özet:** Oylama raporunun USD kurları: Coinbase'in ve Turbo'nun cevapları okunuyor; okunamayan kur 2026-12-20'nin yerel değerine dönüyor ve "yerel" diye işaretleniyor; ana ağ fiyatları (Coinbase'in SOL kuru, Turbo'nun 1 SOL'a verdiği winc, JSON-RPC `eth_gasPrice`) okunuyor, bozuk ya da sıfır cevap reddediliyor, okunamayan değer 2026-12-22'nin yerel değerine dönüyor; `PRICE_FEED=off` hiç istek atmıyor.

*İş:* Rust. *Karar:* Faz 12, "Harcamaların USD karşılığı", "Harcamaların kaydı"; Faz 13, "Rapor ekleri".

### `services/admin-api/tests/login.rs`
**Özet:** Giriş bağlantısı iki dakika içinde tek oturum açıyor; oturum süreyle, boşta kalınca ve çıkışla bitiyor; yalnızca yönetimin imzası giriyor; başka hiçbir uç oturumsuz yanıt vermiyor.

Veritabanında belirteçlerin yalnızca SHA-256'sı durur. Kendini yenileyen ekranın istekleri oturumu kullanılmış
saymaz. Oturum varken bile başka siteden başlatılan POST, `Origin`'i yüzünden reddedilir. *İş:* PostgreSQL.
*Karar:* Faz 10, "Panel oturumu".

### `services/admin-api/tests/drafts.rs`
**Özet:** Panelin taslağı geçerli, imzasız bir bildirgeye tamamlanıyor; bildirge taslağın istediği ispat profilini taşıyor (verilmezse BabyBear⁴); hatalı takvim, aday, resim ve profil reddediliyor; taslak yayımlanana kadar silinebiliyor.

Oylama kimliğini, ağları, sözleşmeleri, hesapları, BabyBear⁴'ün grup boyutunu ve üç açık anahtarı sunucu ekler;
panel grup boyutu seçemez. Sözleşme ya da hesap bilinmiyorsa neyin eksik olduğunu söyler. Taslak hiçbir şey
yayımlamaz. *İş:* PostgreSQL. *Karar:* Faz 10, "Yönetim API'si"; Faz 11b, "Cihaz, panel cevapları, devtool ve uçtan uca".

### `services/admin-api/tests/elections.rs`
**Özet:** Geçitler yönetimin imzasını bekliyor; aday başına sayım ve sonuç klasörü kapanıştan önce 403; BabyBear⁸ oylamasının uygunluk kökü ve imzalı sonucu geniş haliyle okunuyor; başarısız iş bir kez kuyruğa dönüyor; denetim kaydı sayfa sayfa, oylamaya ve eyleme göre okunuyor; oylama raporu kaydedilen işlemleri, yüklemeleri ve toplamlarını veriyor, içinde N_e yok; Sepolia harcama onayı yalnızca ekranda görülen sınır için ve bir kez geçerli, denetim kaydına yazılıyor; canlı izlemenin notları yeniden eskiye okunuyor, bilinmeyen oylama 404.

Canlı durum yalnızca toplamları söyler: N_e, oy satırının numarası ve oy hiçbir yanıtta yoktur. Sonuç
dosyaları listeyle eşleştirilir; `..` ve kodlanmış yol ayırıcıları klasörün dışına çıkmaz. *İş:* PostgreSQL.
*Karar:* "Önceden alınmış kararlar" (admin'in göremedikleri); Faz 10, "Yönetim API'si".

### `services/admin-api/tests/wallets.rs`
**Özet:** Cüzdan ve parmak izi yanıtlarında özel anahtar, seed, JWK alanı ve RPC adresi yok; bakiyeler düğümden okunuyor ve eşiğin altında uyarıyor; ulaşılamayan düğüm yalnızca boşluk bırakıyor.

Düğümler yerel bir taklittir; adreslerinde sahte bir API anahtarı vardır ve hata metinleri bu adresi yankılar.
30 saniye içindeki ikinci istek düğüme gitmez. OHTTP parmak izi yalnızca yönetimin imzaladığı yapılandırma için
gösterilir. *İş:* PostgreSQL. *Karar:* Faz 10, "Cüzdanlar".

---

## OHTTP aktarıcı ve ağ geçidi: `services/relay-mock`

### `services/relay-mock/tests/relay.rs`
**Özet:** Hedef cihazın IP'sini ve başlıklarını görmüyor; aktarıcı içeriği görmüyor; bütün istek ve yanıtlar aynı boyutta; ağ geçidi yalnızca seçmen uçlarını iletiyor; KEM değişimi; yalnızca aktarıcı ağ geçidini çağırabiliyor; aktarıcı adres başına sınırlıyor; reddedilen istemcinin gövdesi okunmuyor.

Cihaz kendi geri döngü adresinden (127.0.0.7) bağlanır ve `X-Forwarded-For`, `Forwarded`, `Via`,
`User-Agent` ile bir işaret başlığı gönderir; saplama (stub) hedef bunların hiçbirini görmez, eş adresi
ağ geçidinindir. Aktarıcıdan geçen baytlarda isteğin ve yanıtın düz metindeki işaretleri yoktur. İzin,
taahhüt, oy ve durum istekleri ile 40–5.000 baytlık yanıtlar tel üzerinde aynı uzunluktadır; gerçek en
büyük istek (200 KB ispat ve imzalı izin) tek kovaya, BabyBear⁸'in en büyük isteği (450 KB ispat ve geniş
izin) iki kovaya sığar. KEM ML-KEM-768'e geçince eski yapılandırmayla
gelen istek reddedilir, yenisiyle geçer. Ağ geçidi imzasız, süresi geçmiş ya da başka anahtar için
yapılandırmayla açılmaz. *İş:* Rust. *Karar:* Faz 6.

---

## Arweave yazıcı: `services/arweave-writer`

### `services/arweave-writer/test/format.test.mjs`
**Özet:** Öğe biçimi: parça sayısı ve boyutları, index'in Rust'la aynı denetimi, birleştirmede her özetin denetlenmesi; etiketlerde zaman ve sıra yok.

Ortak fikstür (`crates/api/fixtures/publication.json`) iki tarafın sabitlerini bağlar. Bir parçada çevrilen
bit, yer değiştirmiş ya da eksik parça, değiştirilmiş bütün özeti birleştirmede reddedilir. `Proof-Id`
yalnızca oy ispatındadır; N_e 64 (BabyBear⁴) ya da 120 (BabyBear⁸) küçük harfli hex olabilir. *İş:* Node.
*Karar:* Faz 8, "Öğe biçimi", "Etiketler ve Kind değerleri"; Faz 11b.

### `services/arweave-writer/test/config.test.mjs`
**Özet:** Profil uçları sabit; başka ağ geçidi, döngü dışı ArLocal ve CI/e2e'de arlocal dışı profil reddediliyor; sır dosyası 600 olmalı; ana ağ koruması ve komut satırı; `estimate` ve `topup` yerel profilde reddediliyor; `scripts/e2e`'nin doğrulayıcısı yazıcının ağ geçitlerini okuyor.

Okuma ağ geçidi yalnızca aynı profilin listesindeki adrese değişebilir (benzer görünen alan adı da
reddedilir). arweave-mainnet anahtarı (`ARWEAVE_MAINNET_MAX_AR`), bayt sınırı ya da yazılı onayı olmadan açılmaz. Testler gerçek `.env`'i
açmaz: geçici kopyalar ya da `ZKV_CONFIG=e2e` kullanılır. *İş:* Node. *Karar:* Faz 8, "e2e ayarları"; CLAUDE.md §2.

### `services/arweave-writer/test/funding.test.mjs`
**Özet:** turbo-dev ücretleri: tahmin (bayt, kredi, SOL, 1,5 kat sınır), cevapsız ya da 504 dönen fiyat ve bakiye sorusunun yeniden sorulması, turbo-dev'in çalışmayan parçalarının adlandırılması, harcama sınırında durma, SOL miktarının denetimi, işlem imzası ve `topup`'ın reddettiği durumlar; Arweave ana ağı koşusunun boyut denetimi ve bayt sınırı; sahte servislerle.

Sahte Turbo fiyat servisi ve sahte Solana RPC döngü adresinde çalışır; anahtar test için üretilir, ağa hiçbir
şey gönderilmez. `topup` turbo-dev dışında, terminalsiz, devnet olmayan ağda, yetersiz bakiyede ve yazılı onay
olmadan reddedilir; onayla ödeme istemcisine tam istenen miktar gider, anahtar ekrana çıkmaz. SDK'nın Solana
transferi bizim imzalayıcımızla doğrulanır. Ana ağda 64 oyun tahmini, ölçülen iki koşunun kayıtlı boyutundan büyük ve ücretsiz sınırın içindedir;
kalan bayt yetmiyorsa, cüzdanda kredi varsa ya da Turbo'nun cevabı açık bir sayı değilse koşu başlamaz. *İş:* Node. *Karar:* Faz 14, "turbo-dev'de kredi alma ve
harcama sınırı"; Faz 15, "Arweave ana ağı koşusu".

### `services/arweave-writer/test/signer.test.mjs`
**Özet:** Yayıncı anahtarı RFC 8032 vektörüyle doğru; bozuk cüzdan anahtarı yankılanmadan reddediliyor; turbo-dev anahtarı kendi 0600 dosyasından okunuyor, eski `.env` satırı reddediliyor; aynı öğe hep aynı veri öğesi kimliklerini veriyor.

Belirlenimci kimlikler tekrar yüklemeyi zararsız kılar. Her veri öğesi geçerli bir ANS-104 öğesidir (imza
türü 4, çapasız), owner'ı yayıncının anahtarıdır; index'teki kimliklerle parçalar öğeyi yeniden kurar. Aynı
içerik bir çapayla (anchor) yeni kimlik alır; içerik ve etiketler değişmez.
*İş:* Node. *Karar:* Faz 8, "Etiketler ve Kind değerleri" (yayıncı).

### `services/arweave-writer/test/turbo.test.mjs`
**Özet:** Sahte Turbo sunucusuyla: imzalı öğe beklenen uca gidiyor, bilinen kimlik yeniden gönderilmiyor, ücret bildiriliyor, başka kimlikli makbuz reddediliyor, meşgul servis yeniden deneniyor; turbo-dev'de cevapsız kalan yüklemenin içeriği hemen yeni bir kimlikle gönderiliyor, makbuzu gelip saklanmayan parça sayılmıyor ve index gerçekten saklanan kimlikleri yazıyor; bayt sınırına sığmayan öğenin hiçbir parçası gönderilmiyor, istenen ödeme (HTTP 402) işi durduruyor.

Gerçek ağa ve krediye dokunmaz. Yeniden denemeden önce Turbo'nun öğeyi almış olup olmadığına bakılır (iki kez
ücret alınmasın). Yalnızca 429, 5xx, ağ hataları ve turbo-dev'in cevapsızlığı yeniden denenir; ana ağda istek kesilmez ve hiçbir şey ikinci bir
kimlikle gönderilmez; URL ya da kimlik içindeki rakamlar durum kodu sayılmaz. *İş:* Node. *Karar:* Faz 8, S8.1; Faz 15, "Arweave ana ağı koşusu";
"turbo-dev'in cevapsız yüklemeleri".

### `services/arweave-writer/test/progress.test.mjs`
**Özet:** Yazıcının canlı izleme notları: çok sayıdaki oy ispatından ilki, yaklaşık her onuncusu ve sonuncusu yazılıyor; art arda cevapsız kalan yüklemeler tek not; aksaklıktan sonraki ilk yükleme hep yazılıyor; yazılamayan not kayboluyor ve hiçbir şeyi durdurmuyor.

Sözcükler Rust'taki listeyle (`crates/db/src/progress.rs`) karşılaştırılır. *İş:* Node. *Karar:* "Panelde canlı izleme".

### `services/arweave-writer/test/arlocal.integration.test.mjs`
**Özet:** PostgreSQL ve ArLocal ile: öğe parçalanıp yükleniyor ve bayt bayt aynı geri okunuyor; aynı iş iki kez ya da çökmeden sonra çalışınca tek yükleme; ara katman ispatları yerleriyle bulunuyor; bayt sınırına sığmayan iş kuyruğa değişmeden dönüyor; bozuk yük ve yanlış yayıncı reddediliyor; panel yüklemeleri, süren bir sessizliği ve başarısızlığı görüyor, notlarda hiçbir oy yok.

Öğe owner ve etiketlerle GraphQL'den bulunur; yüklenen oy ispatının oyu `stored` olur. Saklanan yükte çevrilen
bit hiçbir şey gönderilmeden `payload_digest` ile reddedilir; beş denemeden sonra iş `failed` olur. Koşudan önceki bakış
(preflight) tabloları henüz olmayan bir şemada da çalışır. Test
kendi şemasında çalışır ve kendi ArLocal'ını başlatır. *İş:* Arweave. *Karar:* Faz 8, "Kuyruk işleri".

---

### `services/arweave-writer/test/metrics.test.mjs`
**Özet:** Yazıcının metrikleri Rust servisleriyle aynı metin biçiminde; etiketler sabit listelerden (profil, öğe türü); dinleyici yalnızca loopback'te ve yalnızca `GET /metrics`.

*İş:* Node. *Karar:* Faz 12, "Canlı metrikler".

---

## Zincir istemcisi: `crates/chain`

Sonuç paketini ve N_e listesini Ethereum'a yazan, geri okuyup denetleyen katman. Anvil testleri gerçek
yerel düğümlere karşı çalışır; birim testleri ağsızdır.

### `crates/chain/src/secret.rs`
**Özet:** Sırlar `Debug` çıktısında görünmüyor; RPC hata mesajlarından URL, API anahtarı, kullanıcı adı ve parola siliniyor.

Sağlayıcı URL'leri API anahtarı taşır ve aktarım hataları URL'yi yazar. *İş:* Rust. *Karar:* CLAUDE.md,
"Sırlar".

### `crates/chain/src/units.rs`
**Özet:** ETH ve gwei tutarları kayan nokta olmadan, tam tamsayı olarak okunuyor; hatalı biçim ve taşma reddediliyor.

Bir yuvarlama hatası bütçeyi aştırmamalı. *İş:* Rust.

### `crates/chain/src/profile.rs`
**Özet:** Profiller doğru ağa gidiyor: anvil yalnızca geri döngü (loopback) adresine, Sepolia anahtarsız genel uca, ana ağ yalnızca keystore ya da Ledger ile; CI'da anvil dışı reddediliyor; yalnızca okuyan programa özel anahtar hiç verilmiyor; Sepolia anahtarı kendi 0600 dosyasından okunuyor, `.env`'deki eski satır reddediliyor.

Anahtar dosyası açıksa (0644), biçimi bozuksa ya da yoksa Sepolia hedefi kurulmaz ve mesajda anahtar geçmez; anvil
koşuları dosyayı hiç okumaz. *İş:* Rust. *Karar:* Faz 7, S7.1; Faz 10, "Cüzdanlar"; Faz 13, "Cüzdan anahtarlarının yeri".

### `crates/chain/src/guard.rs`
**Özet:** Ana ağ tavanlar sıfırken kapalı; bayrak, terminal ve yazılı "mainnet" olmadan çalışmıyor; Sepolia bayrakları sınırları yalnızca düşürüyor; bütçe ve fiyat tavanı hesabı; onaylanan sınır bütçenin yerine geçiyor ama fiyat tavanının geçmiyor, azami ücret (max fee) kalan sınırı aşamıyor.

*İş:* Rust. *Karar:* Faz 7, "Bütçe".

### `crates/chain/src/plan.rs`
**Özet:** Paket parçaları baytları tam kaplıyor; eksik parçalar ardışık ve işlem başı sınırda gruplanıyor.

*İş:* Rust.

### `crates/chain/src/contracts.rs`
**Özet:** Dağıtım dosyası ve tek tek adres üstüne yazmaları okunuyor; başka zincirin dosyası reddediliyor; sözleşme hata adları çözülüyor.

*İş:* Rust.

### `crates/chain/src/writer.rs`
**Özet:** SHA-256 zinciri sözleşmenin tanımıyla aynı; N_e sıralaması tekrar, sıfır ve boş listeyi reddediyor; olay konusu (topic) biçimi.

*İş:* Rust. *Karar:* Faz 7, S7.2.

### `crates/chain/src/price.rs`
**Özet:** Etherscan gas ve ETH fiyatı yanıtları tam olarak ayrıştırılıyor; hata yanıtları Etherscan'in mesajıyla dönüyor.

Kayıtlı yanıt örnekleriyle; ağa çıkılmaz. *İş:* Rust.

### `crates/chain/tests/anvil.rs`
**Özet:** Osaka ve Amsterdam kurallarında paket bayt bayt geri okunuyor; kesilen yazım sürüyor; yazarlar ayrık; bütçe ve tavan hiçbir şey göndermeden durduruyor; eski olayları silen bir düğümde yarım yazım sürüyor; ana ağ korumaları ve `cast` imzası; iki N_e modu; fork önizlemesi kaynağa bir şey göndermiyor; kurumun son işlemleri sözleşme olaylarından, ücretleriyle bulunuyor.

Her test kendi Anvil'ini açar; yalnızca Anvil'in açık test anahtarları kullanılır (ana ağ imza yolu için
anahtar #1 geçici bir keystore'a aktarılır). Ana ağ testi chain id'si 1 olan yerel bir düğüme karşı
çalışır: tavanlar sıfırken, bayraklar eksik ya da tavanı aşarken, terminal yokken ve "mainnet" yazılmadan
blok numarası ve hiçbir hesabın nonce'u değişmez. *İş:* Zincir (`make test-chain`). *Karar:* Faz 7.

### `services/aggregator/src/allow.rs`
**Özet:** `aggregator run` Sepolia'ya yalnızca `--allow-sepolia` ile izinli başlıyor; yanlış yazılmış bayrak ve bilinmeyen N_e modu reddediliyor.

*İş:* Rust. *Karar:* Faz 14, "Sepolia harcama sınırı".

### `services/aggregator/src/chain_cmd.rs`
**Özet:** `aggregator chain` komut satırı: limitler tam okunuyor; yanlış yazılmış bayrak, eksik değer ve hatalı tutar reddediliyor.

Bir yazım hatası bir sınırı sessizce düşürmemeli. *İş:* Rust.

### `services/aggregator/tests/chain_cli.rs`
**Özet:** Sonuç klasörü zincire yazılıp bayt bayt geri okunuyor, ikinci çalıştırma bir şey göndermiyor; başka kurum, başka sözleşme adresi ya da başka anahtarla imzalı sonuç reddediliyor.

Doğrulayıcı, imzalı bildirgedeki kurum adresinin kayıtlarını, bildirgedeki sözleşmelerde okur; yazıcı da
tam olarak bunlara yazmalı. *İş:* Zincir (`make test-chain`). *Karar:* Faz 7.

### `services/aggregator/src/worker.rs`
**Özet:** Birleştirme planı: birden çok grup her zaman birleştiriliyor (merge), grup boyutu ayarla sınırlanıyor; sıfır oy ve birleştirmeye yetmeyen bellek sabit hata kelimesiyle reddediliyor; sonuç klasörü bütün olarak değişiyor; döngünün ayarları repodaki `.env.ci` ve `.env.e2e` katmanlarından okunabiliyor.

Yarıda kalan bir yazım eski klasörü bozmamalı; zincire tek bir son ispat gider. *İş:* Rust. *Karar:* Faz 8,
"Birleştirici döngüsü".

### `services/aggregator/tests/worker.rs`
**Özet:** 8 sahte seçmenin gerçek oy ispatları iki grup ve bir birleştirmeyle ispatlanıyor, klasör verifier-cli ile doğrulanıyor, imzalı sonuç Anvil'e yazılıp bayt bayt geri okunuyor, paket ve iki grubun ispatı Arweave kuyruğuna giriyor; her iş tekrarlanınca bir şey değişmiyor; hiç oy kullanılmamış oylamanın ispatsız sıfır sonucu da imzalanıp zincire yazılıyor; yanlış aşama, Arweave'e yüklenmemiş oy, boş listeyle uyuşmayan sıfır oy, imzasız sonuç ve ana ağ reddediliyor; Sepolia (yerel zincir) yazımı sınırda durup sahibinin onayını bekliyor, onaydan sonra sürüyor; yanıt vermeyen düğüm sınırı değiştirmeden yeniden deneniyor; bir BabyBear⁸ oylaması her oy ispatı tek tek doğrulanarak sayılıyor, ispatı tutmayan oy sayımı durduruyor, listeyle uyuşmayan imzalı sonuç zincire gitmiyor, ispatsız paket ve SHA-256(N_e) kaydı Anvil'e yazılıp geri okunuyor; sayımın ve Ethereum yazımının notları iş sürerken dışarıdan görülüyor.

Testler ve ölçümler sahte seçmenlerle yapılır; yalnızca Anvil'in açık test anahtarları ve sabit test
tohumları (seed) kullanılır. Birleştirici yazdığı hesabın adresini yönetim API'si için bildirir. Loglarda hiçbir N_e görünmez. Sıfır oyda N_e kaydı zincire yazılmaz
(sözleşme boş listeyi kabul etmez); paket 0 grupludur ve içinde ispat yoktur. *İş:* Birleştirici
(`make test-aggregator`, release). *Karar:* Faz 8, "Birleştirici döngüsü"; Faz 10, "Sıfır oy"; Faz 11b,
"Servisler — teknik (PR 3b)".

---

## Akıllı sözleşmeler: `contracts/`

Birleşik ispat (aggregate proof) ve sonuç paketi zincirde SSTORE2 ile, N_e listesi `NullifierRegistry` ile
yayımlanır. Sözleşmeler değiştirilemez; bir hata ancak yeniden dağıtımla düzelir, bu yüzden her kural testle
sabitlenir. Testler Foundry'nin kendi EVM'inde çalışır (`forge test`); bulanık testler (fuzz) 256 rastgele
girdiyle koşar.

### `contracts/test/SSTORE2Store.t.sol`
**Özet:** İşaretçi sözleşmelere (pointer) yazılan parçalar bayt bayt geri okunuyor; boş ve büyük parça, 32 biti aşan sıra numarası reddediliyor; olaylar yazarı taşıyor.

Tam (24.575 B) ve kısmi parça gidip döner; işaretçinin kodu STOP baytıyla başlar, yani çağrılınca bir şey
yapmaz. Olaylarda yazar ve oylama kimliği vardır; doğrulayıcı kurum adresine göre süzer. Sıra numarası
taşınca sessizce başa dönmez, işlem geri alınır (revert). *İş:* Foundry. *Karar:* Faz 7, "Sözleşmeler".

### `contracts/test/ProofRegistry.t.sol`
**Özet:** Kayıt (yazar, oylama) başına bir kez yazılıyor; önden kayıt açan bir yabancı kurumun kaydını engelleyemiyor; uzunluk işaretçilerle tutmazsa ret.

Oylama kimliği herkese açık olduğu için, kayıtlar yazar adresine göre ayrı tutulmasaydı biri kurumdan önce
kayıt açıp sonucun yazılmasını kalıcı olarak engelleyebilirdi; test bunun olmadığını gösterir. Kodu olmayan
ya da uzunluğu tutmayan işaretçi listesi kabul edilmez. *İş:* Foundry. *Karar:* Faz 7, "Erişim modeli".

### `contracts/test/NullifierRegistry.t.sol`
**Özet:** İki modda da yinelenen N_e reddediliyor (yuva ya da sıra denetimiyle); sayı ve SHA-256 zinciri tutuyor; kapanıştan sonra ekleme yok; yazarlar birbirini etkilemiyor.

Toplu modda N_e'ler kesin artan sırada olmalıdır, böylece aynı değer iki kez giremez; listenin partilere
nasıl bölündüğü zinciri değiştirmez (bulanık test). Tek tek yuva modunda sıra serbesttir, tekrar yuvadan
yakalanır. Kapanış, kaydedilen sayıyı bekler: yolda kaybolan bir parti eksik listeyi kapatamaz. *İş:*
Foundry. *Karar:* Faz 7, S7.2.

---

## Bağımsız doğrulayıcı: `apps/verifier-cli`

### `apps/verifier-cli/src/http.rs`
**Özet:** Doğrulayıcının HTTP katmanı: şifresiz `http` yalnızca bu makineye; hiçbir mesaj Ethereum düğümünün adresini göstermiyor; geçici hata tekrarlanıyor, aşırı büyük yanıt kesiliyor.

Düğümün adresinde erişim anahtarı olabilir; bu yüzden düğümden gelen yönlendirme izlenmez. Ağ geçidi bir öğeyi yalnızca
`https`'e yönlendirebilir. *İş:* Rust. *Karar:* Faz 11, "CLI".

### `apps/verifier-cli/tests/verify_result.rs`
**Özet:** Küçük bir seçimin sonuç klasörü baştan doğrulanıyor ve tam yeniden sayılıyor; her türlü oynanmış sonuç reddediliyor; hiç oy kullanılmamış oylamanın klasörü yalnızca boş ve o oylamaya ait oy listesiyle geçerli; BabyBear⁸ klasörü yalnızca her oyun kendi ispatıyla geçerli.

Uçtan uca: 3 oy, 2'lik gruplar, birleştirme; sonra klasördeki her parça tek tek bozulur. Tam yeniden sayım (yönetimin imzadan
önce yaptığı denetim) her oy öğesini (`ballots/ballot-<i>.bin`) yayımlanan listeyle eşleştirir, ispatını doğrular ve listenin
birleşik ispatla aynı sonucu verdiğini gösterir: eksik, fazla, yer değiştirmiş, bozuk ya da oyu değiştirilmiş öğe ve listeyle
uyuşmayan `nullifiers.bin` reddedilir. Klasörde yönetimin imzaladığı sonuç (`result.bin`) varsa tam olarak doğrulanan sonucu
söylemelidir. Sıfır oylu klasörde ispat yoktur: listede tek bir oy, başka oylamanın listesi ya da ispat dosyası varsa reddedilir.
BabyBear⁸ klasöründe birleştirme dosyası yoktur; geniş oylama kökü, SHA-256(N_e) kaydı ve gerçek BabyBear⁸ ispatlarıyla aynı
bozmalar ve BabyBear⁴ kökü reddedilir. *İş:* Ağır; sıfır oy ve BabyBear⁸ testleri Rust. *Karar:* Faz 10, "Sıfır oy"; Faz 11b,
"Yeniden sayımın klasörü".

---

## Admin CLI: `apps/admin-cli`

Yönetimin imza aracı, kurumun kendi bilgisayarında çalışır. Anahtar o bilgisayardan çıkmaz; sunucudan gelen her
şey imzadan önce denetlenir ve ekranda gösterilir.

### `apps/admin-cli/src/keyfile.rs`
**Özet:** Anahtar dosyası yalnızca kendi parolasıyla açılıyor; değiştirilmiş her alanı fark ediliyor; var olan dosyanın üzerine yazılmıyor; başkasının okuyabildiği dosya reddediliyor.

Seed, Argon2id ve AES-256-GCM ile şifrelidir; dosyanın öteki alanları doğrulanan veridir (AAD). *İş:* Rust.
*Karar:* Faz 10, "Admin CLI".

### `apps/admin-cli/src/terminal.rs`
**Özet:** Gizli yazılan parola düzeltilebiliyor (çok baytlı harf dahil) ve Ctrl-C ile iptal edilebiliyor.

*İş:* Rust.

### `apps/admin-cli/src/text.rs`
**Özet:** Dışarıdan gelen metin terminali yönetemiyor (kaçış dizileri, görünmez ve yön değiştiren karakterler kodla yazılıyor); tarihler Türkiye saatiyle doğru.

*İş:* Rust.

### `apps/admin-cli/src/show.rs`
**Özet:** Sayılar ve yüzdeler iki dilde doğru yazılıyor.

*İş:* Rust.

### `apps/admin-cli/src/args.rs`
**Özet:** Komutlar ve seçenekler doğru okunuyor; komuta ait olmayan seçenek, hatalı kimlik ve geliştirme anahtarı dışında onaysız imza (`--yes`) reddediliyor.

*İş:* Rust.

### `apps/admin-cli/src/panel/browser.rs`
**Özet:** `make panel` tarayıcıyı, giriş bağlantısını yalnızca bu kullanıcının okuyabildiği geçici bir dosyadan vererek açıyor; bağlantı süreç argümanlarında görünmüyor, açılamazsa dosya kalmıyor.

*İş:* Rust. *Karar:* Faz 10, "Sahte oylama sayfası".

### `apps/admin-cli/src/commands.rs`
**Özet:** OHTTP ağ geçidinin çıktısı kendisiyle tutarlı değilse ya da birden çok anahtar içeriyorsa okunmuyor.

*İş:* Rust.

### `apps/admin-cli/src/flow.rs`
**Özet:** İndirme klasörü kişiye özel ve iş bitince siliniyor.

*İş:* Rust.

### `apps/admin-cli/src/panel/mod.rs`
**Özet:** Panelin adresi yalnızca bu bilgisayarın kendisi olabiliyor; başka adres ve adreste yol ya da kullanıcı adı reddediliyor.

*İş:* Rust. *Karar:* Faz 10, "Panelin yerel sunucusu".

### `apps/admin-cli/src/panel/session.rs`
**Özet:** Oturum çerezi birçok çerez arasından doğru okunuyor; biçimi bozuk olan oturum sayılmıyor.

*İş:* Rust.

### `apps/admin-cli/src/panel/files.rs`
**Özet:** Sıkı bir güvenlik politikası taşımayan panel derlemesi sunulmuyor.

*İş:* Rust.

### `apps/admin-cli/tests/sign.rs`
**Özet:** Sunucu ne gönderirse göndersin imzalanmayanlar: başka anahtar ya da ağ adı taşıyan bildirge, uymayan resim, e-Devlet izni olmayan yaprak, eksik yaprak, klasörün göstermediği sonuç; BabyBear⁸ oylamasının geniş ağacı ve yalnızca yeniden sayılmış sonucu.

İmzalanan her alanın ekranda göründüğü de denetlenir. OHTTP anahtar yapılandırması baştan sona imzalanır ve seçmen
cihazının denetimiyle okunur. BabyBear⁸ oylamasında gerçek ispatlı iki oyluk klasör kullanılır: başka sonuç, BabyBear⁴ sonucu
ve bozuk bir oy ispatı imzalanmaz; gösterilen satırlarda profil adı vardır. *İş:* Rust. *Karar:* Faz 10, "Admin CLI";
Faz 11b, "Yeniden sayımın klasörü".

### `apps/admin-cli/tests/network.rs`
**Özet:** Bir oylama panelin taslağından imzalı sonuca yalnızca bu araçla ilerliyor; gönderilen hiçbir baytta seed, parola ya da anahtar dosyası yok; imzasız hiçbir geçit açılmıyor; bozuk sonuç klasörü imzalanmıyor; BabyBear⁸ oylamasında geniş oylama kökü ve geniş sonuç imzalanıyor.

Gerçek servisler (admin-api, oylama sunucusu, e-Devlet mock) aynı süreçte çalışır; araç onlara gönderilen her baytı
saklayan kaydediciler üzerinden bağlanır. Anahtar ham, hex, base64 (üç hizada) ve sayı listesi olarak aranır;
aramanın çalıştığı, gönderildiği bilinen değerlerle gösterilir. Oylama sunucusu yanıt vermezse aynı komut işi
tamamlar. BabyBear⁸ oylamasında taslak profili ister, seçmenler geniş taahhütle hazırlanır, sonuç klasörü sayımınkidir
(oy listesi, oy yok); sonucun iddia ettiği bir oy imzadan önce reddedilir. *İş:* PostgreSQL. *Karar:* Faz 10, "Admin CLI",
"Hazırlığın erken bitirilmesi"; Faz 11b, "PR 4b'nin bölünmesi".

### `apps/admin-cli/tests/panel.rs`
**Özet:** Bir oylama panelin düğmeleriyle taslaktan sonuca ilerliyor; tarayıcıya anahtar, parola ya da yönetim API'sinin çerezi gitmiyor; yalnızca gösterilen içerik, bir kez imzalanıyor; oylama raporu oylama sürerken de panelden okunuyor.

Gerçek yerel sunucu gerçek servislerle çalışır; tarayıcının yerine testin istekleri geçer. Sınananlar: uydurma, kullanılmış,
süresi dolmuş ya da yenisiyle değiştirilmiş onay numarası imza attırmıyor; aynı anda iki onaydan biri geçiyor; anahtar 15 dakika
kullanılmayınca (parolasız geliştirme anahtarı hariç), oturum 30 dakika boş kalınca kapanıyor ve kendini yenileyen istekler bunu uzatmıyor; giriş bağlantısı bir kez
çalışıyor; başka siteden, başka porttan, başka `Host` adıyla gelen ve listede olmayan istekler reddediliyor.
*İş:* PostgreSQL. *Karar:* Faz 10, "İmzalar panelden", "Panelin yerel sunucusu".

---

## Sahte seçmenlerle uçtan uca: `apps/devtool`, `scripts/e2e`

Sistem gerçek seçmenler içindir; testler ve ölçümler devtool'un ürettiği sahte seçmenlerle tek makineden
yapılır. Sahte seçmenin cihazı, seçmen uygulamasının isteklerini, ispatlarını ve denetimlerini kullanır;
varsayılan olarak aktarıcı (OHTTP relay) üzerinden gider.

### `apps/devtool/src/args.rs`
**Özet:** devtool'da Ethereum ana ağ profili yok (çıkış kodu 2); `arweave-mainnet` yalnızca Sepolia, babybear4 ve en çok 64 sahte seçmenle kabul ediliyor; seçenekler ve `estimate`'in listeleri tam okunuyor (`--profile babybear8` dahil), yazım hataları, sınır dışı değerler ve BabyBear⁸'de grup boyutu reddediliyor; `--voting-only` panel, misafir ve raporla birlikte kullanılamıyor; tek makine kolaylıkları yalnızca APP_ENV=dev'de açık.

Kolaylıklar: aktarıcısız gönderim (`--direct`), beklemesiz istekler ve `TEST-` hesapları. Üretim
profilleri gerçek seçmenler için tasarlanan sınırları korur. *İş:* Rust. *Karar:* Faz 8, "devtool".

### `apps/devtool/src/device.rs`
**Özet:** Kararın süresi isteğin gönderilmesinden sayılıyor: devtool'un kendi istek sırasında beklemesi süreden düşülüyor ve ayrı bir aşamaya yazılıyor.

Sıra (aynı anda en çok 32 istek) bütün sahte seçmenlerin aynı makineden gelmesinin sonucudur; gerçek seçmende yoktur. *İş:* Rust.
*Karar:* Faz 14, "İşçinin eşzamanlılığı ve Postgres ayarı".

### `apps/devtool/src/voter_config.rs`
**Özet:** Doğrulayıcı sayfasının ayar dosyası deneme ağlarında yalnızca herkese açık adresleri taşıyor; proje sahibinin sağlayıcı URL'si (anahtar içerebilir) dosyaya girmiyor; ana ağ profilleri reddediliyor.

Dosya sayfayı açan herkese gider. *İş:* Rust. *Karar:* "Sahte oylama sayfasında deneme ağları".

### `apps/devtool/src/store.rs`
**Özet:** Sahte seçmen sırlarının klasörü 0700, dosyaları 0600; bir seçmen kaydı Debug çıktısında hiçbir değerini göstermiyor.

Sırlar yalnızca git dışındaki `data/` altında kalır; raporlara ve loglara girmez. *İş:* Rust.

### `apps/devtool/src/limits.rs`
**Özet:** Aynı anda ispat sayısı çekirdeğe ve boş belleğe göre sınırlanıyor (en az 1, istenen sayı da bu sınırı aşamıyor); aynı anda istek sayısı aktarıcının sınırının altında.

Tek makinede 1.024 sahte seçmen belleği tüketmemeli ve aktarıcıyı kendi kendine reddettirmemeli. *İş:* Rust.

### `apps/devtool/src/stats.rs`
**Özet:** Yüzdelikler (p50, p90, p95, p99) en yakın sıra yöntemiyle; histogram her değeri bir kez sayıyor; aşama adları gidiş-dönüşte korunuyor.

Raporun sayıları bunlardan gelir. *İş:* Rust.

### `apps/devtool/src/scenario.rs`
**Özet:** Oylar dağılıma en büyük kalan yöntemiyle bölünüp seçeneklere sırayla dağıtılıyor, enjeksiyonlar (aynı anda iki oy dahil) her seçeneğe düşüyor ve beklenen sayım her oy veren sahte seçmeni bir kez sayıyor; ağaç derinliği ve takvim pencereleri işe göre büyüyor; ayardaki Ethereum ana ağı ve adı verilmemiş `arweave-mainnet` da reddediliyor; `--voting-only` yalnızca Anvil ve ArLocal'da çalışıyor.

Beklenen sayım (`expected.json`) ispatlanan sayımla karşılaştırılır; bu yüzden atamanın kendisi
sınanır. *İş:* Rust. *Karar:* Faz 8, "devtool".

### `apps/devtool/src/guest.rs`
**Özet:** Misafir seçmenin oyu, yayımlanan listede hiçbir sahte seçmene ait olmayan tek kayıttır; sahipsiz ikinci bir kayıt koşuyu durdurur.

Misafirin hesap dosyası 0600'dür; hesap dosyası ve eski fiş yeni koşudan önce silinir. *İş:* Rust. *Karar:* Faz 9, "Misafir seçmen".

### `apps/devtool/src/panel.rs`
**Özet:** Önerilen deneme takvimi sahte seçmenlere yetiyor; katılamayacakları bir oylama (koşunun profilinden başka profilli olan dahil) nedeniyle birlikte söyleniyor.

Sahte oylama sayfasında (`make demo`) oylamayı bir kişi panelden yayımlayabilir. *İş:* Rust. *Karar:* Faz 10, "Elle deneme".

### `apps/devtool/src/report.rs`
**Özet:** `report.html` kendi başına yeterli (betik, dış adres yok) ve kaçışlı (escaped); oylamanın ispat profilini söylüyor; her grafiğin bir tablosu var; deney raporunun bütün dosyaları (`run.json`, `spending.json`, CSV'ler, `summary.md`, `charts/*.svg`) üretiliyor, PNG ve `voters.json` yok; aynı girdi bayt bayt aynı dosyaları veriyor (dosyalara yazılıp okunduktan sonra da), yalnızca süreleri farklı iki girdinin süre dışı tabloları aynı; klasör adı koşunun gününden ve profilden, başka oylamanın klasörünün üzerine yazılmıyor; `timings.csv` sırasız gidiş-dönüş yapıyor; işçinin adımları toplamlarıyla ve Postgres'in ayarları raporda; Faz 14'ten önceki koşular okunuyor ve karar sürelerinin sıra beklemesini içerdiği yazılıyor; `--voting-only` koşusu neyin eksik olduğunu söylüyor; açık dosyalara konmuş bir seçmen değeri bulunuyor; cihaz modeli, Postgres'in yeri, boyutlar kB/MB ile, oyların kapladığı alan ve ana ağ gas tahmini rapora giriyor; bu makinenin gerçek cihaz bilgisiyle üretilen `run.json` ve raporun hiçbir dosyası makinenin adını (hostname), kullanıcı adını ya da ev dizinini içermiyor (makinenin adı yalnızca cihaz modelinin bir kelimesiyse modelin içinde), başka yere konan ad bulunuyor.

Rapor indirilebilir, arşivlenebilir ve tarayıcıdan PDF'e basılabilir; `make report` aynı klasörden aynı raporu üretir (task.md
Faz 12 kabulü). *İş:* Rust. *Karar:* Faz 8, "devtool"; Faz 12, "Deney raporları"; Faz 13, "Rapor ekleri", "Cihaz modeli ve makinenin adı".

### `apps/devtool/src/charts.rs`
**Özet:** Sayılar Türkçe biçimde (gruplu, ondalık virgül); boyutlar ondalık birimlerle (B, kB, MB, GB; aralığın iki ucu tek birimde); ayrı SVG dosyası kendi başına açılıyor (ad alanı, başlık, renkleri yazılı, CSS değişkeni yok) ve kaçışlı.

*İş:* Rust. *Karar:* Faz 12, "S12.1 Raporlama" (ayrı SVG, PNG yok).

### `apps/devtool/src/tables.rs`
**Özet:** wei ve winc tam ondalık olarak yazılıyor; CSV alanları gerektiğinde tırnaklı; Markdown hücresinde `|` kaçışlı; doğrulayıcının sonuç satırı okunuyor; süreler dakika ve saatle okunaklı.

*İş:* Rust. *Karar:* Faz 12, "Deney raporları".

### `apps/devtool/src/runinfo.rs`
**Özet:** Unix saniyesi UTC tarihine doğru çevriliyor (artık gün dahil); işlemcinin modeli ve AVX2/AVX-512 bayrakları okunuyor; bu depoda commit okunuyor, git deposu olmayan yerde yok; cihaz modeli firmware'in yer tutucuları ("To be filled by O.E.M.", "System Version", "1.0") atlanarak kuruluyor; `os-release` ve `docker info`'nun üç alanı okunuyor.

`run.json`'un alanları, okunan dosyalar ve seed'in neden hep `null` olduğu modül belgesinde. *İş:* Rust. *Karar:* Faz 12, "Deney raporları"; Faz 13, "Rapor ekleri".

### `apps/devtool/src/spending.rs`
**Özet:** Harcama kaydının toplamları, ETH, kredi ve USD karşılıkları ve sayılan oy başına maliyet doğru; kredinin SOL karşılığı ve gas'ın ana ağ gas fiyatıyla karşılığı doğru; dosya gidiş-dönüş yapıyor, Faz 13'ten önceki dosya da okunuyor; yerel kur "tahmin" diye etiketleniyor; Ethereum harcaması paket, kayıt ve N_e listesi diye ayrılıyor.

*İş:* Rust. *Karar:* Faz 12, "Harcamaların USD karşılığı", "Deney raporları".

### `apps/devtool/src/estimate.rs`
**Özet:** Sepolia tahmininin hesabı: yazımlar pakete, kayda ve N_e listesine ayrılıyor; paket yalnızca tek grupta büyüyor; metin her kalemi, harcama sınırını ve ana ağ karşılığını söylüyor.

Tahminin kendisi yerel zincir kopyası ve ağ ister; bu testler istemez. *İş:* Rust. *Karar:* Faz 14, "Sepolia koşusu ve `anvil-fork`
tahmini".

### `apps/devtool/src/net.rs`
**Özet:** İşlemlerin dahil edilme süresi, birleştiricinin metriğindeki toplam ve sayılardan türüne göre okunuyor; işçinin adım süreleri de iş ve adım etiketleriyle.

*İş:* Rust.

### `apps/devtool/src/paper.rs`
**Özet:** `make report-paper`: her rapor klasörü bir sütun, her satırda her koşunun hücresi var; Faz 12'den önceki bir koşunun ölçülmeyen değerleri "–"; cihaz modeli, RAM, boyutlar (kB), ana ağ gas tahmini, işçinin eşzamanlılığı ve karar süresinin nereden sayıldığı satırları var; aynı klasörler aynı metni veriyor.

*İş:* Rust. *Karar:* Faz 12, "Deney raporları".

### `apps/devtool/tests/cli.rs`
**Özet:** `devtool` programı hiçbir servise dokunmadan reddediyor: ana ağ profilleri ve ayarla (`ETH_PROFILE`) uyuşmayan sepolia çıkış kodu 2, CI'da `estimate` çıkış kodu 1; geliştirme dışında (CI ayarları) aktarıcısız gönderim ve `TEST-` hesapları çıkış kodu 2; kullanım hataları çıkış kodu 2.

`CI=true` ile `.env.ci` okunur; `.env` hiç açılmaz. *İş:* Rust.

### `scripts/e2e`
**Özet:** `make e2e`: 8 sahte seçmenle bütün bir oylama, aktarıcı üzerinden, Anvil ve ArLocal'da; ispatlanan sayım beklenene eşit, aynı anda gönderilen iki oydan tam biri sayılıyor, zincirden geri okunan paket klasördekiyle aynı, ArLocal'daki her öğe beklenenle bayt bayt aynı, listeden kurulan fiş taahhüdü imzalı sonuçtakiyle aynı, her sahte seçmenin oyu listede ve ankete yalnızca oyun sahibi yanıt verebiliyor. Sonra bütün servisler kapatılıyor ve verifier-cli aynı oylamayı yalnızca Anvil ve ArLocal'dan doğruluyor.

Bir seçmen başka oy için ispat, bir seçmen yanlış oylama kökü, bir seçmen ikinci oy, bir seçmen imzasız
taahhüt gönderir; hepsi reddedilir, sonra doğrusu sayılır (imzasız taahhüdün sahibi oy vermez). Bir seçmen de
aynı N_e ile iki farklı oyu aynı anda gönderir: önce varan sayılır, diğeri reddedilir. Sonuç
yönetim adına verifier-cli ile denetlenip imzalanır. Yalnızca `.env.e2e`'nin açık değerleri ve
`make keys-dev` anahtarları kullanılır. verifier-cli dört kez çalışır:
kısa yol; bütün katmanlar, tam yeniden sayım ve bir fiş (`make e2e-web`'de tarayıcının indirdiği); Ethereum düğümü olmadan
(çıkış kodu 3 olmalı); yanlış yönetim anahtarıyla (1 olmalı). `make e2e-web`'de doğrulayıcı sayfası da açık kalır ve
tarayıcıda aynı oylamayı doğrular (`apps/verifier-web/browser/election.e2e.mjs`). Rapor `reports/e2e/report.html`'dir (CI'da artifact). Test dosyası
değil; denetimleri CI özetinde bu başlık altında görünür. `make e2e PROFILE=babybear8` aynı oylamayı BabyBear⁸
profilinde yapar: geniş değerler, 2 kovalık istekler, birleştirme yok (sayım her oy ispatını doğrular), Arweave'de ara
katman yok, fiş taahhüdü oy oy kurulur; CI'da aynı işin ikinci adımıdır (`reports/e2e-babybear8/`). Son denetimlerden
biri bütün servislerin `/metrics` çıktısını okur: etiketler gizlilik kuralına uyar, metinde hiçbir sahte seçmenin
değeri (s, K, N_e, C_e, kimlik, parola) ve adres yoktur. Bir başkası oylamanın veritabanındaki harcamalarını zincirle
karşılaştırır: kurumun bu koşudaki her işlemi gas'ıyla kayıtlı, yüklenen her Arweave öğesinin maliyeti kayıtlı. *İş:* Uçtan uca
(`make e2e`, e2e.yml `e2e`). *Karar:* Faz 8, "devtool"; Faz 11b, "PR 4b'nin bölünmesi".

`make bench` (`scripts/e2e --bench N`) aynı düzenekle bir ölçümdür: N sahte seçmen, iki aday, her enjeksiyondan %1;
konteyner içinde reddedilir; doğrulayıcının çıktısı (yerel adresler silinmiş) ve deney raporu `reports/` altına yazılır.
GitHub'da `heavy.yml` 64 ve 256 seçmenle iki profilde koşar (elle ve haftalık, yalnızca `main`; raporlar artifact). *İş:*
Uçtan uca (heavy.yml). *Karar:* Faz 12, "Deney raporları".

---

## Seçmenin cihazı: `crates/wasm`, `apps/voter-web`

Seçmenin gizli değeri (s) yalnızca WASM çekirdeğindedir; JavaScript hazır istekleri taşır. Burada bir hata, s'nin ya
da oyun cihazdan sızmasına, ya da cihazın sahte bir yanıta inanmasına yol açar. *Karar:* Faz 9, "Seçmen çekirdeği".

### `crates/wasm/src/phrase.rs`
**Özet:** Kurtarma ifadesi BIP-39'un resmî 256 bitlik vektörlerine iki yönde uyuyor; yazım hatasının türü söyleniyor.

Yanlış geri yüklenen bir s, seçmenin oy hakkını kaybetmesi demektir. *İş:* Rust. *Karar:* Faz 9, "S9.1".

### `crates/wasm/src/pin.rs`
**Özet:** Kısa, tekrarlı ve ardışık PIN'ler reddediliyor; Argon2id maliyeti karardaki değerde.

*İş:* Rust. *Karar:* Faz 9, "PIN kuralları".

### `crates/wasm/src/vault.rs`
**Özet:** Şifreli cihaz kaydının biçimi (sürüm 3): eski sürüm kendi hatasıyla ("24 kelimeyle geri yükleyin"), sonraki sürüm, eksik ya da fazla bayt ve zayıf Argon2id ayarı bozuk kayıt olarak reddediliyor.

Anahtar PIN'e, salt'a ve maliyete bağlıdır; başlık ek doğrulanan veridir (AAD). Şifrelemenin kendisi WebCrypto'dadır ve
`wasm.test.mjs`'te denetlenir. *İş:* Rust. *Karar:* Faz 11b, "Cihazın yerel kaydı, sürüm 3".

### `crates/wasm/src/device.rs`
**Özet:** Cihazın saklanan kaydında izin ve fiş bildirgenin profilinde olmalı: öteki profilin izni ya da fişi bozuk kayıt sayılıyor ve cihaz olduğu gibi kalıyor.

Kayıt cihazın dışında (IndexedDB) durur; böyle bir karışımı bu cihaz yazmaz. *İş:* Rust. *Karar:* Faz 11b, "Cihazın yerel
kaydı, sürüm 3".

### `crates/wasm/tests/device.rs`
**Özet:** Seçmen cihazı, bellekteki servislere karşı baştan sona, iki ispat profilinde: sahte, değiştirilmiş ve eksik her yanıt reddediliyor; her istek profilin kova sayısına dolgulanıyor.

Gerçek ispatlarla kayıttan sonuca bir oylama, BabyBear⁴ ve BabyBear⁸'de ayrı ayrı (ispat gerektiren testlerin hepsi iki
profilde koşar). s hiçbir istekte yok; iki profilin K'si yalnızca kayıtta; C_e ve N_e yalnızca aktarıcıdan geçiyor; aktarıcıdan
geçen her istek BabyBear⁴'te 1, BabyBear⁸'de 2 kova; fişteki N_e 64 ya da 120 hex. Reddedilenler: sahte ya da değişen bildirge, başka e-Devlet anahtarı, sahte ya da süresi geçmiş ağ geçidi anahtarı,
başka K'nin onayı, sahte ağaç, seçmenin yer almadığı ağaç, sahte fiş ve sonuç. Aynı N_e ile başka bir oy sayıldıysa cihaz
bunu fişiyle bildiriyor. Sonuçtan sonra ankete yanıt veriyor: ilk yanıt geçerli kalıyor, anket kayıtta saklanmıyor. Aday resimlerinden yalnızca özeti imzalı olan çıkıyor. Hazırlığın erken
bitişi yalnızca yönetimin imzasıyla gösteriliyor. Servisler `crates/wasm/tests/world`'dedir ve tarayıcı testleriyle ortaktır. *İş:* Rust.

### `crates/wasm/test/wasm.test.mjs`
**Özet:** Tarayıcı paketi Node'da: dışa açılan işlevlerde s yok, kayıt yalnızca PIN'le açılıyor, iki ispat üretiliyor.

Paketin bütün dış yüzü sayılır; yeni bir işlev bilerek eklenmelidir. Kayıtta tek bir bit değişince açılmadığı, şifreli
isteklerin aynı boyda olduğu ve yerel derlemenin ispatlarının WASM'de doğrulandığı da denetlenir. *İş:* WebAssembly.

### `apps/voter-web/test/net.test.mjs`
**Özet:** Her istek kendi servisine, çerezsiz ve en az başlıkla gidiyor; oy ve taahhüt için aktarıcı dışında yol yok.

Gömülü ayarların denetimi de buradadır: rastgele bekleme yalnızca geliştirme derlemesinde kısaltılabilir. *İş:* Node.

### `apps/voter-web/test/flow.test.mjs`
**Özet:** Adımların sırası: önce şifreli kayıt, sonra istek; 400, 429, kopan bağlantı ve kapanan sayfada ne olduğu; anket yalnızca sonuçtan sonra ve sayılmış oy için.

WASM çekirdeğinin yerine yalnızca adımları tutan bir taklit kullanılır; saat ilerletilir, beklenmez. Yanlış PIN'den
sonraki artan bekleme ve aynı anda ikinci işlemin reddi de denetlenir. *İş:* Node.

### `apps/voter-web/test/session.test.mjs`
**Özet:** Oturumu kapatmak worker'ı bitiriyor; boşta kalınca kendiliğinden kapanıyor, süren bir işlem varken kapanmıyor; sayfanın kendi soruları kilidi geciktirmiyor.

*İş:* Node.

### `apps/voter-web/test/app.test.mjs`
**Özet:** Türkçe ve İngilizce metinler eksiksiz, her hata kodunun bir cümlesi var; güvenlik başlıkları yalnızca bilinenlere izin veriyor.

Hata kodları Rust ve JavaScript kaynaklarından okunur: yeni bir kod metinsiz kalırsa test düşer. CSP derlenmiş dosyalardan
hesaplanır (satır içi betikler SHA-256 ile, bağlantılar yalnızca dört servise). *İş:* Node.

### `apps/voter-web/test/groups.test.mjs`
**Özet:** Oylama listesinin başlıkları ve sıradaki tarih takvime uyuyor: hazırlık başlamadan "Açık" altında görünmüyor.

Sunucu kayıt kesiminden sonra evreye "hazırlık" der, hazırlık ise daha geç başlayabilir. Panel de aynı modülü kullanır. *İş:* Node.

### `apps/voter-web/test/journey.test.mjs`
**Özet:** Oylamanın adımları aşamaya, takvime ve cihazın yaptıklarına uyuyor; sayfa kendiliğinden yalnızca sayımda ve takvimin bir saati geçince soruyor, oylama sürerken hiç; ne zaman soracağını cihazın yaptıkları değiştirmiyor.

Son kural bütün aşamalarda ve cihazın bütün durumlarında denenir: susmak ya da sormaya başlamak sunucuya oyun ne zaman gönderildiğini
gösterebilirdi. Cevapsız kalan soruda aralığın iki katına çıktığı, süren bir işlemin bölümleri ve süreleri de denetlenir. *İş:* Node.
*Karar:* "Seçmen sayfasında adımlar ve kendini yenileme".

### `apps/voter-web/browser/core.test.mjs`
**Özet:** Gerçek tarayıcıda baştan sona oylama: s hiçbir istekte ve depoda yok, sahte yanıtlar reddediliyor.

Tarayıcının gönderdiği her istek gövdesiyle, servislerin şifreyi çözdükten sonra okuduğu her istek de ayrıca denetlenir.
Sınananlar: K yalnızca e-Devlet'e gidiyor; depo şifreli; beş yanlış PIN'den sonra bekleme sayfa yenilense de sürüyor;
oy gönderildikten sonra kapanan sayfa fişi sonraki açılışta alıyor; tek sekme kuralı. Servisler
`apps/devtool/examples/voter_fixture.rs`'tir: bellekte, açık test anahtarlarıyla. *İş:* Tarayıcı.

### `apps/voter-web/browser/election.e2e.mjs`
**Özet:** `make e2e-web`: gerçek servislerdeki bütün bir oylamaya bir seçmen tarayıcıdan katılıyor; indirdiği fiş yayımlanan listeyle aynı.

Kayıt, hazırlık, oy, fiş ve imzalı sonuç ekranlardan geçilerek yapılır; 8 sahte seçmen aynı anda oy verir. İndirilen fişi
devtool sunucunun anahtarıyla doğrular ve listedeki (N_e, oy) ile karşılaştırır. `make e2e-web PROFILE=babybear8` aynı akışı
BabyBear⁸ oylamasında yapar; CI'da iki profil iki ayrı işte aynı anda koşar. *İş:* Uçtan uca (`make e2e-web`, e2e.yml `e2e-web`).

### `apps/voter-web/browser/screens.test.mjs`
**Özet:** Seçmen ekranlarda ilk açılıştan sonuca ve ankete kadar iki dilde ilerliyor; kilit, geri yükleme, aday resimleri ve "başka bir oy sayıldı" uyarısı çalışıyor; hazırlık zamanı gelmeden ve geçtikten sonra "hazırlan" denmiyor; sayfa takvimi ve sayımı tıklamadan izliyor, oy verilirken hiçbir şey sormuyor; BabyBear⁸ oylaması profiliyle gösteriliyor ve baştan sona geçiliyor.

Derlenmiş uygulama kendi CSP'siyle sunulur; tarayıcının engellediği her şey ve sayfadaki her hata testi düşürür. Adres çubuğunun
hiç değişmediği (oylama kimliği geçmişe yazılmaz) ve doğrulama bağlantısının biçimi de denetlenir. Değiştirilmiş resmin
yerine uyarı çıkar, resimler hiç gelmese de oy verilir; başka adresteki bir resmi CSP engeller. BabyBear⁸ oylaması kendi test
servisleriyle (`voter_fixture --profile babybear8`) koşar: profil adı ve açıklaması görünür, ispat sürerken BabyBear⁸ notu çıkar,
fişteki N_e 120 hex, aktarıcıdan geçen her istek 2 kova, sonuç sayfası doğrulamanın yeniden sayımla olduğunu söyler.
Sayfanın kendi soruları, test servislerinin gördüğü isteklerden okunur: saat iki dakika ilerletilir ve oylama sürerken hiçbir istek gelmemelidir.
Tema düğmesi beş sayfada aynı yardımcıyla sınanır (`browser/theme.mjs`): sayfa cihazın temasına uyar, seçim cihaza karşı da geçerlidir, yenilemede
ilk çizimden önce uygulanır, cihazın temasına dönülünce silinir.
`SCREENSHOTS=<klasör>` ekran görüntülerini kaydeder. *İş:* Tarayıcı. *Karar:* "Üst çubukta tema ve dil"; Faz 11b, "Ekranlar — teknik (PR 4b-ii)";
"Seçmen sayfasında adımlar ve kendini yenileme".

---

## Yönetim paneli: `apps/admin-web`

Panelin ekranları. Yerel sunucusu ve imzalar `apps/admin-cli/tests/panel.rs`'te sınanır.

### `apps/admin-web/test/core.test.mjs`
**Özet:** Sihirbazın sınırları Rust'takilerle aynı, her hata adıyla söyleniyor, beş tarih başlangıç ve sürelerden doğru çıkıyor, saatler her bilgisayarda Türkiye saati; taslak isteği seçilen ispat profilini taşıyor (yeni formda BabyBear⁴); sıradaki adım doğru söyleniyor; para tutarları yukarı yuvarlanmıyor; düğmeler yalnızca iş yapılabilecekken çıkıyor.

Sınırlar Rust kaynağından okunur: orada değişen bir sınır testi düşürür. *İş:* Node.

### `apps/admin-web/test/overview.test.mjs`
**Özet:** Ana sayfanın uyarıları tam zamanında çıkıyor ve okunamayan bakiye "sorun yok" sayılmıyor; harcama sınırında bekleyen yazım kendi oylamasına götürüyor; arama büyük harfe ve Türkçe harflere takılmıyor; denetim kaydının sayfaları eksiksiz ve tekrarsız birleşiyor; zaman çizelgesi olanları ve kalan takvimi sırayla veriyor.

Listenin sınırı ve denetim eylemlerinin adları Rust kaynağından okunur. *İş:* Node. *Karar:* Faz 10, "Panelin ek özellikleri".

### `apps/admin-web/test/live.test.mjs`
**Özet:** Canlı izlemenin adımları: kapanıştan önce takvimden, sonra yüklemelerden, gruplardan ve işlemlerden okunuyor; kalan süre tahmini beklerken büyümüyor; cevapsız servis, harcama sınırı ve başarısız iş kendi adımında görünüyor; olaylar denetim kaydıyla saat sırasında birleşiyor.

Servislerin yazabileceği her notun iki dilde metni vardır; sözcükler Rust ve yazıcı kaynağından okunur. *İş:* Node.
*Karar:* "Panelde canlı izleme".

### `apps/admin-web/test/files.test.mjs`
**Özet:** İndirilen tabloda hiçbir aday adı formül olarak çalışmıyor; imzalı sonuç servislerin kullandığı biçimde; kopyalanan oylama tarihler dışında her şeyi, ispat profili dahil, getiriyor.

*İş:* Node. *Karar:* Faz 10, "Panelin ek özellikleri".

### `apps/admin-web/test/report.test.mjs`
**Özet:** Oylama raporu: tutarlar 2⁵³'ü aşsa da doğru birime çevriliyor; USD raporun kendi kurlarıyla hesaplanıyor; yerel kur "tahmin" sayılıyor; aynı rapor aynı CSV'yi veriyor, CSV'de formül başlatan hücre yok.

*İş:* Node. *Karar:* Faz 12, "Herkese açık oylama raporu", "Harcamaların USD karşılığı".

### `apps/admin-web/test/texts.test.mjs`
**Özet:** Türkçe ve İngilizce metinler eksiksiz; servislerin gönderebileceği her hata, ret nedeni, evre, iş türü ve denetim eyleminin bir metni var; güvenlik başlıkları yalnızca panelin kendisine izin veriyor.

*İş:* Node.

### `apps/admin-web/browser/screens.test.mjs`
**Özet:** Panelin bütün ekranları gerçek tarayıcıda iki dilde çalışıyor (anket toplamları dahil); imza penceresi önce içeriği gösteriyor, tarayıcı yalnızca onay numarasını gönderiyor, imzadan sonra arkasındaki sayfa yenilense de pencere kişi kapatana kadar açık kalıyor; kapanmamış oylamanın sayımı hiç istenmiyor; sihirbaz ispat profilini soruyor (önceden seçili BabyBear⁴) ve BabyBear⁸ oylamasının içeriği, yayını ve sonucu bunu söylüyor; Sepolia sınırında bekleyen yazıma ekrandaki sınır için bir kez izin verilebiliyor; oylama raporu raporlar listesinden açılıyor; imzadan önce her resmin yanında adayın adı var; geliştirme anahtarıyla yeni oylama "Hızlı deneme" takvimiyle başlıyor; canlı izleme bir oylamayı yüklemelerden ilana kadar iki dilde izliyor ve kapanıştan sonra 2 saniyede bir yenileniyor.

Derlenmiş panel kendi CSP'siyle, yerel sunucunun yerine geçen bir taklitle (`fake.mjs`) sunulur; engellenen her şey ve sayfadaki her
hata testi düşürür. Sınananlar: dışarıdan gelen ad biçim olarak yorumlanmıyor; giriş bağlantısı adresten siliniyor; büyük resim
sınırın altına iniyor ve dosyadaki öteki bilgiler gitmiyor; gizli sekmede yenileme duruyor; yarım kalan erken bitirme aynı saatle
yeniden imzalanıyor; imzalı sonuçtan farklı sayım uyarı veriyor; sonuç yalnızca imzalandıktan sonra dosya oluyor; kopyalanan
oylamanın resmi geliyor, tarihi gelmiyor; BabyBear⁸ seçilen taslak isteği `proof_profile: "babybear8"` taşıyor, Ethereum'daki
öğesi "imzalı sonuç (ispatsız)" adıyla, sonucu "her oy ispatı tek tek doğrulanarak sayıldı" diye görünüyor.
Dil ve tema üst çubuktan seçilir.
`BROWSER=firefox` ve `SCREENSHOTS=<klasör>` kullanılabilir. *İş:* Tarayıcı. *Karar:* Faz 11b, "Ekranlar — teknik (PR 4b-ii)".

---

## Doğrulayıcı sayfası: `apps/verifier-web`

Sayfa bir oylamayı yalnızca Arweave ve Ethereum'daki açık kayıtlardan denetler. Denetimin kendisi `crates/verify`'dadır
(yukarıda); burada sayfanın kuralları ve tarayıcıda çalışması sınanır.

### `apps/verifier-web/test/app.test.mjs`
**Özet:** Ayarlar yalnızca güvenli adresleri kabul ediyor; bağlantıdaki N_e okunur okunmaz adresten ve geçmişten siliniyor; HTTP kuralları verifier-cli'ınkilerle aynı; her denetim, sorun ve hata iki dilde söyleniyor; güvenlik başlıkları yalnızca ağ geçidine ve düğüme izin veriyor.

Denetim ve sorun adları `crates/verify`'ın Rust kaynağından, hata kodları `crates/verify-wasm`'dan okunur: yeni biri metinsiz
kalırsa test düşer. Hiçbir hata mesajında adres yoktur (düğümün adresinde erişim anahtarı olabilir). *İş:* Node.
*Karar:* Faz 11, "Web doğrulayıcısı".

### `apps/verifier-web/browser/verify.test.mjs`
**Özet:** Gerçek tarayıcıda, yalnızca açık kayıtlardan: dürüst oylama doğrulanıyor; başkasının kayıtları bir şey değiştirmiyor; değiştirilmiş liste, bozuk ispat ve yabancı yayıncı geçmiyor; düğüm yanıt vermezse "tam denetlenemedi"; listede olmayan imzalı fiş itiraz kanıtı; BabyBear⁸ oylaması yeniden sayımdan önce "doğrulandı" görünmüyor; hiçbir istekte N_e yok.

Kayıtlar `crates/verify/examples/records_fixture.rs`'tir: bellekte bir Arweave ağ geçidi ve Ethereum düğümü; arkada hiçbir
servis yoktur. Sayfa kendi CSP'siyle sunulur; tarayıcının engellediği her şey ve sayfadaki her hata testi düşürür. Büyük
oylamada yeniden sayımın düğmeyle başladığı, yapıştırılan bağlantının alandan silindiği, fişin cevabının alanın hemen altında çıktığı ve
komut satırının sayfanın adreslerini taşıdığı da denetlenir. BabyBear⁸ oylamasında
profil adı ve açıklaması görünür, birleşik ispat bölümü yoktur; geniş N_e'li bağlantı ve geniş fiş oyu bulur; bozuk bir oy ispatı
yeniden sayımı düşürür. Tema düğmesi de sınanır. Chromium ve Firefox'ta geçer (`BROWSER=firefox`). *İş:* Tarayıcı. *Karar:* Faz 11, "Web doğrulayıcısı";
Faz 11b, "Doğrulayıcıda BabyBear⁸".

### `apps/verifier-web/browser/election.e2e.mjs`
**Özet:** `make e2e-web`'in sonunda bütün servisler kapalıyken, seçmen kendi bağlantısı ve fişiyle oylamayı tarayıcıda doğruluyor ve oyunu buluyor.

Sayfa yalnızca Anvil ve ArLocal'a bağlanır; başka bir adrese ya da N_e içeren bir istek testi düşürür. Fiş, tarayıcıdaki
seçmenin indirdiği dosyadır. *İş:* Uçtan uca (`make e2e-web`, e2e.yml `e2e-web`).

---

## Sahte oylama sayfası: `scripts/demo`

### `scripts/demo/demo.e2e.mjs`
**Özet:** `make e2e-admin`: bir kişi, gerçek servislerdeki bütün bir oylamayı yalnızca butonlarla kuruyor, imzalıyor ve aynı oylamada oy veriyor.

Sahte oylama sayfasından başlar; panel ve seçmen uygulaması oradaki bağlantılarla açılır. Sonra panelde zaman çizelgesi, canlı
izleme (bütün adımlar bitmiş, servislerin gerçek notları listede), indirilen sonuç dosyaları ve kopyalama gerçek verilerle denetlenir. Sonda devtool'un bütün denetimleri (hile
denemelerinin reddi, sayım, zincir, Arweave) sayfada yeşil olmalıdır. İmza uyarılarının çıkıp kaybolduğu ve bütün oy
ispatlarının yüklendiği de sayfadan okunur. En sonda sayfanın "Doğrulayıcı" düğmesi oylamayı,
seçmen uygulamasındaki doğrulama bağlantısı da seçmenin kendi oyunu doğrulayıcı sayfasında gösterir. Takvim bir test
koşusu için kısaltılmıştır (kayıt 2–3 dk sonra kapanır; hazırlık 3, ara 1, oylama 2 dk); test, seçmenin hazırlığı ve oyu
bittiğinde pencerenin kapanmasına kaç saniye kaldığını raporuna yazar. *İş:* Uçtan uca (`make e2e-admin`, e2e.yml
`e2e-admin`). *Karar:* "CI süresi".
*Karar:* Faz 10, "Sahte oylama sayfası".

### `scripts/demo/browser/networks.test.mjs`
**Özet:** Gerçek tarayıcıda: yerel oylamada cüzdan sorulmuyor; deneme ağı seçilince adres ve bakiyeler görünüyor, kullanılabilir cüzdan yoksa oylama başlamıyor; her soru ancak kendi "Evet"iyle onaylanıyor, "Hayır" koşuyu durduruyor; imza zamanı gelince sayfa uyarıyor, yüklenen oy ispatları sayılıyor; turbo-dev çalışmıyorsa nedeni program çıktısı olmadan tek cümleyle yazılıyor; Arweave ana ağı seçilince uymayan seçenekler kilitleniyor, yer ya da kredisiz cüzdan yoksa oylama başlamıyor, soru ve erken durdurma ayrıca uyarıyor.

Cüzdanlar uydurmadır. Betiğin yerinde `confirm.sh`'in gerçek sorularını soran birkaç satır bash çalışır; ağa çıkılmaz, `.env` açılmaz.
Dil ve tema üst çubuktan seçilir.
*İş:* Tarayıcı (`make browser-test`). *Karar:* "Sahte oylama sayfasında deneme ağları".

### `scripts/test/demo.test.mjs`
**Özet:** Sayfa yalnızca bilinen seçeneklerle, yerelde ya da seçilen canlı ağda oylama başlatıyor (Ethereum ana ağı seçilemiyor; Arweave ana ağında yalnızca ölçülmüş oylama, en çok 63 sahte seçmen, panelsiz); `.env` ve cüzdanlar yalnızca canlı ağ seçilince açılıyor, sayfaya yalnızca adres ve bakiye gidiyor; cevap yalnızca açık soruya iletiliyor; durdurunca her şeyi kapatıyor; başka bir site ya da ad oylama başlatamıyor, panelin giriş bağlantısını alamıyor; doğrulayıcı düğmesi sonuç ilan edilince o oylamayı açıyor; imza uyarısı ve yükleme sayacı servislerin kendi kayıtlarından geliyor.

Sahte seçmenler seçilen ispat profilinde ispatlar (BabyBear⁸'de grup boyu verilmez). devtool panelden gelen bir oylamayı
reddettiğinde nedeni, sonraki oylamayı kabul edene kadar sayfada görünür.
*İş:* Node. *Karar:* Faz 10, "Sahte oylama sayfası"; Faz 11b, "Ekranlar — teknik (PR 4b-ii)"; "Sahte oylama sayfasında deneme
ağları".

---

## Kurulum arayüzü: `apps/setup-ui`

Sırları elle `.env`'e yazmak yerine yalnızca bu bilgisayarda açılan bir sayfadan girmek için (`make setup-ui`).

### `apps/setup-ui/test/server.test.mjs`
**Özet:** Sunucu yalnızca 127.0.0.1'de; terminalin bağlantısı bir kez ve kısa süre çalışıyor; başka bir sitenin isteği (yanlış `Host`, `Origin`, `Sec-Fetch-Site`, CSRF belirteci) reddediliyor; kaydedilen hiçbir sır hiçbir yanıtta yok; cüzdanlar 0600 dosyalarda, `.env` 0600 ve yorumlarıyla; ana ağ özel anahtarı alınmıyor.

Değerler önce denetlenir; biri bozuksa hiçbir şey yazılmaz ve hata yanıtı değeri taşımaz. Ayarlı bir cüzdan yalnızca onayla
değiştirilir. Bakiye sorularında dışarı yalnızca açık adres çıkar, yapılandırılmış RPC adresi yanıta girmez. Geliştirme
anahtarı düğmesi yalnızca eksik dosyaları üretir. Boşta kalan oturum biter; "Kapat" sunucuyu durdurur. Ağ ve saat sahtedir.
`0x`'siz girilen Sepolia anahtarı `0x` ile saklanır; kurtarma kelimeleri adıyla reddedilir ve hiçbir yere yazılmaz. Ağ seçimi
`.env`'de yalnızca dört satırı değiştirir, ana ağ seçilemez. *İş:* Node. *Karar:* Faz 13, "Kurulum arayüzü"; Faz 14, "Kurulum
sayfası daha anlaşılır".

### `apps/setup-ui/test/key-check.test.mjs`
**Özet:** Cüzdan alanına yapıştırılan metin doğru tanınıyor: anahtar cüzdanların dışa aktardığı biçimlerde kabul ediliyor; kurtarma kelimeleri, adres, öteki zincirin anahtarı ve eksik kopyalanmış anahtar adıyla söyleniyor.

Yanıt, yapıştırılan metni hiçbir zaman içermez. Her hatanın Türkçe ve İngilizce metni vardır. Anahtarlar testte üretilir.
*İş:* Node. *Karar:* Faz 14, "Kurulum sayfası daha anlaşılır".

### `apps/setup-ui/browser/network.test.mjs`
**Özet:** Gerçek tarayıcıda sayfadan girilen ve içe aktarılan sırlar tarayıcının aldığı hiçbir yanıtta yok (Faz 13'ün kabulü: "ağ sekmesinde hiçbir yanıt sır içermez"); alanlar kayıttan sonra boşalıyor; bağlantısız açılan sekme hiçbir şey görmüyor.

Tarayıcının aldığı her yanıtın başlıkları ve gövdesi kaydedilir ve sırlar (JWK'nin özel alanları tek tek) aranır. Ayarlı
cüzdanı değiştirmek önce sorar; "hayır" denince istek gitmez. Yanlış yapıştırılan metin yazarken söylenir ve gönderilmez;
kurtarma kelimeleri alanda da kalmaz. Sekmeler tek tek görünür (ok tuşlarıyla da); biten adım katlanır, sıradaki açılır. Ağ
düğmesi çalıştırılacak komutları gösterir; bakiyelerin gelmesi yazılmakta olan bir alanı
boşaltmaz. Üstteki tema düğmesi de sınanır. *İş:* Tarayıcı (`make browser-test`). *Karar:* Faz 13, "Kurulum arayüzü"; Faz 14, "Kurulum sayfası daha anlaşılır".

---

## Repo betikleri: `scripts/test`

### `scripts/test/api-docs.test.mjs`
**Özet:** `docs/api.md` ve `docs/database.md` koddan sapmıyor: uç noktalar, hata kodları, portlar, sınırlar, tablolar, sütunlar ve ER diyagramları iki yönde karşılaştırılıyor; panelin sayfasının istediği her yolu panelin sunucusu karşılıyor.

Yalnızca kaynak dosyaları okur (rota tanımları, göçler, `.env.example`); servis ya da veritabanı gerekmez. Tanımadığı bir rota ya da göç
biçimini atlamaz, kalır. İstek ve cevap alanlarını, açıklamaları ve sütun türlerini (diyagramdakiler dışında) denetlemez. *İş:* Node.
*Karar:* Faz 15, "API ve veritabanı belgeleri".

### `scripts/test/check-workflows.test.mjs`
**Özet:** İş akışı kuralları denetleyicisi: iyi örnekler geçiyor, her kötü örnek tam kendi kuralıyla reddediliyor.

Sır kullanımı, tehlikeli tetikleyiciler, SHA sabitleme, log güvenliği gibi kurallar elle gözden geçirilmez.
*İş:* Node. *Karar:* Faz 0, "Teknik kararlar".

### `scripts/test/confirm.test.mjs`
**Özet:** Gerçek ağ koşusunun soruları sahte bir terminalde: yalnızca kelimenin kendisi onaydır; sorudan önce basılan tuşlar cevaba karışmaz, soru görünmeden yazılan kelime onay sayılmaz. Demo sayfasının sorusunda yalnızca o sorunun numarasıyla gelen kelime onaydır; süre dolması ve sayfanın kapanması "hayır"dır.

Yanlış cevap gösterilip yeniden sorulur, en çok üç kez; boş Enter ve girdinin sonu "hayır"dır. Terminali `script` (util-linux) kurar.
Eski `read` satırının aynı tuşlarla iptal ettiği de denetlenir. *İş:* Node. *Karar:* Faz 14, "Koşunun soruları".

### `scripts/test/config-shell.test.mjs`
**Özet:** Ayarları kabuğa aktaran betik yalnızca izinli anahtarları veriyor; sırlar çıktıya girmiyor, kabuk enjeksiyonu reddediliyor.

*İş:* Node.

### `scripts/test/deploy-contracts.test.mjs`
**Özet:** Sözleşme dağıtımı: mainnet tavansız, bayraksız, terminalsiz ya da yazılı onaysız hiçbir şey göndermiyor; bütçe ve fiyat tavanı aşılınca gönderim yok; sırlar komut satırına girmiyor.

`forge` ve `cast` yerine nasıl çağrıldıklarını kaydeden sahte programlar kullanılır; zincir ve ağ yoktur.
Sepolia anahtarı, sağlayıcı URL'si ve Etherscan anahtarı yalnızca ortam değişkenleriyle geçer, hiçbir
argümanda görünmez. RPC yanlış zinciri gösterirse ya da gas fiyatı tavanı aşarsa yalnızca kuru çalıştırma
(dry run) yapılır. CI'da `--network` bayrağı da anvil dışına çıkamaz. Sepolia anahtarı `SEPOLIA_PRIVATE_KEY_FILE`'ın
gösterdiği 0600 dosyadan okunur; `.env`'deki eski satır, açık ya da bozuk dosya yankısız reddedilir. *İş:* Node.
*Karar:* Faz 7, "Bütçe"; Faz 13, "Cüzdan anahtarlarının yeri".

### `scripts/test/doctor.test.mjs`
**Özet:** `make doctor` sırların durumunu ve açık adresleri gösteriyor, hiçbir sır değerini basmıyor.

Cüzdan anahtarlarını kendi dosyalarından okur, biçimini denetler ve adreslerini türetir; açık izinli dosyayı ve
`.env`'de kalmış eski cüzdan satırını sorun sayar. *İş:* Node. *Karar:* CLAUDE.md, "Sırlar"; Faz 13, "Cüzdan
anahtarlarının yeri".

### `scripts/test/e2e-demo.test.mjs`
**Özet:** Gerçek `scripts/e2e`, demonun deneme ağı koşusunda: onaylardan önce hiçbir servis başlamıyor; yazıcı ücretsiz sınırda durup sayfaya soruyor, izinsiz ücretli yükleme yok; Sepolia sınırında birleştirici onaysız yeniden başlıyor ve paneli bekliyor; "hayır" ve cevapsızlık koşuyu durduruyor; turbo-dev çalışmıyorsa koşu derlemeden ve soru sormadan bitiyor; Arweave ana ağında boyut iki kez denetleniyor, iki evetten önce bir şey gönderilmiyor, sınır dolunca ücretli yükleme sorulmuyor, bitince rapor saklanıyor.

Deponun geçici bir kopyasında bütün programların yerine nasıl çağrıldıklarını yazan sahteler durur; hiçbir şey gönderilmez, gerçek
`.env` açılmaz. Gerçek ağdaki davranışı göstermez; onu proje sahibinin koşusu gösterir. *İş:* Node. *Karar:* "Sahte oylama sayfasında
deneme ağları".

### `scripts/test/env-files.test.mjs`
**Özet:** `.env.example` ve `.env.ci`: gerçek sır yok; tek özel anahtar Anvil'in açık test anahtarı; CI profilleri.

*İş:* Node.

### `scripts/test/envfile.test.mjs`
**Özet:** Node ayar yükleyicisi: ayrıştırma, `[SIR]` şeması, CI algılama; CI'da `.env` hiç açılmıyor.

Rust yükleyicisiyle aynı ortak fikstürleri geçer (`crates/config/src/lib.rs`). *İş:* Node.

### `scripts/test/envfile-write.test.mjs`
**Özet:** `.env`'e yazım: yalnızca değişen `KEY=` satırları değişiyor, öteki her bayt kalıyor; `.env` yoksa `.env.example`'dan başlanıyor; sonuç 0600; yazılan değer aynen geri okunuyor; CI ve uçtan uca katmanları hiç yazılmıyor.

Geçici dosya + yeniden adlandırma sonrası geride geçici dosya kalmaz; bağlantı (symlink) olan `.env` reddedilir;
değişmeyen değer dosyayı yeniden yazdırmaz. Yazılamayan değerler (satır sonu, iki tür tırnak) yankısız reddedilir.
*İş:* Node. *Karar:* Faz 13, "`.env`'e yazım".

### `scripts/test/reports-raw.test.mjs`
**Özet:** Raporların ham ölçüm dosyaları arşive girip bayt bayt aynı çıkıyor; var olan dosyanın üzerine yazılmıyor; git'te yalnızca arşivler var.

Yeniden paketleme, yalnızca eski arşivde duran dosyaları kaybetmez; aynı dosyalar aynı arşivi verir. İçinde başka bir dosya olan arşiv
açılmaz. *İş:* Node. *Karar:* Faz 14, "Ham ölçüm dosyaları git'te arşivde durur".

### `scripts/test/ui-colors.test.mjs`
**Özet:** Beş sayfanın renkleri: üç kopya renk bloğu ve iki kopya tema betiği aynı, her sayfa cihazın temasına karşı da açık ya da koyu yapılabiliyor, yazı taşıyan her renk çifti iki temada en az 4,5 : 1 karşıtlıkta, stil dosyaları dışarıdan hiçbir şey yüklemiyor.

Yalnızca stil dosyalarını okur; tarayıcı ya da derleme gerekmez. Alan kenarları için sınır 3 : 1'dir (WCAG 2.2). Renk bloğunun dışında
yazılmış renk bulursa kalır (iki istisna: demo sayfasının bandı ve paneldeki pencerenin arkasındaki gölge). Hangi rengin hangi zeminde
kullanıldığını sayfadan çıkarmaz; çiftlerin listesi testin içindedir. *İş:* Node. *Karar:* Faz 15, "Arayüzün görünümü".

### `scripts/test/wallets.test.mjs`
**Özet:** Cüzdan anahtarları kendi dosyalarında: dosya yalnızca özel (0600) ve düzenli dosyaysa okunuyor; eski `.env` satırı reddediliyor; `make wallets-migrate` eski satırları 0600 dosyalara taşıyor, `.env`'in öteki satırlarını değiştirmiyor, hiçbir şeyin üzerine yazmıyor, değer basmıyor.

Bozuk biçimli anahtar taşınmaz, satırı kalır; terminal yoksa `--yes` ister; CI'da çalışmaz. Bütün anahtarlar test
sırasında üretilir. *İş:* Node. *Karar:* Faz 13, "Cüzdan anahtarlarının yeri".

### `scripts/test/gitignore.test.mjs`
**Özet:** `.gitignore` sır taşıyabilecek her yolu yok sayıyor, kaynakları ve şablonları izliyor.

*İş:* Node.

### `scripts/test/hooks.test.mjs`
**Özet:** Git kancaları: yapay zekâ ortak yazar satırı reddi; pre-commit ve pre-push gitleaks ile sırrı durduruyor.

*İş:* Node. *Karar:* "Güvenlik bakımı", "pre-push sır taraması".

### `scripts/test/install-scripts.test.mjs`
**Özet:** Kurulumda betik çalıştırmak isteyen her npm paketi için `allowScripts`'te bir karar var; yalnızca bilinen betik çalışıyor.

Kök çalışma alanında hiçbir betiğe, `tools/arlocal`'da yalnızca `sqlite3@5.1.7`'ye izin verilir. Yeni bir paketin betiği kararsız kalırsa
test kalır: npm 12 onu engeller, ama npm 11 (Node 24 ve CI) yalnızca uyarıp çalıştırır. Ayrıca `bigint-buffer`'ın açık içeren C kodunun
derlenmemiş olduğuna bakar. *İş:* Node. *Karar:* Faz 15, "ArLocal uyarıları ve Turbo SDK zinciri".

### `scripts/test/keys-dev.test.mjs`
**Özet:** `make keys-dev` geliştirme anahtarlarını 600 izinle üretiyor, değer basmıyor, sormadan üzerine yazmıyor.

*İş:* Node.

### `scripts/test/licenses.test.mjs`
**Özet:** npm lisans izin listesi: SPDX ifadeleri; GPL yalnızca arweave-writer zincirinden erişilebiliyorsa kabul; lisans alanı olmayan iki paket için onaylı değerler.

*İş:* Node. *Karar:* CLAUDE.md, "Kod ve süreç" (lisans izin listesi); Faz 8, "Lisanslar ve sürümler".

### `scripts/test/metrics-stack.test.mjs`
**Özet:** `metrics` profili: Prometheus'un hedef listesi yalnızca loopback'te (Docker Desktop'ta `host.docker.internal`); dört Grafana panosu geçerli, sabit veri kaynağını kullanıyor ve yalnızca `docs/METRICS.md`'de tanımlı metrikleri okuyor.

*İş:* Node. *Karar:* Faz 12, "Prometheus ve Grafana".

### `scripts/test/postgres-settings.test.mjs`
**Özet:** Postgres hiçbir dayanıklılık ayarı kapatılmadan başlatılıyor (`fsync`, `synchronous_commit`, `full_page_writes`); bütün servislerin bağlantıları, işçinin izin verilen en yüksek eşzamanlılığında da `max_connections`'a sığıyor.

Fiş alan seçmenin oyu bir çökmeden sonra da yerinde olmalıdır. Havuzların boyu kaynak koddan okunur: yeni ya da büyüyen bir havuz
kendiliğinden sayılır. *İş:* Node. *Karar:* Faz 14, "İşçinin eşzamanlılığı ve Postgres ayarı".

### `scripts/test/test-summary.test.mjs`
**Özet:** CI test özeti: cargo, node ve forge çıktısındaki testler doğru dosyaya bağlanıyor, kalan testler açık görünüyor, çıktı yoksa bu söyleniyor.

*İş:* Node. *Karar:* "CI bakımı", "CI test özeti".

### `scripts/test/tests-catalog.test.mjs`
**Özet:** Bu katalog: test içeren her dosya burada ve her girdinin bir Özet satırı var; olmayan dosya girdisi kalmamış.

*İş:* Node. *Karar:* "CI bakımı", "CI test özeti".
