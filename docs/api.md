# HTTP arayüzleri ve portlar

Servislerin uç noktaları (endpoint), kimin çağırdığı, istek ve cevap alanları, hata kodları ve portlar. Kaynak koddur; gövdelerin tam
tanımı [`crates/api`](../crates/api/src/)'dedir. Uç nokta, hata kodu, port ve ayar tabloları kodla karşılaştırılır:
[`scripts/test/api-docs.test.mjs`](../scripts/test/api-docs.test.mjs) sapma olursa kalır. İstek ve cevap alanları ile açıklamalar bu testin
dışındadır.

**İçindekiler:** [1. Genel kurallar](#1-genel-kurallar) · [2. Hata kodları](#2-hata-kodları) · [3. Sınırlar](#3-sınırlar) ·
[4. Oylama sunucusu](#4-oylama-sunucusu-voting-server) · [5. e-Devlet](#5-e-devlet-edevlet-mock) ·
[6. Aktarıcı ve ağ geçidi](#6-aktarıcı-ve-ohttp-ağ-geçidi) · [7. Yönetim API'si](#7-yönetim-apisi-admin-api) ·
[8. Panelin yerel sunucusu](#8-panelin-yerel-sunucusu-admin-cli-panel) · [9. Öteki yerel sunucular](#9-öteki-yerel-sunucular) ·
[10. Kim neyi çağırır](#10-kim-neyi-çağırır) · [11. Portlar](#11-portlar)

## 1. Genel kurallar

- **Biçim:** JSON, API sürümü `"v": 1`. Her istek ve cevap gövdesi `v` taşır (hata cevapları dahil).
- **Kodlama:** özetler ve kimlikler küçük harfli hex; anahtar, imza, ispat ve resim base64. `election_id` 28 bayttır (56 hex karakter).
- **İmzalı nesne:** `{"statement": …, "signature": …}`; bildirge (manifest) `{"manifest": …, "signature": …}`. İmzalar ML-DSA-65'tir.
- **Katı okuma:** okunamayan her gövde aynı cevabı alır: 400 `malformed request`. İstek tipleri bilinmeyen alanı reddeder; tek istisna
  `allow-spending`'dir.
- **İki ispat profili:** BabyBear⁴'te özetler (K, C_e, N_e, kökler, yapraklar) 32 bayt, BabyBear⁸'de 60 bayttır; alan adları aynıdır. Oylamanın
  profilinden olmayan izin, taahhüt, oy, anket, oylama kökü ya da sonuç isteği 400 alır. Durum sorgularında öteki profilin değeri
  bilinmeyen değer gibi 404 alır.
- **Seçmen değerleri adreste yer almaz:** C_e ve N_e yalnızca `POST` gövdesindedir.
- **Tekrar:** yönetimin imzaladığı aynı içerik yeniden gönderilirse hiçbir şey değişmez, cevap yine 200'dür. Farklı içerik 409 alır.

### Dinleyici türleri

Her istek işleyiciden önce bir kapıdan geçer (`crates/net/src/http/guard.rs`):

| Tür | Kullanan | Kural |
|---|---|---|
| Kimlikli (identified) | e-Devlet'in kayıt dinleyicisi, yönetim API'si, panel | `POST` izinli bir `Origin` taşımalı (yoksa 403) ve `application/json` olmalı |
| Kimliksiz (anonymous) | oylama sunucusu, e-Devlet'in ikinci dinleyicisi | `Cookie` ya da `Authorization` taşıyan istek 400 alır. `Origin` zorunlu değil, varsa izinli olmalı. `POST` `application/json` olmalı |
| İçeriği gizli (oblivious) | aktarıcı, ağ geçidi | Kimliksiz gibi, ama `POST` `message/ohttp-req` olmalı |

- `GET`, `POST` ve `OPTIONS` dışındaki yöntem 400 alır. `OPTIONS` 204 alır; CORS başlıkları yalnızca izinli kaynağa verilir ve kimlik bilgisine izin
  vermez.
- Yolu olan ama o yöntemi olmayan istek (ör. `GET /v1/ballots`) 405 alır; bu cevabın gövdesi boştur. Bilinmeyen yol 404 `not_found` alır.
- Cevaplar `X-Content-Type-Options: nosniff` ve, uç kendisi başka bir değer koymadıysa, `Cache-Control: no-store` taşır. Değişmeyen açık
  belgeler (aşağıda "önbelleklenir") `public, max-age=31536000, immutable` taşır.
- **Taşıma:** düz HTTP yalnızca geri döngü (loopback) adresinde açılır. Başka adreste TLS 1.3 zorunludur; HTTP/1.1 konuşulur. Kimliksiz
  dinleyiciler TLS oturumunu sürdürmez ve bağlantı başına tek istek alır; böylece bir cihazın iki isteği bağlantıdan eşleştirilemez.

## 2. Hata kodları

Gövde: `{"v": 1, "code": "…", "message": "…"}`. İletiler istekteki seçmen değerlerini (kimlik, K, C_e, N_e) yinelemez.

| Kod | HTTP | Anlamı |
|---|---|---|
| `bad_request` | 400 | Okunamayan gövde, kural dışı değer, geçersiz ispat, yanlış içerik türü |
| `unsupported_version` | 400 | `v` 1 değil |
| `unauthorized` | 401 | Kimlik ya da parola yanlış; oturum yok |
| `forbidden` | 403 | İzinsiz kaynak ya da adres; imza yönetimin değil; kapanmamış oylamanın sayımı |
| `not_found` | 404 | Bilinmeyen yol, oylama ya da değer |
| `conflict` | 409 | Zaten kesinleşmiş bir şeyin farklısı |
| `wrong_phase` | 409 | Oylama bu isteğin evresinde değil |
| `payload_too_large` | 413 | Gövde sınırın üstünde |
| `rate_limited` | 429 | Hız sınırı; bekleme süresi `Retry-After` başlığında (saniye) |
| `internal` | 500 | Beklenmeyen hata; nedeni yazılmaz |
| `unavailable` | 503 | Meşgul ya da bağlı olunan servis hazır değil |

Aşağıdaki tablolar yalnızca uca özgü hataları yazar. Her uçta ayrıca: 400 (gövde, sürüm, kapı), 413, 500. Yolunda `{election_id}` olan uçlarda:
okunamayan kimlik 400, bilinmeyen oylama 404. İki yerde 400 cevabı JSON değil, düz metindir: `requeue`'nun sayı olmayan `{id}`'si ve denetim
kaydının okunamayan sorgusu (axum'un kendi cevabı).

## 3. Sınırlar

**Bağlantı** (dinleyici başına; `crates/net/src/limits.rs`, `crates/net/src/lib.rs`): aynı anda 1.024 bağlantı (fazlası sırada bekler), TLS el
sıkışması 10 s, başlık 10 s, gövde 60 s, bağlantının ömrü 5 dakika ve sürmekte olan son istek için 60 s daha.

**Gövde:**

| Dinleyici | En büyük gövde |
|---|---|
| Oylama sunucusu | 1 MiB; bildirge yayını 3 MiB |
| e-Devlet, kimlikli | 64 KiB |
| e-Devlet, kimliksiz | 1 MiB |
| Aktarıcı ve ağ geçidi | En büyük dolgulu OHTTP isteği: 4 × 320 KiB ve kapsülleme payı |
| Yönetim API'si ve panel | 64 KiB; taslak 3 MiB |

**Hız** (istemci adresi başına, belirteç kovası; IPv6 /64 olarak sayılır). Ayarlanabilenler ve varsayılanları:

| Ayar | Varsayılan | Neyi sınırlar |
|---|---|---|
| `VOTING_GATEWAY_RATE_BURST` | 600 | Ağ geçidinden gelen seçmen istekleri (oylama sunucusu), bir anda |
| `VOTING_GATEWAY_RATE_PER_MINUTE` | 6000 | Aynısı, dakikada |
| `VOTING_RATE_BURST` | 20 | Yönetimin `POST`'ları ve geliştirmede doğrudan gelen seçmen istekleri, bir anda |
| `VOTING_RATE_PER_MINUTE` | 60 | Aynısı, dakikada |
| `EDEVLET_GATEWAY_RATE_BURST` | 600 | Ağ geçidinden gelen izin istekleri, bir anda |
| `EDEVLET_GATEWAY_RATE_PER_MINUTE` | 6000 | Aynısı, dakikada |
| `EDEVLET_RATE_BURST` | 20 | Geliştirmede doğrudan gelen izin istekleri, bir anda |
| `EDEVLET_RATE_PER_MINUTE` | 60 | Aynısı, dakikada |
| `RELAY_RATE_BURST` | 20 | Aktarıcıya gelen istekler, bir anda |
| `RELAY_RATE_PER_MINUTE` | 60 | Aynısı, dakikada |

Kodda sabit olanlar: e-Devlet'in parola isteyen iki ucu adres başına bir anda 20, dakikada 20; kimlik başına art arda 3 yanlış paroladan sonra her
yanlışta ikiye katlanan bekleme (1 s'den 15 dakikaya; 24 saat sonra unutulur). Yönetim girişinin üç `POST`'u bir anda 30, dakikada 60. Oylama
sunucusunun `GET`'leri, e-Devlet'in uygunluk listesi ve sayıları için hız sınırı yoktur.

**Kimden:** `APP_ENV=dev` dışında seçmen istekleri (taahhüt, oy, anket, izin) yalnızca ağ geçidinin adreslerinden (`VOTING_GATEWAY_ADDRS`,
`EDEVLET_GATEWAY_ADDRS`), ağ geçidinin iki ucu da yalnızca aktarıcının adreslerinden (`OHTTP_RELAY_ADDRS`) kabul edilir; başkası 403 alır.

## 4. Oylama sunucusu (`voting-server`)

Tek, kimliksiz dinleyici. Kod: [`services/voting-server`](../services/voting-server/src/). İki tür yetki vardır: seçmen istekleri ispatla ya da
bilinen değerle, yönetim istekleri içeriklerindeki ML-DSA imzasıyla kabul edilir. Oturum yoktur.

**Seçmen uçları** (cihazdan OHTTP aktarıcısıyla gelir):

| Uç | İstek | Cevap | Hatalar |
|---|---|---|---|
| `POST /v1/commitments` | `permit` (e-Devlet imzalı izin), `proof` (uygunluk ispatı) | `commitment`, `state` | 400 profil, izin imzası, ispat biçimi · 404 · 409 hazırlık dışında · 503 bekleyen sınırı |
| `POST /v1/commitments/status` | `election_id`, `commitment` | Aynısı | 404 bilinmeyen C_e |
| `POST /v1/ballots` | `election_id`, `nullifier`, `vote`, `proof` (oy ispatı) | `state`, `receipt` (sayılan oyda sunucu imzalı fiş, yoksa `null`) | 400 profil, seçenek, ispat biçimi · 404 · 409 `conflict` N_e zaten sayıldı · 409 `wrong_phase` oylama açık değil · 503 bekleyen sınırı |
| `POST /v1/ballots/status` | `election_id`, `nullifier` | Aynısı | 404 bilinmeyen N_e |
| `POST /v1/survey` | `election_id`, `nullifier`, `answer` (`confirm` / `dispute`), `proof` (anket ispatı) | `answer` (geçerli olan ilk yanıt), `first` | 400 profil, ispat · 403 N_e sayılmamış · 404 · 409 sonuç kesinleşmedi · 503 meşgul |

- **Önce kayıt, sonra karar:** taahhüt ve oy `pending` olarak yazılır, ispatı doğrulama işçisi denetler. Cevap kararı en çok 1 s bekler; karar
  gelmediyse `pending` döner ve cihaz durumu sorar.
- **Durumun biçimi:** `{"state": "accepted"}`; retlerde `{"state": "rejected", "reason": "…"}`.
  Taahhüt: `pending`, `accepted`, `rejected` (`bad_permit`, `invalid_proof`, `wrong_root`, `duplicate`, `malformed`).
  Oy: `pending` → `verified` → `stored` → `grouped` → `final`, ya da `rejected` (`invalid_proof`, `wrong_root`, `wrong_election`, `invalid_vote`,
  `duplicate`, `election_closed`, `malformed`).
- **409 `conflict` doğrulanmamış bir ispata dayanmaz:** yalnızca ispatı geçerli bulunmuş bir oy N_e'yi kapatır.
- **Bekleyen sınırı:** oylama başına 2.048, aynı C_e ya da N_e için 4 bekleyen kayıt.
- **Anket:** aynı anda 2 ispat doğrulanır, öteki istekler en çok 5 s bekler. İspat saklanmaz.

**Açık belgeler** (herkese aynı cevap, yetki istemez):

| Uç | Cevap | Hatalar |
|---|---|---|
| `GET /v1/elections` | `elections`: en çok 100 oylama (`manifest`, `phase`, varsa `preparation_end`), oylaması en geç biten önce | |
| `GET /v1/elections/{election_id}` | `manifest`, `phase`, varsa `preparation_end` | |
| `GET /v1/elections/{election_id}/images` | `images`: bütün aday resimleri (`number`, `data`); önbelleklenir | |
| `GET /v1/elections/{election_id}/voting-tree/draft` | İmzasız `root`, `leaves` (her C_e izniyle) | 409 ağaç dondurulmadı |
| `GET /v1/elections/{election_id}/voting-tree` | İmzalı `root`, `leaves`; önbelleklenir | 409 kök imzalanmadı |
| `GET /v1/elections/{election_id}/result/draft` | İmzasız `result` | 409 birleştirme bitmedi |
| `GET /v1/elections/{election_id}/result` | İmzalı `result` | 409 sonuç imzalanmadı |
| `GET /v1/elections/{election_id}/publication` | `on_ethereum`, `items` (`kind`, `sha256`, `arweave_id`), `ballot_proofs` ve `layer_proofs` (yalnızca `total`, `uploaded`) | |
| `GET /v1/elections/{election_id}/survey` | `confirm`, `dispute` toplamları | 409 sonuç kesinleşmedi |

Tek bir yaprağın, resmin ya da seçmenin sorulduğu bir uç yoktur: böyle bir istek kimin neye baktığını söylerdi.

**Yönetim uçları** (yetki: gövdedeki yönetim imzası; başka imza 403; başarı `{"v": 1}`):

| Uç | İstek | Hatalar |
|---|---|---|
| `POST /v1/elections` | İmzalı `manifest`, `images` | 400 başka sunucu anahtarı, resimler özetlere uymuyor · 409 kayıt kesimi geçti ya da başka bildirge var |
| `POST /v1/elections/{election_id}/preparation-end` | İmzalı `end` (`ends_at`) | 400 duyurulan hazırlığın dışında · 409 `conflict` daha önce erken bitirildi · 409 `wrong_phase` hazırlık sürmüyor ya da saat geçmiş |
| `POST /v1/elections/{election_id}/voting-root` | İmzalı `root` | 400 başka oylama ya da profil · 409 ağaç dondurulmadı ya da kök farklı |
| `POST /v1/elections/{election_id}/result` | İmzalı `result` | 400 başka oylama ya da profil · 409 birleştirme bitmedi ya da sonuç farklı |

İmzalı sonuç `chain_write` işini kuyruğa koyar; oylama, sonuç Ethereum'a ve bütün öğeler Arweave'e yazılınca `final` olur.

## 5. e-Devlet (`edevlet-mock`)

Gerçek e-Devlet'in yerine geçen bir taklittir; yalnızca `TEST-` ile başlayan uydurma kimlikler vardır. İki ayrı porttan dinler, böylece kimlik
taşıyan istek ile C_e taşıyan istek aynı bağlantıda buluşmaz. Kod: [`services/edevlet-mock`](../services/edevlet-mock/src/).

**Kimlikli dinleyici:**

| Uç | Yetki | İstek | Cevap | Hatalar |
|---|---|---|---|---|
| `POST /v1/registration` | Kimlik ve parola | `identity`, `password`, `registration_key`, `registration_key_wide` (iki profilin K'si) | `acknowledgement`, `acknowledgement_wide` (imzalı onaylar), `fingerprint` | 400 `TEST-` kimliği değil, parola 256 bayttan uzun · 401 · 409 anahtar daha önce kaydedildi · 429 · 503 meşgul |
| `POST /v1/registration/status` | Kimlik ve parola | `identity`, `password` | `registration_key`, `registration_key_wide`, `fingerprint` (etkin kayıt yoksa `null`) | 400 · 401 · 429 · 503 |
| `POST /v1/elections` | Yönetim imzası | İmzalı `manifest` | `{"v": 1}` | 400 başka e-Devlet anahtarı · 403 · 409 kayıt kesimi geçti ya da başka bildirge var |
| `POST /v1/elections/{election_id}/preparation-end` | Yönetim imzası | İmzalı `end` | `{"v": 1}` | 400 duyurulan hazırlığın dışında · 403 · 409 daha önce bitirildi, sürmüyor ya da saat geçmiş |
| `GET /v1/elections/{election_id}/counts` | Yok | | `eligible_total`, `by_province`, `by_age_band` (5'ten küçük sayı `null`), `permits_total` | 409 ağaç kurulmadı |

Oturum yoktur: her istek kimliği ve parolayı taşır. Yeni K eskisini iptal eder; aynı K'nin yeniden gönderilmesi yalnızca yeni bir onay döndürür.
Aynı anda en çok 4 parola denetlenir (Argon2id), sıra en çok 5 s beklenir.

**Kimliksiz dinleyici:**

| Uç | Yetki | İstek | Cevap | Hatalar |
|---|---|---|---|---|
| `GET /v1/elections/{election_id}/eligibility` | Yok | | İmzalı `root`, `leaves` (bütün yapraklar, sıralı); önbelleklenir | 404 ağaç kurulmadı |
| `POST /v1/permits` | Uygunluk ispatı | `election_id`, `commitment`, `proof` | `permit` (imzalı izin) | 400 profil, ispat · 409 ağaç yok (bilinmeyen oylama dahil) ya da hazırlık dışında · 503 meşgul |

Aynı C_e hep aynı izni alır. Aynı anda en çok 2 ispat doğrulanır, sıra en çok 5 s beklenir.

## 6. Aktarıcı ve OHTTP ağ geçidi

Oblivious HTTP (RFC 9458): aktarıcı (relay) seçmenin IP adresini görür ama içeriği göremez, ağ geçidi (gateway) içeriği görür ama IP adresini
göremez. Kod: [`services/relay-mock`](../services/relay-mock/src/).

**Aktarıcı (`relay-mock`):**

| Uç | İstek | Cevap | Hatalar |
|---|---|---|---|
| `POST /v1/ohttp` | Kapsüllenmiş istek (`message/ohttp-req`) | Kapsüllenmiş cevap (`message/ohttp-res`) | 400 dolgulu boyutlardan değil ya da ağ geçidi çözemedi · 429 (gövde okunmadan) · 503 meşgul ya da ağ geçidi cevap vermedi |
| `GET /v1/ohttp-keys` | | `signed`: ağ geçidinin yönetim imzalı anahtar yapılandırması (`key_configs`, `not_after`) | 429 · 503 |

**Ağ geçidi (`ohttp-gateway`):**

| Uç | İstek | Cevap | Hatalar |
|---|---|---|---|
| `POST /v1/ohttp` | Kapsüllenmiş istek | Kapsüllenmiş cevap | 400 çözülemedi · 403 aktarıcı değil · 503 meşgul |
| `GET /v1/ohttp-keys` | | Aktarıcınınkiyle aynı | 403 aktarıcı değil |

- **İçteki istek** yalnızca şu hedeflere gider; başka hedef ya da yol şifreli cevabın içinde 404 alır:

| Hedef | Yollar (`POST`) |
|---|---|
| `voting` | `/v1/commitments`, `/v1/commitments/status`, `/v1/ballots`, `/v1/ballots/status`, `/v1/survey` |
| `edevlet` | `/v1/permits` |

- İçteki istek `https` şemalı bir `POST` olmalı ve tek başlığı `content-type: application/json` olmalıdır (yoksa içte 400).
- **Dolgu (padding):** istekler 320 KiB'nin katlarına (en çok 4; seçmen cihazı BabyBear⁸'de en az 2), cevaplar 16 KiB'nin katlarına (en çok 32)
  tamamlanır.
- İkisi de aynı anda en çok 64 isteği işler, fazlası 503 alır. Çözme başarılıysa sonuç ne olursa olsun dıştaki cevap 200'dür; hatalar
  şifrelemenin içindedir.

## 7. Yönetim API'si (`admin-api`)

Kimlikli dinleyici. Oylamaları ilerleten hiçbir imzayı atmaz ve özel anahtar tutmaz: imzalar `admin-cli`'dadır ve doğrudan oylama sunucusuna ve
e-Devlet'e gider. Kod: [`services/admin-api`](../services/admin-api/src/).

**Oturum:** `zkv_admin` çerezi (`HttpOnly`, `Secure`, `SameSite=Strict`, `Path=/v1/admin`). `x-zkv-background` başlığı taşıyan istek kullanım
sayılmaz, yani oturumu uzatmaz.

| Ayar | Varsayılan | Anlamı |
|---|---|---|
| `SESSION_TTL_SECONDS` | 28800 | Oturumun en uzun ömrü (8 saat) |
| `SESSION_IDLE_SECONDS` | 1800 | Kullanılmadan geçebilecek süre (30 dakika) |

**Giriş** (oturum istemez):

| Uç | İstek | Cevap | Hatalar |
|---|---|---|---|
| `POST /v1/admin/challenge` | | `challenge`: 32 rastgele bayt; 120 s, tek kullanım | 429 · 503 aynı anda 1.024 açık soru |
| `POST /v1/admin/login` | `public_key`, `challenge`, `signature` | `token` (tek kullanım), `expires_in` (120 s) | 401 · 429 |
| `POST /v1/admin/session` | `token` | Çerez ve `admin_key` (SHA-256), `expires_at`, `idle_seconds` | 401 · 429 |
| `GET /v1/admin/session` | | Aynı alanlar | 401 |

**Oturum isteyenler** (oturumsuz istek 401 alır):

| Uç | İstek | Cevap | Hatalar |
|---|---|---|---|
| `POST /v1/admin/logout` | | `{"v": 1}`; çerez silinir | |
| `GET /v1/admin/drafts` | | Yayımlanmamış taslaklar, yeniden eskiye | |
| `POST /v1/admin/drafts` | `name`, `candidates`, `blank_vote`, `voter_criteria`, `schedule`, `tree_depth`, `proof_profile` | `election_id` | 400 kural dışı değer · 503 sözleşmeler kurulmadı ya da servisler hesaplarını bildirmedi |
| `GET /v1/admin/drafts/{election_id}` | | İmzalanacak `manifest`, `images` | |
| `POST /v1/admin/drafts/{election_id}/discard` | | `{"v": 1}` | 409 yayımlanmış |
| `GET /v1/admin/elections` | | En çok 200 oylama: evre, takvim, imza kapıları | |
| `GET /v1/admin/elections/{election_id}` | | Bildirge, evre, taahhüt ve oy sayıları, yayın, Sepolia harcaması | |
| `GET /v1/admin/elections/{election_id}/progress` | | Canlı izleme: `now` ve servislerin son 200 ilerleme notu, yeniden eskiye (`at`, `step`, `event`, `item`, `done`, `total`) | |
| `GET /v1/admin/elections/{election_id}/report` | | Açık rapor: sayılar, Ethereum işlemleri, Arweave yüklemeleri, toplamlar, USD kurları; her evrede | |
| `POST /v1/admin/elections/{election_id}/allow-spending` | `limit_wei` (ekranda görünen sınır) | `{"v": 1}`; sınır bir adım artar | 409 sınır değişmiş ya da bekleyen yazım yok |
| `GET /v1/admin/elections/{election_id}/tally` | | `unofficial` (aday başına), `signed`, `survey` | 403 oylama kapanmadı |
| `GET /v1/admin/elections/{election_id}/result-files` | | `files` (`name`, `size`): birleştiricinin sonuç klasörü | 403 oylama kapanmadı · 409 birleştirme bitmedi |
| `GET /v1/admin/elections/{election_id}/result-files/{*name}` | | Dosyanın baytları (`application/octet-stream`) | 403 · 404 listede olmayan ad · 409 |
| `GET /v1/admin/jobs/failed` | | En çok 200 başarısız iş | |
| `POST /v1/admin/jobs/{id}/requeue` | | `{"v": 1}` | 404 başarısız böyle bir iş yok |
| `GET /v1/admin/wallets` | | Hesaplar, bakiyeler, sözleşmeler, gas fiyatı, son işlemler (30 s önbellek) | |
| `GET /v1/admin/keys` | | Yönetim, e-Devlet, sunucu ve OHTTP anahtarlarının SHA-256 parmak izleri | |
| `GET /v1/admin/audit` | Sorgu: `before`, `election_id`, `action` (hepsi isteğe bağlı) | Sayfa başına 100 denetim kaydı, `more` | 400 bilinmeyen `action` |

Oylama sürerken hiçbir cevap aday başına sayı içermez; `tally` ve sonuç dosyaları evre `counting` ya da `final` olunca açılır.

## 8. Panelin yerel sunucusu (`admin-cli panel`)

Panel, yönetimin kendi bilgisayarında yalnızca geri döngü adresinde (düz HTTP) çalışır. Tarayıcının çerezi (`zkv_panel`) bu süreçle olan
oturumundur; yönetim API'sinin çerezi, anahtar ve parola tarayıcıya gitmez. `Host`'u başka olan, `Origin`'i ya da `Sec-Fetch-Site`'ı başka site
gösteren istek 403 alır. Panelin dosyaları da buradan sunulur. Kod: [`apps/admin-cli/src/panel`](../apps/admin-cli/src/panel/).

| Uç | İstek | Cevap | Hatalar |
|---|---|---|---|
| `POST /v1/local/session` | `token` (terminaldeki bağlantıdan; 120 s, tek kullanım) | Çerez ve yönetim API'sinin oturum alanları, `key_until`, `trial` (geliştirme anahtarı) | 401 · 503 yönetim API'sine ulaşılamadı |
| `GET /v1/local/session` | | Aynı alanlar | 401 |
| `POST /v1/local/logout` | | `{"v": 1}`; iki oturum da biter | |
| `POST /v1/local/sign/{kind}/{election_id}/prepare` | `lang` (`tr` / `en`), yalnızca erken bitişte `ends_at` | `number`; denetimler arka planda başlar | 404 bilinmeyen `kind` |
| `GET /v1/local/sign/{number}` | | `state`: `working`, `ready` (gösterilecek içerik, adaylarının adıyla resimler ve 5 dakikalık `confirmation`) ya da `refused` | 404 |
| `POST /v1/local/sign/confirm` | `confirmation` | `state`: `signed`, `locked` (anahtar terminalde açılmalı), `gone` ya da `failed` | |

`kind`: `election`, `preparation-end`, `voting-root`, `result`. İmzalanan, gösterilen içeriktir; tarayıcı içerik gönderemez. Anahtar 15 dakika
imzasız kalırsa bellekten silinir; parolasız geliştirme anahtarı (`trial`) oturum boyunca kalır. `POST /v1/local/session` ve `GET /v1/local/session` dışındaki uçlar oturum ister (401).

**Yönetim API'sine iletilenler** (sabit liste; kimlikler ayrıştırılıp yeniden yazılır, durum kodu ve gövde aynen döner; yönetim API'sine
ulaşılamazsa 503):

| Uç |
|---|
| `GET /v1/admin/drafts` |
| `POST /v1/admin/drafts` |
| `GET /v1/admin/drafts/{election_id}` |
| `POST /v1/admin/drafts/{election_id}/discard` |
| `GET /v1/admin/elections` |
| `GET /v1/admin/elections/{election_id}` |
| `GET /v1/admin/elections/{election_id}/progress` |
| `GET /v1/admin/elections/{election_id}/report` |
| `GET /v1/admin/elections/{election_id}/tally` |
| `POST /v1/admin/elections/{election_id}/allow-spending` |
| `GET /v1/admin/jobs/failed` |
| `POST /v1/admin/jobs/{id}/requeue` |
| `GET /v1/admin/wallets` |
| `GET /v1/admin/keys` |
| `GET /v1/admin/audit` |

Listede olmayan her `/v1/` yolu 404 alır; giriş, oturum ve sonuç dosyaları bilerek listede değildir.

## 9. Öteki yerel sunucular

Hepsi yalnızca geri döngü adresinde dinler.

**Metrikler.** Servislerin ayrı portundaki Prometheus metni; port ayarı boşsa kapalıdır:

| Uç | Cevap |
|---|---|
| `GET /metrics` | Toplam sayaçlar ve süreler; seçmenle ilgili değer yok ([`METRICS.md`](METRICS.md), "Canlı metrikler") |

**Sahte oylama sayfası** (`make demo`, [`scripts/demo/server.mjs`](../scripts/demo/server.mjs)). Sayfanın dosyalarını da sunar:

| Uç | İş |
|---|---|
| `GET /state` | Koşunun durumu |
| `POST /start` | Sahte oylamayı başlatır |
| `POST /stop` | Durdurur |
| `POST /wallets` | Seçilen deneme ağlarının cüzdanları: adres ve bakiye; `.env`'i yalnızca bu uç ve deneme ağında başlatma açar |
| `POST /answer` | Koşunun açık sorusuna cevap: ağın adı ya da `no` |
| `GET /open/admin` | Panele yönlendirir (tek kullanımlık giriş bağlantısı) |
| `GET /open/voter` | Seçmen uygulamasına yönlendirir |
| `GET /open/verifier` | Doğrulayıcı sayfasına yönlendirir |

**Kurulum sayfası** (`make setup-ui`, [`apps/setup-ui`](../apps/setup-ui/src/server.mjs)). Terminaldeki tek kullanımlık bağlantı 5 dakika, oturum
kullanılmazsa 30 dakika geçerlidir; oturumlu `POST`'lar `x-csrf-token` ister. Kaydedilmiş hiçbir sır tarayıcıya geri verilmez:

| Uç | İş |
|---|---|
| `POST /api/login` | Bağlantının belirtecini oturuma çevirir |
| `GET /api/session` | CSRF belirteci |
| `GET /api/status` | Hangi ayarın dolu olduğu (değerler değil) |
| `GET /api/balances` | Cüzdanların açık adreslerinin bakiyeleri |
| `POST /api/save` | Ayarları ve cüzdan anahtarlarını kaydeder |
| `POST /api/networks` | Seçilen ağın ayarlarını kaydeder |
| `POST /api/generate` | Eksik geliştirme anahtarlarını üretir (`make keys-dev`); var olanı değiştirmez |
| `POST /api/migrate` | `.env`'de kalmış eski cüzdan anahtarlarını dosyalara taşır |
| `POST /api/quit` | Sayfayı kapatır |

Seçmen uygulaması ile doğrulayıcı sayfası sabit dosyalardır; sunucularının uç noktası yoktur.

## 10. Kim neyi çağırır

| Çağıran | Çağrılan |
|---|---|
| Seçmen uygulaması (`voter-web`), doğrudan | e-Devlet: kayıt ve durumu, uygunluk listesi. Oylama sunucusu: oylama listesi, resimler, oylama ağacı, sonuç, yayın. Aktarıcı: `ohttp-keys` |
| Seçmen uygulaması, aktarıcıyla | İzin, taahhüt ve durumu, oy ve durumu, anket |
| Aktarıcı | Ağ geçidi |
| Ağ geçidi | Oylama sunucusunun beş seçmen ucu, e-Devlet'in izin ucu |
| `admin-cli` (komutlar ve panel) | Yönetim API'si. Oylama sunucusu: taslak kök ve sonuç, imzalı `POST`'lar. e-Devlet: bildirge ve erken bitiş (ikisinde de önce e-Devlet), uygunluk listesi |
| Panelin sayfası (`admin-web`) | Yalnızca panelin yerel sunucusu |
| Oylama sunucusu | e-Devlet'in uygunluk listesi (kayıt kesiminden sonra) |
| Yönetim API'si | Geliştirmede ağ geçidinin `ohttp-keys`'i |
| `devtool` (sahte seçimler) | Seçmenlerin ve yönetimin uçları |
| `verifier-cli`, `verifier-web` | Hiçbir servis: yalnızca bir Arweave ağ geçidi ve bir Ethereum düğümü |

Doğrulama işçisi, birleştirici ve `arweave-writer` HTTP uç noktası sunmaz (metrikler dışında); işlerini Postgres kuyruğundan alır
([`database.md`](database.md), "jobs"). e-Devlet'in `counts` ucunu ürün kodunda çağıran yoktur; denetim içindir.

## 11. Portlar

Varsayılanlar `.env.example`'dandır. Servislerin dinlediği adres `*_BIND` ayarlarıyla seçilir; geri döngü dışında bir adres TLS sertifikası ister.
Metrik, panel, demo, kurulum ve geliştirme araçlarının portları yalnızca bu bilgisayardan erişilebilir.

| Program | Ayar | Varsayılan |
|---|---|---|
| Oylama sunucusu | `VOTING_SERVER_PORT` | 8080 |
| e-Devlet, kimlikli | `EDEVLET_MOCK_PORT` | 8081 |
| Aktarıcı | `RELAY_PORT` | 8082 |
| Yönetim API'si | `ADMIN_API_PORT` | 8083 |
| e-Devlet, kimliksiz | `EDEVLET_ANON_PORT` | 8084 |
| OHTTP ağ geçidi | `OHTTP_GATEWAY_PORT` | 8085 |
| Seçmen uygulaması | `VOTER_WEB_PORT` | 3000 |
| Yönetim paneli | `ADMIN_PANEL_URL` | 3001 |
| Doğrulayıcı sayfası | `VERIFIER_WEB_PORT` | 3002 |
| Grafana | `GRAFANA_PORT` | 3003 |
| Sahte oylama sayfası | `--port` | 3004 |
| Kurulum sayfası | `SETUP_UI_PORT` | 8790 |
| PostgreSQL | `POSTGRES_PORT` | 5432 |
| Anvil (yerel Ethereum) | `ANVIL_PORT` | 8545 |
| ArLocal (yerel Arweave) | `ARLOCAL_PORT` | 1984 |
| Prometheus | `PROMETHEUS_PORT` | 9090 |
| Metrikler: e-Devlet | `EDEVLET_METRICS_PORT` | 9101 |
| Metrikler: oylama sunucusu | `VOTING_SERVER_METRICS_PORT` | 9102 |
| Metrikler: doğrulama işçisi | `VERIFIER_WORKER_METRICS_PORT` | 9103 |
| Metrikler: ağ geçidi | `OHTTP_GATEWAY_METRICS_PORT` | 9104 |
| Metrikler: aktarıcı | `RELAY_METRICS_PORT` | 9105 |
| Metrikler: birleştirici | `AGGREGATOR_METRICS_PORT` | 9106 |
| Metrikler: `arweave-writer` | `ARWEAVE_WRITER_METRICS_PORT` | 9107 |
| Metrikler: yönetim API'si | `ADMIN_API_METRICS_PORT` | 9108 |

`.env.example`'daki `ADMIN_WEB_PORT` ayarını hiçbir program okumaz; panelin portu `ADMIN_PANEL_URL`'dedir. Uçtan uca testler ve `make demo`
ayarlarını `.env.e2e`'den alır; orada verilen her port buradaki varsayılandan farklıdır (`scripts/test/env-files.test.mjs`).
