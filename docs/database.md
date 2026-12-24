# Veritabanı şeması

Kaynak göç dosyalarıdır (migrations); çelişki olursa onlar geçerlidir. Tablo ve sütun adlarıyla diyagramlardaki alanlar ve yabancı anahtarlar
göçlerle karşılaştırılır (`scripts/test/api-docs.test.mjs`); açıklamalar bu testin dışındadır.

| Göç | [`voting/`](../crates/db/migrations/voting/) | [`edevlet/`](../crates/db/migrations/edevlet/) |
|---|---|---|
| 0001 | temel şema | temel şema |
| 0002 | oylama sunucusu: takvim, oylama ağacı, karar bildirimi | oturumlar kaldırıldı, `elections` |
| 0003 | Arweave yayını ve sonuç; `groups` kaldırıldı | hazırlığın erken bitişi |
| 0004 | aday resimleri | BabyBear⁸ |
| 0005 | hazırlığın erken bitişi | |
| 0006 | yönetim: giriş bağlantıları, taslaklar | |
| 0007 | ara katman ispatları | |
| 0008 | BabyBear⁸ | |
| 0009 | harcamalar | |
| 0010 | Sepolia harcama sınırı | |
| 0011 | canlı izlemenin notları | |

## Genel yapı

| Veritabanı | Rol | Kullanan | Kimlik bilgisi |
|---|---|---|---|
| `voting` | `voting` | oylama sunucusu, doğrulama işçisi, birleştirici, admin API, arweave-writer | yok |
| `edevlet` | `edevlet` | e-Devlet mock | kimlik ↔ K bağlantısı (yalnızca burada) |

- Tek PostgreSQL sunucusu, yalnızca `127.0.0.1`. `voting` rolü `edevlet` veritabanına bağlanamaz
  (`crates/db/tests/access.rs`).
- **Gizlilik:** zaman damgası yalnızca yönetim tablolarında (`audit_log`, `admin_login_links`, `admin_sessions`,
  `election_drafts`, `wallets`) ve canlı izlemenin notlarında (`progress`: sabit sözcükler ve toplamlar); hiçbiri bir seçmenin yaptığını söylemez.
  `voting`'in hiçbir tablosunda IP, user-agent ya da kimlik sütunu yok. Oylar zamana göre değil sıra
  numarasına (`seq`) göre sıralanır.
- **Kodlamalar:** oylama_id 28 bayt; imzalı nesneler kanonik postcard `bytea`. C_e, N_e, ağaç yaprakları ve fiş taahhüdü
  BabyBear⁴ oylamasında 32, BabyBear⁸ oylamasında 60 bayttır (aşağıda "32/60"). SHA-256 özetleri her zaman 32 bayttır.
- **Durum alanları** `text + CHECK`. Değerler `crates/api` enum adlarıyla aynıdır; bir birim test bunu
  denetler.
- **Şema (schema):** servisler `VOTING_DB_SCHEMA` / `EDEVLET_DB_SCHEMA` şemasında çalışır (varsayılan
  `public`). Uçtan uca test (`make e2e`, `.env.e2e`) kendi `e2e` şemasını kullanır ve yalnızca onu
  sıfırlar (`zkv-db reset-schema`); testler `zkv_test_<pid>_<n>` şemalarında çalışır.

## `voting` veritabanı

Diyagram anahtarları ve ilişkileri gösterir (PK: birincil, FK: yabancı, UK: benzersiz anahtar); bütün sütunlar aşağıdaki tablolardadır.

```mermaid
erDiagram
    elections ||--o{ candidates : "adaylar"
    elections ||--o{ commitments : "taahhütler (C_e)"
    elections ||--o{ ballots : "oylar (N_e)"
    elections ||--o| voting_trees : "dondurulan oylama ağacı"
    elections ||--o{ arweave_items : "Arweave öğeleri"
    elections ||--o| results : "sonuç"
    elections ||--o{ poll_responses : "anket"
    elections ||--o{ chain_transactions : "Ethereum işlemleri"
    elections ||--o| spending_limits : "Sepolia sınırı"
    elections ||--o{ progress : "canlı izleme notları"
    election_drafts ||--o{ election_draft_images : "taslağın resimleri"

    elections {
        bytea election_id PK
        text phase
        bytea manifest
    }
    candidates {
        bytea election_id PK, FK
        integer idx PK
    }
    commitments {
        bigint id PK
        bytea election_id FK
        bytea commitment
        text state
    }
    ballots {
        bigint seq PK
        bytea election_id FK
        bytea nullifier
        integer vote
        text state
    }
    voting_trees {
        bytea election_id PK, FK
    }
    arweave_items {
        bigint id PK
        bytea election_id FK
        text kind
    }
    results {
        bytea election_id PK, FK
    }
    poll_responses {
        bytea election_id PK, FK
        bytea nullifier PK
    }
    chain_transactions {
        bigint id PK
        bytea election_id FK
        bytea tx_hash UK
    }
    spending_limits {
        bytea election_id PK, FK
    }
    progress {
        bigint id PK
        bytea election_id FK
        text step
        text event
    }
    election_drafts {
        bytea election_id PK
    }
    election_draft_images {
        bytea election_id PK, FK
        integer number PK
    }
    jobs {
        bigint id PK
        text kind
        jsonb payload
    }
    admin_login_links {
        bytea token_hash PK
    }
    admin_sessions {
        bytea token_hash PK
    }
    audit_log {
        bigint id PK
        bytea election_id
    }
    wallets {
        text role PK
        text chain PK
        text profile PK
    }
```

`jobs`, `admin_login_links`, `admin_sessions`, `audit_log` ve `wallets`'ın yabancı anahtarı yoktur. `jobs` satırları `payload` ile, `audit_log` ve
`election_drafts` aynı `election_id` ile oylamaya bağlanır; taslak yayımlanmadan `elections`'ta satırı olmaz.

### elections
| Alan | Tür | Not |
|---|---|---|
| `election_id` | bytea (28) | birincil anahtar |
| `manifest` | bytea | admin imzalı bildirge; yayından sonra değişmez |
| `phase` | text | `registration` → `preparation` → `voting` → `counting` → `final` |
| `eligibility_root` | bytea? | e-Devlet imzalı uygunluk kökü (kayıt kesiminden sonra) |
| `eligibility_leaves` | bytea? | uygunluk yaprakları, 32/60'ar bayt, sıralı, dolgusuz; kökle birlikte yazılır |
| `voting_root` | bytea? | admin imzalı oylama kökü (ağaç dondurulunca) |
| `registration_cutoff`, `preparation_start`, `preparation_end`, `voting_start`, `voting_end` | bigint | bildirgenin açık takvimi (Unix saniye; göç 0002); seçmen eylemi zamanı değil |
| `preparation_end_signed` | bytea? | yönetimin imzaladığı erken bitiş (`PreparationEnd`); varsa taahhüt alımı ve dondurma ona göredir (göç 0005) |
| `arweave_profile`, `arweave_publisher` | text? | bildirgedeki Arweave profili ve yayıncının Solana adresi (göç 0003); arweave-writer başka profille ya da başka anahtarla yüklemez |

### voting_trees
| Alan | Tür | Not |
|---|---|---|
| `election_id` | bytea | birincil anahtar |
| `draft` | bytea | admin'in imzalayacağı imzasız kök (kanonik `VotingRoot`) |
| `leaves` | bytea | kabul edilen C_e'ler, ağaç sırasıyla, 32/60'ar bayt, dolgusuz |

Hazırlık bitip bekleyen taahhüt kalmayınca bir kez yazılır, değişmez (göç 0002).

### candidates
| Alan | Tür | Not |
|---|---|---|
| `election_id`, `idx` | bytea, int 0–254 | birincil anahtar; `idx` oy değeridir |
| `number` | int > 0 | pusuladaki numara |
| `name`, `description` | text | |
| `image` | bytea? (en çok 100.000) | adayın resmi (JPEG ya da PNG); özeti imzalı bildirgede, Arweave'e gitmez (göç 0004) |

### commitments
| Alan | Tür | Not |
|---|---|---|
| `id` | bigint | otomatik |
| `election_id` | bytea | |
| `commitment` | bytea (32/60) | C_e |
| `permit` | bytea | e-Devlet imzalı izin (oylama_id, C_e) |
| `proof` | bytea? | 1. ispat; yayımlanmaz, yalnızca denetim kurumu görür |
| `state` | text | `pending` / `accepted` / `rejected` |
| `reject_reason` | text? | yalnızca `rejected` iken: `bad_permit`, `invalid_proof`, `wrong_root`, `duplicate`, `malformed` |

**Tekillik:** `(election_id, commitment) WHERE state = 'accepted'`. Bir C_e bir kez kabul edilir.
Tekrarlar ve geçersizler `pending`/`rejected` olarak yanında durabilir.

### ballots
| Alan | Tür | Not |
|---|---|---|
| `seq` | bigint | sıra numarası; zaman yerine kullanılır, sistem dışına verilmez |
| `election_id` | bytea | |
| `nullifier` | bytea (32/60) | N_e |
| `vote` | int 0–255 | bildirgedeki seçenek sırası |
| `proof` | bytea? | 2. ispat; reddedilenlerinki kapanışta silinir |
| `state` | text | `pending` → `verified` → `stored` → `grouped` → `final`, ya da `rejected` |
| `reject_reason` | text? | `invalid_proof`, `wrong_root`, `wrong_election`, `invalid_vote`, `duplicate`, `election_closed`, `malformed` |
| `receipt` | bytea? | sunucu imzalı fiş; yalnızca sayılan oyda |
| `proof_valid` | bool? | ispat doğrulandı mı (`NULL`: henüz değil); karar zinciri bunu okur (göç 0002) |

**Tekillik:** `(election_id, nullifier) WHERE state NOT IN ('pending','rejected')`. Bir N_e en fazla
bir kez sayılır. Geçersiz bir oy N_e'yi tüketmez. Sayılan oyun ispatı geçerli ve fişi vardır (CHECK).

**Karar bildirimi:** bir taahhüt ya da oy `pending`'den çıkınca `NOTIFY zkv_decided_<şema>`
(`commitments:<id>` / `ballots:<seq>`) gönderilir; oylama sunucusu bekleyen isteği böyle uyandırır.

### arweave_items
| Alan | Tür | Not |
|---|---|---|
| `id` | bigint | yükleme işinin başvurduğu satır (`arweave_upload {"item": id}`) |
| `election_id` | bytea | |
| `kind` | text | `manifest`, `eligibility-tree`, `preparation-end` (göç 0005), `voting-tree`, `ballot-proof`, `ballot-list`, `layer-proof` (göç 0007), `aggregate-proof` |
| `proof_id` | bytea (32/60)? | yalnızca `ballot-proof`'ta: N_e (`Proof-Id` etiketi) |
| `layer` | text? | yalnızca `layer-proof`'ta: ispatın birleştirmedeki yeri, `kat-sıra` (`Layer` etiketi; göç 0007) |
| `payload` | bytea? | kanonik baytlar; yüklendikten sonra boşaltılabilir |
| `sha256` | bytea (32) | `payload`'un özeti; yüklemeden sonra da kalır |
| `index_id`, `chunk_ids` | text?, text[]? | yüklenen index ve parça veri öğelerinin kimlikleri; birlikte yazılır |
| `uploaded_bytes`, `credits_winc` | bigint?, numeric? | yüklenen bayt ve harcanan Turbo kredisi (winc); birlikte yazılır, göç 0009'dan önce yüklenenlerde boş |

**Tekillik:** `(election_id, kind, proof_id, layer) NULLS NOT DISTINCT`: oylama başına bir bildirge, ağaç, liste
ve birleşik ispat; N_e başına bir oy ispatı; yer başına bir ara katman ispatı. Oy ispatları kapanışta N_e sırasıyla eklenir; ne satır
numarası ne yükleme sırası oy verme sırasını izler. Baytları Rust (oylama sunucusu, birleştirici) yazar;
arweave-writer yalnızca böler, imzalar, yükler ve kimlikleri kaydeder. Biçim: `crates/api/src/publication.rs`.

Birleştirme tek bir `aggregate` işidir; grup ve birleştirme ispatları oylamanın sonuç klasörüne yazılır.

### results
| Alan | Tür | Not |
|---|---|---|
| `election_id` | bytea | birincil anahtar |
| `tally` | int[] | seçenek başına oy (boş oy sonda) |
| `eligible`, `commitments`, `valid_ballots` | int | sayılar |
| `receipt_commitment` | bytea (32/60) | bütün fiş yapraklarının taahhüdü |
| `aggregate_proof` | bytea? | kullanılmıyor: hiçbir program yazmaz ya da okumaz |
| `signed_result` | bytea? | admin imzalı sonuç |
| `chain_done` | bool | `chain_write` işi paketi Ethereum'a yazınca `true` (göç 0003) |

Birleştirici imzasız sonucu yazar; admin imzası `POST /v1/elections/{id}/result` ile gelir; zincire yazım ve
bütün Arweave öğeleri bitince oylama `final` olur.

### poll_responses
| Alan | Tür | Not |
|---|---|---|
| `election_id`, `nullifier` | bytea, bytea (32/60) | birincil anahtar: N_e başına bir yanıt |
| `answer` | text | `confirm` / `dispute` |

Yalnızca anket ispatı doğrulanmış, sayılmış N_e'lerin ilk yanıtı yazılır; ispat, IP ve zaman saklanmaz
(karar kaydı, "Anket — teknik").

### jobs (iş kuyruğu)
| Alan | Tür | Not |
|---|---|---|
| `id` | bigint | |
| `kind` | text | `verify_commitment`, `verify_ballot`, `arweave_upload`, `aggregate`, `chain_write` (göç 0003) |
| `payload` | jsonb | yalnızca satır referansı, ör. `{"seq": 42}` |
| `attempts` | int | başarısız deneme sayısı |
| `failed` | bool | 5 denemeden sonra `true`; panelde görünür. Harcama sınırında duran `chain_write` hemen `true` olur (`last_error` = `spending_limit`) |
| `last_error` | text? | sabit küçük harfli hata türü (veri içermez) |

İş `FOR UPDATE SKIP LOCKED` ile alınır. Bitince silinir. Ekleme ve yeniden denemede
`NOTIFY zkv_jobs_<şema>` gönderilir. Ayrıntı: [`crates/db/src/queue.rs`](../crates/db/src/queue.rs).
arweave-writer (Node) aynı adımları izler: `services/arweave-writer/src/queue.mjs`.

### chain_transactions
Oylamanın Ethereum işlemleri ve maliyetleri (göç 0009).

| Alan | Tür | Not |
|---|---|---|
| `id` | bigint | |
| `election_id` | bytea | |
| `profile` | text | `anvil`, `sepolia`, `mainnet` |
| `kind` | text | işlemin türü, ör. `register`, `sstore2_write`, `nullifiers_record` |
| `tx_hash` | bytea (32), benzersiz | |
| `gas_used` | bigint | |
| `gas_price_wei` | numeric | etkin gas fiyatı |
| `fee_wei` | numeric | `gas_used × gas_price_wei` (CHECK) |

### spending_limits
Oylamanın Sepolia'da harcayabileceği toplam (göç 0010). Satır, yazım Sepolia'ya ulaşınca oluşur. Zaman yoktur; onayın zamanı
`audit_log`'dadır.

| Alan | Tür | Not |
|---|---|---|
| `election_id` | bytea | birincil anahtar |
| `limit_wei` | numeric | izin verilen toplam |
| `needed_wei` | numeric? | yalnızca yazım sınırda beklerken: kalan yazımların tahmini |

### progress
Panelin canlı izlemesi için servislerin notları (göç 0011). Kapanıştan sonraki işlerin ve Arweave yüklemelerinin nerede olduğunu söyler. Hiçbir servis
bu tabloyu okuyup karar vermez; yazılamayan not bir şeyi değiştirmez. Zaman tutar, bu yüzden yalnızca sabit sözcük ve toplam içerir.

| Alan | Tür | Not |
|---|---|---|
| `id` | bigint | birincil anahtar; sıra |
| `election_id` | bytea | |
| `at` | timestamptz | |
| `step` | text | `arweave`, `count` (sayım) ya da `ethereum` |
| `event` | text | ne olduğu: 15 sabit sözcükten biri ([`crates/db/src/progress.rs`](../crates/db/src/progress.rs)) |
| `item` | text? | yalnızca yüklemelerde: öğenin türü |
| `done`, `total` | int? | "n / toplam"; ikisi birlikte dolu ya da boş |

### Yönetim tabloları

Seçmenle ilgisizdir (göç 0001 ve 0006). Belirteçlerin (token) kendisi saklanmaz, yalnızca SHA-256'ları.

### admin_login_links
| Alan | Tür | Not |
|---|---|---|
| `token_hash` | bytea (32) | birincil anahtar; girişle verilen tek kullanımlık belirtecin özeti |
| `admin_key` | bytea (32) | yönetimin açık anahtarının SHA-256'sı |
| `expires_at` | timestamptz | |

Oturum açılınca satır silinir.

### admin_sessions
| Alan | Tür | Not |
|---|---|---|
| `token_hash` | bytea (32) | birincil anahtar |
| `admin_key` | bytea (32) | yönetimin açık anahtarının SHA-256'sı |
| `created_at`, `expires_at` | timestamptz | |
| `last_used_at` | timestamptz | boşta kalma süresi için |

### election_drafts
| Alan | Tür | Not |
|---|---|---|
| `election_id` | bytea (28) | birincil anahtar |
| `manifest` | bytea | henüz imzalanmamış bildirge (kanonik baytlar) |
| `created_by` | bytea (32) | yönetimin açık anahtarının SHA-256'sı |
| `created_at` | timestamptz | |

Yayımlanınca `elections`'ta aynı kimlikli satır olur.

### election_draft_images
| Alan | Tür | Not |
|---|---|---|
| `election_id`, `number` | bytea, int > 0 | birincil anahtar; `number` adayın numarası |
| `image` | bytea (en çok 100.000) | JPEG ya da PNG |

Taslak silinince resimleri de silinir (`ON DELETE CASCADE`).

### audit_log
| Alan | Tür | Not |
|---|---|---|
| `id` | bigint | |
| `at` | timestamptz | |
| `actor` | bytea (32)? | yönetim anahtarının özeti; sistemin yaptığı işte boş |
| `action` | text | 13 sabit sözcükten biri ([`crates/db/src/audit.rs`](../crates/db/src/audit.rs)) |
| `election_id` | bytea (28)? | |
| `detail` | jsonb | |

İmzalar ve evre geçişleri, kaydettikleri değişiklikle aynı veritabanı işleminde yazılır.

### wallets
| Alan | Tür | Not |
|---|---|---|
| `role`, `chain`, `profile` | text | birincil anahtar: kim, hangi zincir (`ethereum`, `solana`, `arweave`), hangi ağ |
| `address` | text | açık adres |
| `balance`, `credit` | numeric? | en küçük birimle bakiye ve Turbo kredisi |
| `updated_at` | timestamptz | |

Yalnızca açık bilgi; hiçbir anahtar tutulmaz.

## `edevlet` veritabanı

```mermaid
erDiagram
    credentials ||--o{ registrations : "K kayıtları"
    elections ||--o| eligibility_trees : "kesimde kurulan ağaç"
    eligibility_trees ||--o{ approvals : "verilen izinler"

    credentials {
        text identity PK
        text password_hash
        date birth_date
        smallint province
    }
    registrations {
        bigint id PK
        text identity FK
        bytea registration_key UK
        bytea registration_key_wide UK
        boolean revoked
    }
    elections {
        bytea election_id PK
        bytea signed_manifest
    }
    eligibility_trees {
        bytea election_id PK, FK
        bytea signed_root
        bytea leaves
    }
    approvals {
        bytea election_id PK, FK
        bytea commitment PK
        bytea permit
    }
```

`registrations` ile `eligibility_trees` arasında yabancı anahtar yok. Ağaç, kesim anında kayıtlardan
hesaplanır.

### credentials
| Alan | Tür | Not |
|---|---|---|
| `identity` | text | birincil anahtar; yalnızca `TEST-…` (gerçek kimlik numarası saklanamaz) |
| `password_hash` | text | yalnızca Argon2id PHC dizesi |
| `birth_date`, `province` | date, 1–81 | sahte; uygunluğu belirler |

### registrations
| Alan | Tür | Not |
|---|---|---|
| `id` | bigint | |
| `identity` | text | → credentials |
| `registration_key` | bytea (32), benzersiz | BabyBear⁴ profilinin K'si; bir K asla iki kez kaydedilemez |
| `registration_key_wide` | bytea (60)?, benzersiz | BabyBear⁸ profilinin K'si (göç 0004); aynı sırdan türer, ikisi birlikte kaydedilir. Göçten önceki kayıtta boştur, o kayıt BabyBear⁸ oylamasının ağacına girmez |
| `revoked` | bool | yeni K kaydedilince eskisi iptal edilir |

**Tekillik:** kimlik başına tek etkin K (`WHERE NOT revoked`).

### eligibility_trees
| Alan | Tür | Not |
|---|---|---|
| `election_id` | bytea (28) | birincil anahtar |
| `signed_root` | bytea | e-Devlet imzalı kök (kök, oylama_id, yaprak sayısı, derinlik) |
| `leaf_count`, `tree_depth` | int, 1–16 | `leaf_count ≤ 2^tree_depth` |
| `leaves` | bytea | sıralı H(K, oylama_id) yaprakları, 32/60 bayt × `leaf_count` |

### approvals
| Alan | Tür | Not |
|---|---|---|
| `election_id`, `commitment` | bytea, bytea (32/60) | birincil anahtar |
| `permit` | bytea | imzalı izin; aynı C_e'ye aynı imza döner |

Kimlik, IP ve zaman yok: e-Devlet hangi C_e'yi onayladığını bilir, kime ait olduğunu bilmez.

### elections
| Alan | Tür | Not |
|---|---|---|
| `election_id` | bytea (28) | birincil anahtar |
| `signed_manifest` | bytea | admin imzalı bildirge, alındığı gibi |
| `registration_cutoff` | bigint | bildirgedeki kayıt kesim zamanı (Unix saniyesi); kesim görevi için |
| `preparation_end` | bytea? | yönetimin imzaladığı erken bitiş; varsa izin vermeyi o an keser (göç 0003) |
| `eligible_counts` | jsonb? | kesimde il ve yaş bandına göre uygun seçmen sayıları |

Oturum tablosu yok: kayıt oturumsuzdur, her istek kimlik ve parolayı birlikte taşır (karar kaydı, "Faz 4").
