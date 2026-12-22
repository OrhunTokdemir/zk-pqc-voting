# Veritabanı şeması

Kaynak: [`crates/db/migrations/voting/`](../crates/db/migrations/voting/) (0001 temel şema, 0002 oylama
sunucusu, 0003 Arweave yayını ve sonuç, 0004 aday resimleri, 0005 hazırlığın erken bitişi, 0006 yönetim),
[`crates/db/migrations/edevlet/`](../crates/db/migrations/edevlet/).
Bu belge özettir. Çelişki olursa göç dosyaları geçerlidir.

## Genel yapı

| Veritabanı | Rol | Kullanan | Kimlik bilgisi |
|---|---|---|---|
| `voting` | `voting` | oylama sunucusu, doğrulama işçisi, birleştirici, admin API, arweave-writer | yok |
| `edevlet` | `edevlet` | e-Devlet mock | kimlik ↔ K bağlantısı (yalnızca burada) |

- Tek PostgreSQL sunucusu, yalnızca `127.0.0.1`. `voting` rolü `edevlet` veritabanına bağlanamaz
  (`crates/db/tests/access.rs`).
- **Gizlilik:** zaman damgası yalnızca yönetim tablolarında (`audit_log`, `admin_login_links`, `admin_sessions`,
  `election_drafts`, `wallets`; seçmenle ilgisiz).
  Hiçbir tabloda IP, user-agent ya da kimlik sütunu yok (`voting`). Oylar zamana göre değil sıra
  numarasına (`seq`) göre sıralanır.
- **Kodlamalar:** oylama_id 28 bayt; özetler (C_e, N_e, K, kökler) 32 bayt; imzalı nesneler kanonik
  postcard `bytea`.
- **Durum alanları** `text + CHECK`. Değerler `crates/api` enum adlarıyla aynıdır; bir birim test bunu
  denetler.
- **Şema (schema):** servisler `VOTING_DB_SCHEMA` / `EDEVLET_DB_SCHEMA` şemasında çalışır (varsayılan
  `public`). Uçtan uca test (`make e2e`, `.env.e2e`) kendi `e2e` şemasını kullanır ve yalnızca onu
  sıfırlar (`zkv-db reset-schema`); testler `zkv_test_<pid>_<n>` şemalarında çalışır.

## `voting` veritabanı

```mermaid
erDiagram
    elections ||--o{ candidates : "adaylar"
    elections ||--o{ commitments : "taahhütler (C_e)"
    elections ||--o{ ballots : "oylar (N_e)"
    elections ||--o{ arweave_items : "Arweave'e yüklenen öğeler"
    elections ||--o| results : "sonuç"
    elections ||--o{ poll_responses : "anket"
    elections ||--o| voting_trees : "dondurulan oylama ağacı"
```

`jobs`, `admin_login_links`, `admin_sessions`, `election_drafts`, `audit_log` ve `wallets` bağımsız tablolardır.

### elections
| Alan | Tür | Not |
|---|---|---|
| `election_id` | bytea (28) | birincil anahtar |
| `manifest` | bytea | admin imzalı bildirge; yayından sonra değişmez |
| `phase` | text | `registration` → `preparation` → `voting` → `counting` → `final` |
| `eligibility_root` | bytea? | e-Devlet imzalı uygunluk kökü (kayıt kesiminden sonra) |
| `eligibility_leaves` | bytea? | uygunluk yaprakları, 32'şer bayt, sıralı, dolgusuz; kökle birlikte yazılır |
| `voting_root` | bytea? | admin imzalı oylama kökü (ağaç dondurulunca) |
| `registration_cutoff`, `preparation_start`, `preparation_end`, `voting_start`, `voting_end` | bigint | bildirgenin açık takvimi (Unix saniye; göç 0002); seçmen eylemi zamanı değil |
| `preparation_end_signed` | bytea? | yönetimin imzaladığı erken bitiş (`PreparationEnd`); varsa taahhüt alımı ve dondurma ona göredir (göç 0005) |
| `arweave_profile`, `arweave_publisher` | text? | bildirgedeki Arweave profili ve yayıncının Solana adresi (göç 0003); arweave-writer başka profille ya da başka anahtarla yüklemez |

### voting_trees
| Alan | Tür | Not |
|---|---|---|
| `election_id` | bytea | birincil anahtar |
| `draft` | bytea | admin'in imzalayacağı imzasız kök (kanonik `VotingRoot`) |
| `leaves` | bytea | kabul edilen C_e'ler, ağaç sırasıyla, 32'şer bayt, dolgusuz |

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
| `commitment` | bytea (32) | C_e |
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
| `nullifier` | bytea (32) | N_e |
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

### arweave_items (göç 0003)
| Alan | Tür | Not |
|---|---|---|
| `id` | bigint | yükleme işinin başvurduğu satır (`arweave_upload {"item": id}`) |
| `election_id` | bytea | |
| `kind` | text | `manifest`, `eligibility-tree`, `preparation-end` (göç 0005), `voting-tree`, `ballot-proof`, `ballot-list`, `layer-proof` (göç 0007), `aggregate-proof` |
| `proof_id` | bytea (32)? | yalnızca `ballot-proof`'ta: N_e (`Proof-Id` etiketi) |
| `layer` | text? | yalnızca `layer-proof`'ta: ispatın birleştirmedeki yeri, `kat-sıra` (`Layer` etiketi; göç 0007) |
| `payload` | bytea? | kanonik baytlar; yüklendikten sonra boşaltılabilir |
| `sha256` | bytea (32) | `payload`'un özeti; yüklemeden sonra da kalır |
| `index_id`, `chunk_ids` | text, text[]? | yüklenen index ve parça veri öğelerinin kimlikleri; birlikte yazılır |

**Tekillik:** `(election_id, kind, proof_id, layer) NULLS NOT DISTINCT`: oylama başına bir bildirge, ağaç, liste
ve birleşik ispat; N_e başına bir oy ispatı; yer başına bir ara katman ispatı. Oy ispatları kapanışta N_e sırasıyla eklenir; ne satır
numarası ne yükleme sırası oy verme sırasını izler. Baytları Rust (oylama sunucusu, birleştirici) yazar;
arweave-writer yalnızca böler, imzalar, yükler ve kimlikleri kaydeder. Biçim: `crates/api/src/publication.rs`.

Göç 0003 hiç kullanılmamış `groups` tablosunu kaldırdı: birleştirme tek bir `aggregate` işidir; grup ve
birleştirme ispatları oylamanın sonuç klasörüne yazılır.

### results
| Alan | Tür | Not |
|---|---|---|
| `election_id` | bytea | birincil anahtar |
| `tally` | int[] | seçenek başına oy (boş oy sonda) |
| `eligible`, `commitments`, `valid_ballots` | int | sayılar |
| `receipt_commitment` | bytea (32) | bütün fiş yapraklarının taahhüdü |
| `aggregate_proof`, `signed_result` | bytea? | birleşik ispat (hiç oy yoksa boş), admin imzalı sonuç |
| `chain_done` | bool | `chain_write` işi paketi Ethereum'a yazınca `true` (göç 0003) |

Birleştirici imzasız sonucu yazar; admin imzası `POST /v1/elections/{id}/result` ile gelir; zincire yazım ve
bütün Arweave öğeleri bitince oylama `final` olur.

### poll_responses
`(election_id, nullifier)` birincil anahtar, `answer` = `confirm` / `dispute`. N_e başına bir yanıt;
IP ve zaman yok. Yalnızca anket ispatı doğrulanmış, sayılmış N_e'lerin ilk yanıtı yazılır; ispat saklanmaz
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

### Harcamalar (göç 0009 ve 0010)
- `chain_transactions`: oylamanın Ethereum işlemleri: ağ, tür, gas, etkin gas fiyatı, ücret (wei).
- `spending_limits`: oylamanın Sepolia'da harcayabileceği toplam: `election_id`, `limit_wei`, `needed_wei?` (yalnızca yazım sınırda
  beklerken: kalan yazımların tahmini). Satır, yazım Sepolia'ya ulaşınca oluşur. Zaman yoktur; onayın zamanı `audit_log`'dadır.

### Yönetim tabloları (seçmenle ilgisiz; göç 0001 ve 0006)
- `admin_login_links`: CLI'ın girişiyle verilen tek kullanımlık belirteç: `token_hash` (SHA-256; belirteç
  saklanmaz), `admin_key`, `expires_at`. Oturum açılınca satır silinir.
- `admin_sessions`: `token_hash` (belirtecin SHA-256'sı; belirteç saklanmaz), `admin_key` (admin açık
  anahtarının SHA-256'sı), `created_at`, `expires_at`, `last_used_at` (boşta kalma süresi).
- `election_drafts`: panelde hazırlanan, henüz imzalanmamış bildirge: `election_id`, `manifest` (kanonik baytlar,
  imzasız), `created_by`, `created_at`; resimleri `election_draft_images`'ta. Yayımlanınca `elections`'ta aynı
  kimlikli satır olur.
- `audit_log`: `id`, `at`, `actor` (admin anahtar özeti ya da sistem için boş), `action` (13 sabit sözcükten biri,
  [`crates/db/src/audit.rs`](../crates/db/src/audit.rs)), `election_id?`, `detail` (jsonb). İmzalar ve evre geçişleri,
  kaydettikleri değişiklikle aynı veritabanı işleminde yazılır.
- `wallets`: `(role, chain, profile)` birincil anahtar, `address`, `balance`, `credit`, `updated_at`.
  Yalnızca açık bilgi; hiçbir anahtar tutulmaz.

## `edevlet` veritabanı

```mermaid
erDiagram
    credentials ||--o{ registrations : "K kayıtları"
    elections ||--o| eligibility_trees : "kesimde kurulan ağaç"
    eligibility_trees ||--o{ approvals : "verilen izinler"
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
| `registration_key` | bytea (32), benzersiz | K; bir K asla iki kez kaydedilemez |
| `revoked` | bool | yeni K kaydedilince eskisi iptal edilir |

**Tekillik:** kimlik başına tek etkin K (`WHERE NOT revoked`).

### eligibility_trees
| Alan | Tür | Not |
|---|---|---|
| `election_id` | bytea (28) | birincil anahtar |
| `signed_root` | bytea | e-Devlet imzalı kök (kök, oylama_id, yaprak sayısı, derinlik) |
| `leaf_count`, `tree_depth` | int, 1–16 | `leaf_count ≤ 2^tree_depth` |
| `leaves` | bytea | sıralı H(K, oylama_id) yaprakları, 32 bayt × `leaf_count` |

### approvals
| Alan | Tür | Not |
|---|---|---|
| `election_id`, `commitment` | bytea, bytea (32) | birincil anahtar |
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
