# Metrikler

Her metriğin tanımı, birimi ve gizlilik notu. Canlı metrikler (Prometheus) ve deney raporları Faz 12'de
eklenir; bu sayfa şimdilik çevrim dışı ölçümleri (Faz 2: ispatlar ve birleştirme; Faz 6: OHTTP aktarıcı)
içerir.

## Gizlilik kuralları

- Etiketlerde ve ölçüm dosyalarında `N_e`, `C_e`, K, oylama ağacı yaprağı, IP, user-agent, oturum belirteci
  yok.
- Seçmene ait zamanlama yok: tek tek isteklerin zamanı loglanmaz; yalnızca histogramlar ve sayaçlar.
- Gerçek seçmen cihazlarından ölçüm toplanmaz; istemci ölçümleri test cihazlarından gelir.
- Aşağıdaki ölçümler rastgele üretilen test seçmenleriyle alınır; hiçbir kişisel veri içermez.

## Faz 2 ölçümleri — tanımlar

| Metrik | Birim | Tanım | Nasıl ölçülür |
|---|---|---|---|
| İzin ispatı süresi (1. ispat) | ms, medyan | `prove_permit`: uygunluk ağacı yolundan `C_e` ispatı; tek iş parçacığı (yerel ve WASM) | `voter_metrics`, `crates/wasm/bench.mjs` |
| Oy ispatı süresi (2. ispat) | ms, medyan | `prove_ballot`: oylama ağacı yolu, `N_e`, oy | aynı |
| İspat doğrulama süresi | ms, medyan | `verify_permit` / `verify_ballot` (sunucudaki doğrulama işçisinin işi) | aynı |
| İspat boyutu | bayt | postcard ile kodlanmış ispat (hiding FRI, 38 sorgu) | aynı |
| WASM paket boyutu | bayt | `zk_pqc_voting_wasm_bg.wasm` (release); ayrıca `gzip -9` | `make wasm-pkg` |
| Grup ispatı süresi | s | bir grubun (en çok 32 oy) özyinelemeli ispatı: devre kurulumu + ispat | `aggregation_metrics` |
| Birleştirme süresi | s | iki grup ispatını birleştiren ispat (kurulum + ispat + doğrulama) | aynı |
| Grup / birleşik ispat boyutu | bayt | postcard ile kodlanmış toplama ispatı (hiding değil, 40 sorgu) | aynı |
| Toplayıcı tepe belleği | MiB | sürecin tepe RSS'i (`VmHWM`), bir grup aynı anda | aynı |
| Doğrulayıcı süresi | s | grup anahtarını devreden türetme + grup ispatları + birleştirme ağacı | aynı, `verifier-cli` |

Komutlar: `cargo run --release -p zk-pqc-voting-circuits --no-default-features --example voter_metrics`,
`cargo run --release -p zk-pqc-voting-circuits --example aggregation_metrics [oy] [grup derinliği]`.
WASM: `make wasm-test` sonra `node crates/wasm/bench.mjs`. AVX2 değerleri `RUSTFLAGS="-C target-cpu=x86-64-v3"` ile (CI'daki `e2e.yml` ile aynı).

## Faz 2 ölçümleri — değerler (2026-12-12)

Makine: Intel Core i7-1165G7 (4 çekirdek / 8 iş parçacığı), 30 GB RAM, Linux; Rust 1.100.1, Node 24.21.0.
Tek makine, tek süreç; 21 tekrarın medyanı (WASM: 11).

### Seçmen ispatları

| İspat | Ağaç derinliği | Seçenek | Genel x86-64 (ms) | AVX2 (ms) | WASM, Node (ms) | Doğrulama, AVX2 (ms) | Boyut (bayt) |
|---|---|---|---|---|---|---|---|
| İzin | 10 | – | 375 | 93 | – | 4,5 | 121 101 – 122 317 |
| İzin | 16 | – | 398 | 86 | – | 4,4 | 122 557 – 123 005 |
| Oy | 10 | 4 | 438 | 81 | – | 4,4 | 121 877 – 122 037 |
| Oy | 10 | 256 | 422 | 80 | – | 4,3 | 120 949 – 121 685 |
| İzin (WASM) | 3 | – | – | – | 431 | 6,3 (WASM) | 121 157 |
| Oy (WASM) | 3 | 4 | – | – | 418 | 6,4 (WASM) | 121 005 |

- İspat boyutu hiding tuzları nedeniyle her ispatta birkaç yüz bayt değişir; tablo gözlenen aralığı verir.
- Satır programının iz yüksekliği sabit (256 satır): ağaç derinliği ve seçenek sayısı süreyi belirgin
  değiştirmez. WASM ölçümü fikstürün küçük ağacıyla (derinlik 3) alındı; aynı nedenle derinlik 10'da da
  benzer olması beklenir, tarayıcıda Faz 9'da ölçülür.
- WASM paketi: 2 186 996 bayt, `gzip -9` ile 337 516 bayt (tek iş parçacığı, `simd128` yok).

### Birleştirme (AVX2; 64 oy, ağaç derinliği 10, 3 seçenek, 32'lik iki grup, birleştirilmiş)

| Ölçüm | Değer |
|---|---|
| Grup devresi ve anahtarı kurulumu (bir kez) | 15,3 s |
| Grup ispatı (32 oy) | 53,5 s ve 51,3 s |
| Birleştirme (kurulum 1,8 s + ispat 8,7 s + doğrulama 0,01 s) | 10,5 s |
| Toplayıcı toplamı | 131,0 s |
| Grup ispatı boyutu | 428 950 bayt |
| Birleşik ispat boyutu | 361 446 bayt |
| Toplayıcı tepe belleği (bir grup aynı anda) | 9 340 MiB |
| Doğrulayıcı: grup anahtarını devreden türetme | 13,0 s |
| Doğrulayıcı: iki grup ispatı ve zincir | 0,02 s |
| Doğrulayıcı: birleştirme anahtarlarını kurma ve ağacı doğrulama | 1,8 s |

- Tepe bellek kaynaktaki ölçümle uyumlu (32'lik grup, derinlik 10: 8,95 GB); `election.rs`'deki bütçe
  tablosu (`GROUP_RAM_GB`) bu değeri kullanır. Daha küçük gruplar bellek bütçesine göre seçilir.
- Doğrulayıcının süresinin çoğu grup anahtarını devreden kendisinin türetmesidir (toplayıcıya güvenmemek
  için); ispatları doğrulamak milisaniyeler sürer.
- Gerçek ağlarla uçtan uca deney raporları (kapanıştan sonuca toplam süre, maliyet) Faz 12 ve 14'te.

## Faz 6 ölçümleri — OHTTP aktarıcı, tek makine (2026-12-12)

Tek makineden otomatik mock oylamanın aktarıcı tarafındaki maliyeti (docs/decisions.md, "Faz 6"). Her
seçmen bir cihazın beş isteğini gönderir: izin, taahhüt, taahhüt durumu, oy, oy durumu. İspatlar ölçülen
boyutta yer tutuculardır (~122 KB, JSON içinde base64). İstekler dolgulanıp şifrelenir ve gerçek aktarıcı
ile ağ geçidinden geçer. Hedefler hemen yanıt veren saplamalardır: ölçülen yalnızca OHTTP yolunun
maliyetidir, ispat üretimi ve doğrulaması değil. Bütün seçmenler 127.0.0.1'den gelir; aktarıcının dev
muafiyeti (`RELAY_RATE_EXEMPT_ADDRS`) açıktır.

`cargo run --release -p zk-pqc-voting-relay-mock --example relay_load -- 1024 <eşzamanlılık>`; Intel Core
i7-1165G7 (4 çekirdek, 8 iş parçacığı), 32 GB RAM; aktarıcı, ağ geçidi, saplamalar ve cihazlar tek süreçte.

| Eşzamanlı seçmen | 1.024 seçmen, 5.120 istek | İstek/s | Hata | Tepe bellek (tüm süreç) |
|---|---|---|---|---|
| 1 | 14,4 s | 356 | 0 | 23 MiB |
| 16 | 4,6 s | 1.115 | 0 | 73 MiB |
| 64 | 3,9 s | 1.317 | 0 | 207 MiB |

- Tel üzerindeki boyutlar sabittir: istek 328.823 B (X-Wing), yanıt 16.432 B.
- Muafiyet olmadan (üretim ayarı: adres başına 20 anlık, dakikada 60) tek adresten 16 seçmenin 80
  isteğinden 19'u geçti, 61'i 429 aldı. Tek makinede mock oylama yalnızca dev muafiyetiyle çalışır.
- Sonuç: 1.024 seçmenlik bir oylamada OHTTP yolunun toplam maliyeti saniyeler düzeyindedir. Darboğaz
  cihaz başına ispat üretimi ve sunucudaki doğrulamadır (Faz 2 ölçümleri); gerçek ispatlarla mock oylama
  Faz 8'de devtool ile ölçülür.
- Küçük sürüm (64 seçmen, 8 eşzamanlı) `services/relay-mock/tests/relay.rs`'de her testte çalışır.
