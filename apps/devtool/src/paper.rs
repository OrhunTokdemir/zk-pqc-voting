// SPDX-License-Identifier: MIT OR Apache-2.0

//! `devtool report-paper <report folder>...` (`make report-paper`): Markdown tables for the written report,
//! one column per experiment, one table per area of task 7.3 (the client, the server, the count and
//! publishing, Ethereum, Arweave, the cost per vote). Like the reports themselves, the tables are a function
//! of the folders' files alone: the same folders in the same order give the same text.
//!
//! What a folder lacks (a run from before phase 12 has no `run.json` and no `spending.json`; only
//! `make bench` runs the independent verifier) shows as "–", never as an invented number.

use std::fmt::Write as _;
use std::path::Path;

use crate::charts::{bytes, bytes_range, grouped};
use crate::report::{self, Inputs};
use crate::spending;
use crate::stats::{Stage, Summary};
use crate::tables::{self, sig};

/// "–": not measured in that run.
const NONE: &str = "–";

/// `1.234,5`.
fn md(x: f64, decimals: usize) -> String {
    grouped(x, decimals, '.')
}

/// The Markdown text for the folders, in the order given.
pub fn paper(dirs: &[&Path]) -> Result<String, String> {
    if dirs.is_empty() {
        return Err("report-paper: no report folder given".into());
    }
    let mut runs = Vec::with_capacity(dirs.len());
    for d in dirs {
        let i = report::read(d).map_err(|e| format!("{}: {e}", d.display()))?;
        let name = d.file_name().map_or_else(
            || d.display().to_string(),
            |n| n.to_string_lossy().into_owned(),
        );
        runs.push((name, i));
    }
    Ok(render(&runs))
}

/// One area's table: a row label and one cell per run.
struct Table<'a> {
    runs: &'a [(String, Inputs)],
    text: String,
}

impl<'a> Table<'a> {
    fn new(title: &str, runs: &'a [(String, Inputs)]) -> Self {
        let mut text = format!("\n## {title}\n\n| |");
        for (_, i) in runs {
            let profile = if i.summary.proof_profile.is_empty() {
                "BabyBear⁴"
            } else {
                &i.summary.proof_profile
            };
            let _ = write!(text, " {profile}, {} oy |", md(i.summary.voters as f64, 0));
        }
        text.push_str("\n|---|");
        text.push_str(&"---:|".repeat(runs.len()));
        text.push('\n');
        Self { runs, text }
    }

    /// A row from each run's folder name.
    fn row_named(&mut self, label: &str, cell: impl Fn(&str) -> String) {
        let _ = write!(self.text, "| {label} |");
        for (name, _) in self.runs {
            let _ = write!(self.text, " {} |", cell(name).replace('|', "\\|"));
        }
        self.text.push('\n');
    }

    fn row(&mut self, label: &str, cell: impl Fn(&Inputs) -> Option<String>) {
        let _ = write!(self.text, "| {label} |");
        for (_, i) in self.runs {
            let v = cell(i).unwrap_or_else(|| NONE.to_owned());
            let _ = write!(self.text, " {} |", v.replace('|', "\\|"));
        }
        self.text.push('\n');
    }
}

/// A stage's percentiles in one run.
fn stage(i: &Inputs, s: Stage) -> Option<Summary> {
    tables::stage_summaries(&i.timings)
        .into_iter()
        .find(|(x, _)| *x == s)
        .map(|(_, x)| x)
}

/// `p50 / p95 / worst` in milliseconds.
fn p50_95_max(x: Summary) -> String {
    format!("{} / {} / {}", md(x.p50, 0), md(x.p95, 0), md(x.max, 0))
}

/// A size of the summary in decimal units (`117,9–121,2 kB`).
fn size(i: &Inputs, key: &str) -> Option<String> {
    i.summary.sizes.get(key).map(|v| bytes_range(v, '.'))
}

fn render(runs: &[(String, Inputs)]) -> String {
    let mut out = String::from(
        "# Deney tabloları\n\nHer sütun bir deney klasörüdür (`devtool report`); \"–\" o koşuda ölçülmeyeni gösterir. \
         Testler ve ölçümler sahte seçmenlerle yapılır; sistem gerçek seçmenler içindir.\n",
    );

    let mut t = Table::new("Koşular", runs);
    t.row_named("Klasör", |name| format!("`{name}`"));
    t.row("Başlangıç (UTC)", |i| {
        i.run.as_ref().map(|r| r.started_utc.clone())
    });
    t.row("Ethereum / Arweave", |i| {
        Some(format!("{} / {}", i.summary.eth, i.summary.arweave))
    });
    t.row("Ağaç derinliği / grup boyutu", |i| {
        Some(format!(
            "{} / {}",
            i.summary.tree_depth,
            if i.summary.group_size == 0 {
                NONE.to_owned()
            } else {
                i.summary.group_size.to_string()
            }
        ))
    });
    t.row("Sayılan oy", |i| {
        Some(md(i.summary.ballots_counted as f64, 0))
    });
    t.row("Cihaz modeli", |i| {
        i.run.as_ref().and_then(|r| r.hardware.device_model.clone())
    });
    t.row("İşlemci", |i| {
        i.run.as_ref().map(|r| {
            format!(
                "{}, {} çekirdek",
                r.hardware.cpu_model.as_deref().unwrap_or("bilinmiyor"),
                r.hardware.logical_cores
            )
        })
    });
    t.row("RAM (GiB)", |i| {
        i.run
            .as_ref()
            .and_then(|r| r.hardware.memory_gb)
            .map(|g| md(g, 1))
    });
    t.row("İşletim sistemi", |i| {
        i.run.as_ref().and_then(|r| r.hardware.os_version.clone())
    });
    t.row("Postgres", |i| {
        i.run
            .as_ref()
            .and_then(|r| r.postgres.as_ref())
            .map(|p| tables::postgres_text(Some(p), '.'))
    });
    let services = |i: &Inputs| i.run.as_ref().and_then(|r| r.services.clone());
    t.row("Postgres ayarları", |i| {
        services(i).map(|s| tables::postgres_settings_text(&s).0)
    });
    t.row("Postgres dayanıklılığı", |i| {
        services(i).map(|s| tables::postgres_settings_text(&s).1)
    });
    t.row("İşçinin aynı anda yaptığı iş", |i| {
        services(i)
            .and_then(|s| s.verifier_concurrency)
            .map(|c| c.to_string())
    });
    t.row("Derleme: AVX2 / AVX-512", |i| {
        let yes = |b: bool| if b { "var" } else { "yok" };
        i.run.as_ref().map(|r| {
            format!(
                "{} / {}",
                yes(r.hardware.build_avx2),
                yes(r.hardware.build_avx512f)
            )
        })
    });
    t.row("Konteyner dışında", |i| {
        i.run
            .as_ref()
            .map(|r| if r.in_container { "hayır" } else { "evet" }.to_owned())
    });
    t.row("Commit", |i| {
        i.run
            .as_ref()
            .and_then(|r| r.git.commit.as_ref())
            .map(|c| format!("`{}`", &c[..c.len().min(12)]))
    });
    out.push_str(&t.text);

    let mut t = Table::new("İstemci (ms; p50 / p95 / en kötü)", runs);
    t.row("İzin ispatı (1. ispat)", |i| {
        stage(i, Stage::PermitProof).map(p50_95_max)
    });
    t.row("Oy ispatı (2. ispat)", |i| {
        stage(i, Stage::BallotProof).map(p50_95_max)
    });
    t.row("İzin ispatı boyutu", |i| size(i, "permit_proof"));
    t.row("Oy ispatı boyutu", |i| size(i, "ballot_proof"));
    out.push_str(&t.text);

    let mut t = Table::new("Sunucu (ms; p50 / p95 / en kötü)", runs);
    t.row("Taahhüt kararı", |i| {
        stage(i, Stage::CommitmentDecision).map(p50_95_max)
    });
    t.row("Oy kararı", |i| {
        stage(i, Stage::BallotDecision).map(p50_95_max)
    });
    // Runs from before phase 14 timed a decision from the wait in devtool's own request queue on.
    t.row("Karar süresinin başı", |i| {
        Some(tables::decisions_text(&i.summary).to_owned())
    });
    t.row("İstek (aktarıcı üzerinden)", |i| {
        stage(i, Stage::Request).map(p50_95_max)
    });
    t.row("Reddedilen taahhüt / oy", |i| {
        let sum = |m: &std::collections::BTreeMap<String, usize>| m.values().sum::<usize>();
        Some(format!(
            "{} / {}",
            sum(&i.summary.commitment_refusals),
            sum(&i.summary.ballot_refusals)
        ))
    });
    out.push_str(&t.text);

    // Phases: every phase name any run has, in the order first seen.
    let mut phases: Vec<String> = Vec::new();
    for (_, i) in runs {
        for p in &i.summary.phases {
            if !phases.contains(&p.name) {
                phases.push(p.name.clone());
            }
        }
    }
    let mut t = Table::new("Aşamalar (s) ve sayım", runs);
    for name in &phases {
        t.row(name, |i| {
            i.summary
                .phases
                .iter()
                .find(|p| &p.name == name)
                .map(|p| md(p.end_s - p.start_s, 1))
        });
    }
    t.row("Toplam (s)", |i| Some(md(i.summary.total_s, 1)));
    t.row("Son ispat, final.bin", |i| size(i, "final_proof"));
    t.row("Zincirdeki paket", |i| size(i, "aggregate_packet"));
    t.row("Gönderilen bütün oyların alanı", |i| {
        size(i, "ballots_sent_bytes")
    });
    t.row("Sayılan oyların alanı", |i| {
        size(i, "ballots_counted_bytes")
    });
    t.row("Bağımsız doğrulayıcı (yeniden sayım dahil)", |i| {
        i.verifier
            .as_deref()
            .and_then(tables::verifier_result)
            .map(str::to_owned)
    });
    t.row("Makinenin en çok kullanılan belleği (GB)", |i| {
        i.run
            .as_ref()
            .and_then(|r| r.memory.peak_used_gb)
            .map(|g| md(g, 1))
    });
    t.row("devtool tepe belleği (MiB)", |i| {
        i.summary.peak_rss_mib.map(|x| md(x, 0))
    });
    out.push_str(&t.text);

    let mut t = Table::new("Ethereum", runs);
    t.row("İşlem", |i| {
        i.spending
            .as_ref()
            .map(|s| s.totals.transactions.to_string())
    });
    t.row("Gas", |i| {
        i.spending
            .as_ref()
            .map(|s| md(spending::amount(&s.totals.gas), 0))
    });
    t.row("ETH", |i| {
        i.spending
            .as_ref()
            .map(|s| sig(spending::eth(&s.totals.fee_wei), 4))
    });
    t.row("USD", |i| {
        i.spending
            .as_ref()
            .map(|s| sig(s.costs(i.summary.ballots_counted).total.usd_eth, 4))
    });
    t.row("Ana ağ gas fiyatıyla ETH / USD (tahmin)", |i| {
        let sp = i.spending.as_ref()?;
        if !spending::eth_is_test(&i.summary.eth) {
            return None;
        }
        let (eth, usd) = sp.mainnet_gas_estimate()?;
        Some(format!("{} / {}", sig(eth, 4), sig(usd, 4)))
    });
    out.push_str(&t.text);

    let mut t = Table::new("Arweave", runs);
    t.row("Öğe (yüklenen)", |i| {
        i.spending
            .as_ref()
            .map(|s| md(s.uploads.iter().map(|u| u.uploaded as f64).sum(), 0))
    });
    t.row("Boyut", |i| {
        i.spending
            .as_ref()
            .map(|s| bytes(spending::amount(&s.totals.upload_bytes), '.'))
    });
    t.row("Turbo kredisi", |i| {
        i.spending
            .as_ref()
            .map(|s| sig(spending::credits(&s.totals.winc), 4))
    });
    t.row("USD", |i| {
        i.spending
            .as_ref()
            .map(|s| sig(s.costs(i.summary.ballots_counted).total.usd_credits, 4))
    });
    t.row("SOL karşılığı (tahmin)", |i| {
        let sp = i.spending.as_ref()?;
        (i.summary.arweave == "turbo-dev").then_some(())?;
        sp.sol().map(|x| sig(x, 4))
    });
    out.push_str(&t.text);

    let mut t = Table::new("Sayılan oy başına maliyet", runs);
    let per = |i: &Inputs| {
        i.spending
            .as_ref()
            .and_then(|s| s.costs(i.summary.ballots_counted).per_ballot)
    };
    t.row("ETH", |i| per(i).map(|c| sig(c.eth, 4)));
    t.row("Turbo kredisi", |i| per(i).map(|c| sig(c.credits, 4)));
    t.row("USD", |i| per(i).map(|c| sig(c.usd(), 4)));
    t.row("Kur: ETH / kredi (USD)", |i| {
        i.spending.as_ref().map(|s| {
            format!(
                "{}, {} / {}, {}",
                md(s.rates.eth_usd, 2),
                spending::source_tr(s.rates.eth_source, &s.rates.local_date),
                md(s.rates.credit_usd, 2),
                spending::source_tr(s.rates.credit_source, &s.rates.local_date)
            )
        })
    });
    out.push_str(&t.text);
    // What kind of money each run's spending is, once per kind of network.
    let mut notes: Vec<&str> = Vec::new();
    for (_, i) in runs {
        for n in tables::network_notes(i) {
            if !notes.contains(&n) {
                notes.push(n);
            }
        }
    }
    if !notes.is_empty() {
        let _ = writeln!(out, "\n{}", notes.join(" "));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_column_per_folder_and_a_dash_for_what_was_not_measured() {
        let base = std::env::temp_dir().join(format!("zkv-devtool-paper-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let (a, b) = (
            base.join("2026-12-21-anvil-arlocal-8oy-bb8"),
            base.join("eski"),
        );
        let full = crate::report::tests::sample();
        crate::report::write_all(&a, &full).unwrap();
        // A run from before phase 12: no run.json, no spending.json, no verifier.txt.
        let mut old = full.clone();
        (old.run, old.spending, old.verifier) = (None, None, None);
        old.summary.proof_profile = String::new();
        old.summary.decisions_timed = String::new();
        crate::report::write_all(&b, &old).unwrap();
        for f in ["run.json", "spending.json", "verifier.txt"] {
            let _ = std::fs::remove_file(b.join(f));
        }
        let text = paper(&[a.as_path(), b.as_path()]).unwrap();
        assert!(text.contains("| | BabyBear⁸, 8 oy | BabyBear⁴, 8 oy |"));
        assert!(text.contains("| Klasör | `2026-12-21-anvil-arlocal-8oy-bb8` | `eski` |"));
        assert!(
            text.contains("| Bağımsız doğrulayıcı (yeniden sayım dahil) | VALID (0.4 s) | – |")
        );
        assert!(text.contains("| İşlem | 2 | – |"));
        assert!(text.contains("| İşçinin aynı anda yaptığı iş | 4 | – |"));
        assert!(text.contains(
            "| Karar süresinin başı | isteğin gönderilmesinden | devtool'un istek sırasına girilmesinden (sıra beklemesi dahil) |"
        ));
        assert!(text.contains("| Cihaz modeli | Example Maker Laptop 14 (EX-1400) | – |"));
        assert!(text.contains("| RAM (GiB) | 31,2 | – |"));
        assert!(text.contains("| Oy ispatı boyutu | 117,9–121,2 kB | 117,9–121,2 kB |"));
        assert!(
            text.contains("| Ana ağ gas fiyatıyla ETH / USD (tahmin) | 0,0001000 / 0,1560 | – |")
        );
        // Every table row has a cell for each run.
        for line in text.lines().filter(|l| l.starts_with("| ")) {
            assert_eq!(line.matches(" |").count(), 3, "{line}");
        }
        assert_eq!(text, paper(&[a.as_path(), b.as_path()]).unwrap());
        assert!(paper(&[]).is_err());
        let _ = std::fs::remove_dir_all(&base);
    }
}
