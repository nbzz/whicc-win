//! Fixed windows for comparing long runs. Missing SRT anchors never become
//! samples of zero. Use the same clock and nearest-rank convention throughout.
use anyhow::{ensure, Context, Result};
use serde_json::{json, Value};
use std::path::Path;

const INTERVAL: u64 = 300_000;

fn summary(values: impl Iterator<Item = i64>) -> Value {
    let mut a: Vec<_> = values.collect();
    if a.is_empty() {
        return Value::Null;
    }
    a.sort_unstable();
    let q = |p: usize| a[(p * a.len()).div_ceil(100) - 1];
    json!({"n":a.len(),"p50":q(50),"p95":q(95),"max":q(100),"over_2s":a.iter().filter(|n|**n>2000).count()})
}

pub fn windows(report: &Value) -> Result<Value> {
    let seconds = report["seconds"].as_u64().context("缺少测试时长")?;
    ensure!((1..=10800).contains(&seconds), "测试时长异常");
    let segments = report["segments"].as_array().context("缺少字幕统计")?;
    let cues = report["alignment"]["matched_cues"]
        .as_array()
        .map_or(&[][..], Vec::as_slice);
    let elapsed = seconds * 1000;
    let mut windows = vec![];
    for i in 0..elapsed.div_ceil(INTERVAL) {
        let start = INTERVAL * i;
        let end = (start + INTERVAL).min(elapsed);
        // Cue ends belong to (start, end]. Late finalization still belongs
        // to the interval in which the corresponding source first appeared.
        let within = |v: u64| (v > start || start == 0) && (v <= end || end == elapsed);
        let aligned: Vec<_> = cues
            .iter()
            .filter(|c| c["end_ms"].as_u64().is_some_and(within))
            .collect();
        let rows: Vec<_> = segments
            .iter()
            .filter(|p| p["source_ms"].as_u64().is_some_and(within))
            .collect();
        let lag = |field: &str| summary(aligned.iter().filter_map(|c| c[field].as_i64()));
        let diff = |a: &str, b: &str| {
            summary(
                rows.iter()
                    .filter_map(|p| p[a].as_i64()?.checked_sub(p[b].as_i64()?)),
            )
        };
        windows.push(
            json!({"start_s":start/1000,"end_s":end/1000,"pairs":rows.len(),
            "source_lag_ms":lag("source_lag"),"translation_lag_ms":lag("translation_lag"),
            "first_translation_ms":diff("translation_ms","source_ms"),
            "final_translation_ms":diff("done_ms","commit_ms")}),
        );
    }
    let continuous = segments
        .iter()
        .enumerate()
        .all(|(i, p)| p["id"].as_u64() == Some((i + 1) as u64));
    let empty = segments
        .iter()
        .filter(|p| p["target_chars"].as_u64().unwrap_or(0) == 0)
        .count();
    Ok(
        json!({"windows":windows,"seconds":seconds,"continuous_ids":continuous,"empty_translations":empty,
        "matched":cues.len(),"pairs":segments.len(),"peak_waiting":report["peak_waiting"],"underruns":report["underruns"]}),
    )
}
pub fn read(file: &Path) -> Result<Value> {
    let size = std::fs::metadata(file)?.len();
    ensure!(size < 32 * 1024 * 1024, "只支持 32 MiB 以下的本机诊断报告");
    windows(&serde_json::from_reader(std::io::BufReader::new(
        std::fs::File::open(file)?,
    ))?)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn timestamps_on_a_boundary_count_once() {
        let data = json!({"seconds":301,"segments":[{"id":1,"source_ms":299990,"commit_ms":300500,"done_ms":300590,"target_chars":4}],
            "alignment":{"matched_cues":[{"end_ms":300000,"source_lag":-40,"translation_lag":null},{"end_ms":300010,"source_lag":410,"translation_lag":650}]}});
        let out = windows(&data).unwrap();
        assert_eq!(out["windows"][0]["source_lag_ms"]["p50"], -40);
        assert_eq!(out["windows"][0]["translation_lag_ms"], Value::Null);
        assert_eq!(out["windows"][0]["final_translation_ms"]["p95"], 90);
        assert_eq!(out["windows"][1]["translation_lag_ms"]["n"], 1);
        assert_eq!(out["windows"][1]["pairs"], 0);
    }
    #[test]
    fn missing_pair_is_reported_even_when_dropped_from_history() {
        let out = windows(&json!({"seconds":600,"segments":[{"id":1},{"id":3}]})).unwrap();
        assert_eq!(out["continuous_ids"], false);
        assert!(out["windows"][1]["source_lag_ms"].is_null());
    }
}
