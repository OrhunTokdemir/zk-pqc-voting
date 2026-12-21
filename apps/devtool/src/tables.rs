// SPDX-License-Identifier: MIT OR Apache-2.0

//! The report's tables: the raw measurements as CSV files and `summary.md`, the summary for a person.
//!
//! Everything here is a function of the run folder's files ([`Inputs`]): the same files always give the
//! same bytes (no clock, no map with a random order, fixed number formats). The CSV files are for programs:
//! a dot as the decimal point, no grouping, exact integers for wei and winc. `summary.md` is for people: the
//! Turkish way (`1.234,5`), like docs/METRICS.md.

use std::fmt::Write as _;

use crate::charts::grouped;
use crate::report::Inputs;
use crate::spending::{self, Cost};
use crate::stats::{self, Stage};

/// The percentiles of every stage that has timings, from `timings.csv` (not from `summary.json`, which
/// has no p95 before phase 12).
pub fn stage_summaries(timings: &[(Stage, f64)]) -> Vec<(Stage, stats::Summary)> {
    Stage::ALL
        .into_iter()
        .filter_map(|stage| {
            let v: Vec<f64> = timings
                .iter()
                .filter(|t| t.0 == stage)
                .map(|t| t.1)
                .collect();
            stats::summarize(&v).map(|s| (stage, s))
        })
        .collect()
}

/// One CSV field: quoted when it holds a comma, a quote or a line break.
fn field(s: &str) -> String {
    if s.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s.to_owned()
    }
}

/// A CSV file from a header and rows.
fn csv(header: &[&str], rows: impl IntoIterator<Item = Vec<String>>) -> String {
    let mut out = header.join(",");
    out.push('\n');
    for row in rows {
        out.push_str(&row.iter().map(|f| field(f)).collect::<Vec<_>>().join(","));
        out.push('\n');
    }
    out
}

/// An integer amount of the smallest unit (wei: 18 places, winc: 12) as an exact decimal (`0.0015`).
pub fn exact(units: &str, places: u32) -> String {
    let Ok(x) = units.parse::<u128>() else {
        return String::new();
    };
    let scale = 10u128.pow(places);
    let frac = format!("{:0width$}", x % scale, width = places as usize);
    let frac = frac.trim_end_matches('0');
    if frac.is_empty() {
        (x / scale).to_string()
    } else {
        format!("{}.{frac}", x / scale)
    }
}

/// The CSV files, by name.
pub fn csv_files(i: &Inputs) -> Vec<(String, String)> {
    let s = &i.summary;
    let mut files = Vec::new();
    files.push((
        "stages.csv".to_owned(),
        csv(
            &[
                "stage", "count", "p50_ms", "p90_ms", "p95_ms", "p99_ms", "max_ms", "mean_ms",
            ],
            stage_summaries(&i.timings).into_iter().map(|(stage, x)| {
                vec![
                    stage.as_str().to_owned(),
                    x.count.to_string(),
                    format!("{:.3}", x.p50),
                    format!("{:.3}", x.p90),
                    format!("{:.3}", x.p95),
                    format!("{:.3}", x.p99),
                    format!("{:.3}", x.max),
                    format!("{:.3}", x.mean),
                ]
            }),
        ),
    ));
    files.push((
        "phases.csv".to_owned(),
        csv(
            &["phase", "start_s", "duration_s"],
            s.phases.iter().map(|p| {
                vec![
                    p.name.clone(),
                    format!("{:.3}", p.start_s),
                    format!("{:.3}", p.end_s - p.start_s),
                ]
            }),
        ),
    ));
    files.push((
        "tally.csv".to_owned(),
        csv(
            &["choice", "expected", "proven"],
            s.choices.iter().enumerate().map(|(n, c)| {
                let at = |v: &[u32]| v.get(n).map_or(String::new(), u32::to_string);
                vec![c.clone(), at(&s.expected_tally), at(&s.proven_tally)]
            }),
        ),
    ));
    files.push((
        "refusals.csv".to_owned(),
        csv(
            &["what", "code", "count"],
            s.commitment_refusals
                .iter()
                .map(|(k, v)| ("commitment", k, v))
                .chain(s.ballot_refusals.iter().map(|(k, v)| ("ballot", k, v)))
                .map(|(w, k, v)| vec![w.to_owned(), k.clone(), v.to_string()]),
        ),
    ));
    files.push((
        "injections.csv".to_owned(),
        csv(
            &["injection", "voters"],
            s.injections
                .iter()
                .map(|(k, v)| vec![k.clone(), v.to_string()]),
        ),
    ));
    files.push((
        "sizes.csv".to_owned(),
        csv(
            &["measure", "value"],
            s.sizes.iter().map(|(k, v)| vec![k.clone(), v.clone()]),
        ),
    ));
    if let Some(sp) = &i.spending {
        files.push((
            "transactions.csv".to_owned(),
            csv(
                &[
                    "n",
                    "kind",
                    "profile",
                    "gas_used",
                    "gas_price_wei",
                    "fee_wei",
                    "fee_eth",
                    "fee_usd",
                ],
                sp.transactions.iter().enumerate().map(|(n, t)| {
                    vec![
                        (n + 1).to_string(),
                        t.kind.clone(),
                        t.profile.clone(),
                        t.gas_used.to_string(),
                        t.gas_price_wei.clone(),
                        t.fee_wei.clone(),
                        exact(&t.fee_wei, 18),
                        format!("{:.6}", spending::eth(&t.fee_wei) * sp.rates.eth_usd),
                    ]
                }),
            ),
        ));
        files.push((
            "uploads.csv".to_owned(),
            csv(
                &[
                    "kind",
                    "items",
                    "uploaded",
                    "unrecorded",
                    "bytes",
                    "winc",
                    "credits",
                    "usd",
                ],
                sp.uploads.iter().map(|u| {
                    vec![
                        u.kind.clone(),
                        u.items.to_string(),
                        u.uploaded.to_string(),
                        u.unrecorded.to_string(),
                        u.bytes.clone(),
                        u.winc.clone(),
                        exact(&u.winc, 12),
                        format!("{:.6}", spending::credits(&u.winc) * sp.rates.credit_usd),
                    ]
                }),
            ),
        ));
        let c = sp.costs(s.ballots_counted);
        let row = |name: &str, c: &Cost| {
            vec![
                name.to_owned(),
                format!("{:.18}", c.eth),
                format!("{:.12}", c.credits),
                format!("{:.6}", c.usd_eth),
                format!("{:.6}", c.usd_credits),
                format!("{:.6}", c.usd()),
            ]
        };
        let mut rows = vec![row("total", &c.total)];
        if let Some(p) = &c.per_ballot {
            rows.push(row("per_counted_ballot", p));
        }
        files.push((
            "costs.csv".to_owned(),
            csv(
                &[
                    "measure",
                    "eth",
                    "turbo_credits",
                    "usd_eth",
                    "usd_credits",
                    "usd",
                ],
                rows,
            ),
        ));
        let r = &sp.rates;
        let source = |x| match x {
            zkv_api::admin::RateSource::Live => "live",
            zkv_api::admin::RateSource::Local => "local",
        };
        let read_at = r.read_at.map_or(String::new(), crate::runinfo::utc);
        files.push((
            "rates.csv".to_owned(),
            csv(
                &["unit", "usd", "source", "read_at_utc", "local_date"],
                [
                    vec![
                        "eth".to_owned(),
                        format!("{}", r.eth_usd),
                        source(r.eth_source).to_owned(),
                        read_at.clone(),
                        r.local_date.clone(),
                    ],
                    vec![
                        "turbo_credit".to_owned(),
                        format!("{}", r.credit_usd),
                        source(r.credit_source).to_owned(),
                        read_at,
                        r.local_date.clone(),
                    ],
                ],
            ),
        ));
    }
    files
}

/// `1.234,5` (summary.md's numbers).
fn md(x: f64, decimals: usize) -> String {
    grouped(x, decimals, '.')
}

/// About `digits` significant digits, at most 12 places (amounts from 10^-9 ETH to thousands of USD).
pub fn sig(x: f64, digits: i32) -> String {
    if x == 0.0 || !x.is_finite() {
        return "0".into();
    }
    let places = (digits - 1 - x.abs().log10().floor() as i32).clamp(0, 12) as usize;
    md(x, places)
}

/// A Markdown table cell: no pipe and no line break.
fn cell(s: &str) -> String {
    s.replace('|', "\\|").replace(['\n', '\r'], " ")
}

fn yes(b: bool) -> &'static str {
    if b { "var" } else { "yok" }
}

/// A size's Turkish name (the summary's key otherwise).
pub fn size_label(key: &str) -> &str {
    match key {
        "permit_proof" => "İzin ispatı (bayt)",
        "ballot_proof" => "Oy ispatı (bayt)",
        "final_proof" => "Son ispat, final.bin (bayt)",
        "aggregate_packet" => "Zincirdeki paket (bayt)",
        "arweave_items" => "Arweave mantıksal öğe sayısı",
        "arweave_bytes" => "Arweave öğe baytları",
        k => k,
    }
}

/// The result line (`result: VALID (7.6 s)`) of the independent verifier's full recount: the first run
/// after a command line with `--recount` (scripts/e2e prints each command), or else the first result.
pub fn verifier_result(text: &str) -> Option<&str> {
    fn result<'a>(mut lines: impl Iterator<Item = &'a str>) -> Option<&'a str> {
        lines
            .find_map(|l| l.strip_prefix("result: "))
            .map(str::trim)
    }
    let after = text
        .lines()
        .skip_while(|l| !(l.starts_with("e2e: verifier-cli") && l.contains("--recount")));
    result(after).or_else(|| result(text.lines()))
}

/// `summary.md`.
pub fn summary_md(i: &Inputs, files: &[String]) -> String {
    let s = &i.summary;
    let profile = if s.proof_profile.is_empty() {
        "BabyBear⁴"
    } else {
        &s.proof_profile
    };
    let mut m = String::new();
    let _ = writeln!(
        m,
        "# Deney raporu: {} sahte seçmen, {profile}, {} + {}\n",
        s.voters, s.eth, s.arweave
    );
    let mut line = Vec::new();
    if let Some(r) = &i.run {
        line.push(r.started_utc.clone());
        if let Some(c) = &r.git.commit {
            line.push(format!(
                "commit `{}`{}",
                &c[..c.len().min(12)],
                if r.git.dirty == Some(true) {
                    " (kaydedilmemiş değişiklikle)"
                } else {
                    ""
                }
            ));
        }
    }
    line.push(format!("oylama `{}`", s.election_id));
    let _ = writeln!(
        m,
        "{}\n\nTestler ve ölçümler sahte seçmenlerle yapılır; sistem gerçek seçmenler içindir.\n",
        line.join(" · ")
    );

    // The run: what run.json says.
    m.push_str("## Koşu\n\n| Alan | Değer |\n|---|---|\n");
    let mut row = |k: &str, v: String| {
        let _ = writeln!(m, "| {k} | {} |", cell(&v));
    };
    row("İspat profili", profile.to_owned());
    row("Ethereum / Arweave", format!("{} / {}", s.eth, s.arweave));
    row(
        "Seçmen / aday",
        format!("{} / {}", md(s.voters as f64, 0), s.candidates),
    );
    row(
        "Ağaç derinliği / grup boyutu",
        format!(
            "{} / {}",
            s.tree_depth,
            if s.group_size == 0 {
                "– (birleştirme yok)".to_owned()
            } else {
                s.group_size.to_string()
            }
        ),
    );
    row(
        "Gönderim",
        if s.direct {
            "doğrudan (aktarıcısız)".into()
        } else {
            "aktarıcı (OHTTP) üzerinden".into()
        },
    );
    row(
        "Aynı anda ispat / istek",
        format!(
            "{} / {}",
            s.machine.proof_concurrency, s.machine.requests_in_flight
        ),
    );
    if let Some(r) = &i.run {
        let shares: Vec<String> = r
            .injection_shares
            .iter()
            .filter(|(_, v)| **v > 0.0)
            .map(|(k, v)| format!("{k} %{}", md(v * 100.0, 1)))
            .collect();
        row(
            "Enjeksiyon payları",
            if shares.is_empty() {
                "yok".into()
            } else {
                shares.join(", ")
            },
        );
        let h = &r.hardware;
        row(
            "İşlemci",
            format!(
                "{}, {} mantıksal çekirdek ({} {})",
                h.cpu_model.as_deref().unwrap_or("bilinmiyor"),
                h.logical_cores,
                h.arch,
                h.os
            ),
        );
        row(
            "AVX2 / AVX-512 (işlemci)",
            format!("{} / {}", yes(h.cpu_avx2), yes(h.cpu_avx512f)),
        );
        row(
            "AVX2 / AVX-512 (derleme)",
            format!("{} / {}", yes(h.build_avx2), yes(h.build_avx512f)),
        );
        let gb = |x: Option<f64>| x.map_or("–".to_owned(), |g| md(g, 1));
        row(
            "Bellek (GB): toplam; koşuda en çok kullanılan (başta)",
            format!(
                "{}; {} ({})",
                gb(h.memory_gb),
                gb(r.memory.peak_used_gb),
                gb(r.memory.used_at_start_gb)
            ),
        );
        row(
            "Konteyner",
            if r.in_container {
                "evet (konteyner içinde)".into()
            } else {
                "hayır (makinede, Docker dışında)".into()
            },
        );
        row(
            "Rastgelelik",
            match &r.seed {
                Some(seed) => format!("seed {seed}"),
                None => "seed yok: seçmen sırları, oylama kimliği ve beklemeler işletim sisteminin rastgele kaynağından; \
                         oyların ve enjeksiyonların dağılımı seçeneklerden belirlenir"
                    .into(),
            },
        );
    }
    row(
        "devtool tepe belleği (MiB)",
        s.peak_rss_mib.map_or("–".into(), |x| md(x, 0)),
    );
    row("Toplam süre (s)", md(s.total_s, 1));

    // Checks.
    let passed = s.checks.iter().filter(|c| c.ok).count();
    let _ = writeln!(
        m,
        "\n## Son denetimler ({passed} / {} geçti)\n\n| Denetim | Durum | Ayrıntı |\n|---|---|---|",
        s.checks.len()
    );
    for c in &s.checks {
        let _ = writeln!(
            m,
            "| {} | {} | {} |",
            cell(&c.name),
            if c.ok {
                "✓ geçti"
            } else {
                "✗ başarısız"
            },
            cell(&c.detail)
        );
    }

    // Tally.
    m.push_str("\n## Sayım\n\n| Seçenek | Beklenen | İspatlanan |\n|---|---:|---:|\n");
    for (n, c) in s.choices.iter().enumerate() {
        let at = |v: &[u32]| v.get(n).map_or("–".into(), |x| md(f64::from(*x), 0));
        let _ = writeln!(
            m,
            "| {} | {} | {} |",
            cell(c),
            at(&s.expected_tally),
            at(&s.proven_tally)
        );
    }

    // Phases and durations.
    m.push_str("\n## Aşamalar\n\n| Aşama | Başlangıç (s) | Süre (s) |\n|---|---:|---:|\n");
    for p in &s.phases {
        let _ = writeln!(
            m,
            "| {} | {} | {} |",
            cell(&p.name),
            md(p.start_s, 1),
            md(p.end_s - p.start_s, 1)
        );
    }
    m.push_str("\n## Süreler (ms)\n\n| Ölçüm | n | p50 | p90 | p95 | p99 | en kötü | ortalama |\n|---|---:|---:|---:|---:|---:|---:|---:|\n");
    for (stage, x) in stage_summaries(&i.timings) {
        let _ = writeln!(
            m,
            "| {} | {} | {} | {} | {} | {} | {} | {} |",
            stage.label_tr(),
            md(x.count as f64, 0),
            md(x.p50, 1),
            md(x.p90, 1),
            md(x.p95, 1),
            md(x.p99, 1),
            md(x.max, 1),
            md(x.mean, 1)
        );
    }

    // Refusals and sizes.
    m.push_str("\n## Ret nedenleri\n\n| Ret | Sayı |\n|---|---:|\n");
    let refusals: Vec<_> = s
        .commitment_refusals
        .iter()
        .map(|(k, v)| (format!("taahhüt: {k}"), v))
        .chain(
            s.ballot_refusals
                .iter()
                .map(|(k, v)| (format!("oy: {k}"), v)),
        )
        .collect();
    if refusals.is_empty() {
        m.push_str("| yok | 0 |\n");
    }
    for (k, v) in refusals {
        let _ = writeln!(m, "| {} | {} |", cell(&k), md(*v as f64, 0));
    }
    m.push_str("\n## Boyutlar\n\n| Ölçüm | Değer |\n|---|---:|\n");
    for (k, v) in &s.sizes {
        let pretty = v
            .split('–')
            .map(|p| p.parse::<f64>().map_or(p.to_owned(), |x| md(x, 0)))
            .collect::<Vec<_>>()
            .join("–");
        let _ = writeln!(m, "| {} | {} |", cell(size_label(k)), cell(&pretty));
    }

    // Spending.
    if let Some(sp) = &i.spending {
        let r = &sp.rates;
        m.push_str("\n## Ethereum işlemleri\n\n| # | Tür | Gas | Gas fiyatı (gwei) | Ücret (ETH) | USD |\n|---:|---|---:|---:|---:|---:|\n");
        for (n, t) in sp.transactions.iter().enumerate() {
            let fee = spending::eth(&t.fee_wei);
            let _ = writeln!(
                m,
                "| {} | {} | {} | {} | {} | {} |",
                n + 1,
                cell(&t.kind),
                md(t.gas_used as f64, 0),
                sig(spending::amount(&t.gas_price_wei) / 1e9, 4),
                sig(fee, 4),
                sig(fee * r.eth_usd, 4)
            );
        }
        let _ = writeln!(
            m,
            "| | **toplam ({} işlem)** | **{}** | | **{}** | **{}** |",
            sp.totals.transactions,
            md(spending::amount(&sp.totals.gas), 0),
            sig(spending::eth(&sp.totals.fee_wei), 4),
            sig(spending::eth(&sp.totals.fee_wei) * r.eth_usd, 4)
        );
        m.push_str("\n## Arweave yüklemeleri\n\n| Öğe türü | Öğe | Yüklenen | Maliyeti kayıtsız | Bayt | Kredi | USD |\n|---|---:|---:|---:|---:|---:|---:|\n");
        for u in &sp.uploads {
            let c = spending::credits(&u.winc);
            let _ = writeln!(
                m,
                "| {} | {} | {} | {} | {} | {} | {} |",
                cell(&u.kind),
                md(u.items as f64, 0),
                md(u.uploaded as f64, 0),
                md(u.unrecorded as f64, 0),
                md(spending::amount(&u.bytes), 0),
                sig(c, 4),
                sig(c * r.credit_usd, 4)
            );
        }
        let c = sp.costs(s.ballots_counted);
        let _ = writeln!(
            m,
            "\n## Maliyet\n\n| | ETH | Turbo kredisi | USD (ETH) | USD (kredi) | USD |\n|---|---:|---:|---:|---:|---:|"
        );
        let mut cost_row = |name: String, c: &Cost| {
            let _ = writeln!(
                m,
                "| {name} | {} | {} | {} | {} | {} |",
                sig(c.eth, 4),
                sig(c.credits, 4),
                sig(c.usd_eth, 4),
                sig(c.usd_credits, 4),
                sig(c.usd(), 4)
            );
        };
        cost_row("Toplam".into(), &c.total);
        if let Some(p) = &c.per_ballot {
            cost_row(
                format!("Sayılan oy başına ({} oy)", md(s.ballots_counted as f64, 0)),
                p,
            );
        }
        let _ = writeln!(
            m,
            "\nKurlar: 1 ETH = {} USD ({}); 1 Turbo kredisi (10¹² winc) = {} USD ({}){}.",
            md(r.eth_usd, 2),
            spending::source_tr(r.eth_source, &r.local_date),
            md(r.credit_usd, 2),
            spending::source_tr(r.credit_source, &r.local_date),
            r.read_at.map_or(String::new(), |t| format!(
                "; canlı kur {} UTC'de okundu",
                crate::runinfo::utc(t)
            ))
        );
        if s.eth == "anvil" || s.arweave == "arlocal" {
            m.push_str("\nAnvil'in gas fiyatı yapaydır ve ArLocal ücret almaz: tutarlar bu koşunun harcamasının biçimidir, gerçek ağdaki maliyet değildir (gerçek ağ ölçümleri Faz 14'te).\n");
        }
    }

    // The independent verifier, when scripts/e2e ran it after the election (make bench).
    if let Some(v) = &i.verifier {
        let _ = writeln!(
            m,
            "\n## Bağımsız doğrulayıcı\n\n`verifier-cli`, bütün servisler durduktan sonra yalnızca Ethereum ve Arweave'den okuyarak, bütün katmanlar ve tam yeniden sayımla: **{}**. Çıktının tamamı `verifier.txt`'de.",
            verifier_result(v).unwrap_or("sonuç satırı yok")
        );
    }

    // The folder's files.
    m.push_str("\n## Dosyalar\n\n");
    for f in files {
        let _ = writeln!(m, "- `{f}`");
    }
    m
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_amounts() {
        assert_eq!(exact("1500000000000000", 18), "0.0015");
        assert_eq!(exact("2000000000000", 12), "2");
        assert_eq!(exact("0", 18), "0");
        assert_eq!(exact("x", 18), "");
        assert_eq!(sig(0.000_123_456, 3), "0,000123");
        assert_eq!(sig(1_234.4, 4), "1.234");
        assert_eq!(sig(0.0, 4), "0");
    }

    #[test]
    fn csv_fields_are_quoted_when_needed() {
        assert_eq!(field("Aday 1"), "Aday 1");
        assert_eq!(field("a,b"), "\"a,b\"");
        assert_eq!(field("say \"x\""), "\"say \"\"x\"\"\"");
        assert_eq!(cell("a|b\nc"), "a\\|b c");
        assert_eq!(
            verifier_result("ok x\nresult: VALID (7.6 s)\nresult: NOT FULLY CHECKED (1 s)\n"),
            Some("VALID (7.6 s)")
        );
        // The recount's run, not the short one before it.
        let text = "e2e: verifier-cli --gateway x\nresult: VALID (7.2 s)\n\
                    e2e: verifier-cli --gateway x --all-layers --recount --receipt r\nok y\nresult: VALID (7.6 s)\n\
                    e2e: verifier-cli --gateway x\nresult: NOT FULLY CHECKED (7.4 s)\n";
        assert_eq!(verifier_result(text), Some("VALID (7.6 s)"));
    }
}
