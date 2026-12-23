# Güvenlik düzeyleri ve standartlar

Her bileşenin kaç bitlik güvenlik verdiği ve hangi standarda uyduğu. Tehditler ve bilinen sınırlar: [`SECURITY.md`](SECURITY.md). İki
ispat profilinin farkı: [`proof-profiles.md`](proof-profiles.md).

## Bit değerleri

Hedef: her bileşen en az 128 bit klasik güvenlik (NIST kategori 1'e denk hedef). İspatlarda kuantum sütunu sağlamlık
bitlerinin yarısıdır: kuantum rastgele kâhin modelinde (QROM) Fiat–Shamir ile derlenen STARK'lar için kanıtlanmış en kötü durum
(Chiesa–Manohar–Spooner, 2019); Grover iyi paralelleşmediği için pratikte karamsardır. Ayrıntı ve kaynaklar:
[`decisions.md`](decisions.md) (Faz 1, Faz 11b).

| Bileşen | Klasik | Kuantum | BabyBear⁸ profili | Not |
|---|---|---|---|---|
| Poseidon2 özeti (8 BabyBear elemanı), ön görüntü | ~247 | ~124 | Genişlik-32 Poseidon2, 15 eleman: genel ~463; cebirsel analiz 128 | |
| Poseidon2 özeti, çakışma | ~123,6 | ~123,6 | ~231,8 genel; cebirsel analiz 128 | Doğum günü sınırı, NIST görüşü (256 bit hash çakışması = kat. 2); BHT ~82 yalnızca kuramsal alt sınır |
| oylama_id (7 rastgele eleman) | ~216 | — | Aynı | Gizli değil; tekrar olasılığı ihmal edilebilir |
| Seçmen sırrı s (32 bayt) | 256 | 128 | Aynı (aynı s, aynı 24 kelime) | Alan elemanlarına RFC 9380 hash_to_field ile |
| ML-DSA-65 | kat. 3 | kat. 3 | Aynı | FIPS 204 |
| AES-256-GCM | 256 | 128 | Aynı | kat. 5 |
| SHA-256 | 128 çakışma, 256 ön görüntü | 128 | Aynı; ayrıca STARK'ın iç katmanı (Merkle, Fiat–Shamir) | kat. 2 |
| Oturum belirteci (256 bit) | 256 | 128 | Aynı | |
| Argon2id | parolaya bağlı | parolaya bağlı | Aynı | OWASP alt sınırı m=19 MiB, t=2, p=1 |
| Oy ve izin ispatı (STARK) | **101,5 tahmini** | 50,7 (yarılanmış) | **129,8 kanıtlanabilir**, ~65 yarılanmış; 224,5 tahmini (ikincil), ~112 yarılanmış. 76 sorgu, tuz 5 eleman | **Bilinen sınır.** Mevcut profil (BabyBear⁴); 72,9 kanıtlanabilir. 128 bitlik BabyBear⁵ ispatları sabitlenmiş Plonky3-recursion ile birleştirilemedi (Faz 2 denemesi) |
| Birleştirme ispatı (STARK) | **90,2 tahmini** | 45,1 (yarılanmış) | Yok: her oy ispatı tek tek doğrulanır (tam yeniden sayım) | **Bilinen sınır**, yalnızca birleşik ispatı doğrulayan için. 32'lik grup ispatı; birleştirme 93,2; 74,0 kanıtlanabilir. Arweave'deki oy ispatlarından tam yeniden sayım birleştirme ispatına güvenmez, oy ispatının sınırına (101,5) dayanır |

İspatların genel düzeyi, taahhüt hash'inin çakışma sınırıyla (~123,6 bit) sınırlıdır. BabyBear⁸ profilinde genel düzey 128 bittir:
`min(129,8 kanıtlanabilir, 128)`; tavan, iç katmandaki SHA-256'nın çakışma direncidir.

"Klasik" ve "Kuantum" sütunları varsayılan profilin (BabyBear⁴ + birleştirme) değerleridir: oyları Ethereum'a yazılabilecek tek bir ispatta birleştirmek
için seçildi ve bitleri bu yüzden düşüktür. İkinci profil (BabyBear⁸, tablodaki sütun) birleştirmesizdir ve 128 bit kanıtlanabilir
sağlamlığı hedefler (76 sorguyla 129,8); geniş hash'ler kullanır. Ethereum'a ispat yazmaz, yalnızca N_e kaydını ve ispatsız imzalı sonucu
yazar, çünkü bütün oy ispatlarını zincire yazmak ~650 kat pahalıdır. Bir BabyBear⁸ oy ispatı ~403 KB'tır (varsayılan profilde ~121 KB);
1.024 oyun yeniden sayımı ~414 MB indirir; yerelde ölçülen bağımsız yeniden sayım
(1.014 oy, ArLocal'dan) bütün denetimlerle 7,5 s sürdü ([`METRICS.md`](METRICS.md), "Faz 11b ölçümleri"). Ayrıntı: [`proof-profiles.md`](proof-profiles.md).

## Uyulan standartlar

"NIST uyumlu" yalnızca aşağıdaki NIST standartları için, adıyla söylenir ([`decisions.md`](decisions.md), "NIST uyumlu"
ifadesi). Bu, **algoritma uyumudur**; FIPS 140-3 modül doğrulaması (CMVP) değildir: aws-lc-rs FIPS kipi olmadan derlenir
(`aws-lc-sys`, `aws-lc-fips-sys` değil), sistemde FIPS kipinde doğrulanmış bir modül yoktur.

| Parça | Standart | Kütüphane | Nerede |
|---|---|---|---|
| ML-DSA-65 imzaları | **FIPS 204** (pure, boş bağlam; mesajın başında alan etiketi) | aws-lc-rs 1.19.0 (imza ve doğrulama); tarayıcıda libcrux-ml-dsa 0.0.13 (yalnızca doğrulama) | Bütün imzalı içerik. NIST ACVP-Server (keyGen, sigGen, sigVer) ve Wycheproof vektörleriyle sınanır |
| ML-KEM-768 | **FIPS 203**, yalnızca hibritin ML-KEM bileşeni | OHTTP'de hpke-rs 0.8.2 + libcrux; TLS'te rustls 0.23 + aws-lc-rs | OHTTP: X-Wing (ML-KEM-768 + X25519; varsayılan) ya da tek başına ML-KEM-768. TLS: X25519MLKEM768 |
| SHA-256 | **FIPS 180-4** | `sha2` 0.11.3 | Liste ve dosya özetleri, anahtar parmak izi, SHA-256(N_e) kaydı, BabyBear⁸ STARK'ının iç katmanı (`p3-sha256`, `sha2` üstünde) |
| AES-256-GCM | **FIPS 197 + SP 800-38D** | aws-lc-rs (dosya şifreleme), tarayıcıda WebCrypto, OHTTP'de libcrux | Anahtar ve sır dosyaları, cihaz kasası, OHTTP |
| HPKE, HKDF-SHA256 | RFC 9180, RFC 5869 (IETF) | hpke-rs 0.8.2 | OHTTP |
| Oblivious HTTP, Binary HTTP | RFC 9458, RFC 9292 (IETF) | kendi `crates/ohttp`'imiz, `bhttp` 0.8.0 | Seçmen istekleri |
| TLS 1.3 | RFC 8446 (IETF); yalnızca 1.3 | rustls 0.23, aws-lc-rs sağlayıcısı | Bütün servisler |
| Argon2id | RFC 9106 (IETF; NIST standardı değil) | `argon2` 0.6.0 | Paroladan anahtar |

**Standardı olmayanlar:** STARK (Plonky3), FRI, Poseidon2 ve BabyBear için NIST standardı yoktur. İspatlar için "NIST uyumlu" değil,
"NIST kategori 1'e denk hedef" denir. SHA3-256 (`sha3` 0.12, FIPS 202) kütüphanede vardır, ama protokolde kullanılmaz. Ethereum
adreslerinin Keccak-256'sı FIPS 202'nin SHA-3'ü değildir. Hibritlerin X25519 bileşeni klasiktir ve tek başına güvenilmez.

## English summary

Security levels: the target is at least 128 classical bits per component (a target comparable to NIST category 1). Poseidon2
digests give ~247-bit preimage and ~123.6-bit collision resistance (birthday bound, the NIST view);
ML-DSA-65 is category 3. STARK soundness depends on the parameter profile and is computed with Plonky3's
own calculator: the voter proofs use the current parameters (BabyBear⁴): **101.5 conjectured bits, a known limit**
(72.9 provable). BabyBear⁵ proofs would reach 128.4 bits, but the pinned Plonky3-recursion cannot aggregate
them (phase 2 trial). A verifier that checks only the aggregated proof relies on **90.2 conjectured bits** (a
group of 32; 74.0 provable); a full recount from the ballot proofs on Arweave relies on the ballot proofs'
101.5. Quantum figures for proofs halve the soundness bits, the proven worst case for Fiat–Shamir STARKs in the quantum
random oracle model (Chiesa–Manohar–Spooner 2019). These low figures are the price of aggregating every
ballot into one proof small enough for Ethereum; they can rise once Plonky3-recursion supports higher
extensions. The pinned Plonky3-recursion has an open upstream fix for its in-circuit verifier (PR #484); a full recount
(`verifier-cli election … --recount`) does not depend on it and is the recommended check. A second profile (BabyBear⁸,
wide hashes, 128 provable bits with 76 queries; overall 128 bits, capped by the SHA-256 inner layer) has no aggregation: it writes no proof to Ethereum, only the
nullifier record and the signed result, since writing every ballot proof there would cost ~650 times more.
Its proofs are ~403 KB (BabyBear⁴: ~121 KB) and faster to make (a ballot proof takes ~270 ms in Chromium against ~540 ms); a
local independent recount of 1,014 ballots (~411 MB) took 7.5 s.
See `proof-profiles.md`, `METRICS.md` and `decisions.md`; the threat model and the known limits are in
`SECURITY.md` (with an English summary).

Standards met (algorithm conformance, not FIPS 140-3 module validation: aws-lc-rs is built without its FIPS mode): ML-DSA-65
FIPS 204 (aws-lc-rs; libcrux-ml-dsa for verification in the browser; tested with NIST ACVP vectors), the ML-KEM-768 part of
X-Wing (OHTTP) and X25519MLKEM768 (TLS) FIPS 203, SHA-256 FIPS 180-4, AES-256-GCM FIPS 197 and SP 800-38D; IETF protocols
OHTTP RFC 9458, BHTTP RFC 9292, HPKE RFC 9180, TLS 1.3 RFC 8446, Argon2id RFC 9106. STARKs, FRI, Poseidon2 and BabyBear have
no NIST standard: for proofs the project states a target comparable to NIST category 1, never "NIST compliant".
