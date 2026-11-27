//! 耗时采样与报告输出。

use std::collections::BTreeMap;
use std::path::PathBuf;

#[derive(Default, Clone)]
pub struct Stats {
    samples: Vec<f64>,
}

#[derive(Clone)]
pub struct Summary {
    pub n: usize,
    pub min: f64,
    pub avg: f64,
    pub p50: f64,
    pub p95: f64,
    pub max: f64,
}

impl Stats {
    pub fn new() -> Self {
        Self { samples: Vec::new() }
    }

    pub fn push(&mut self, ms: f64) {
        self.samples.push(ms);
    }

    pub fn len(&self) -> usize {
        self.samples.len()
    }

    pub fn is_empty(&self) -> bool {
        self.samples.is_empty()
    }

    pub fn summary(&self) -> Summary {
        let mut v = self.samples.clone();
        v.sort_by(|a, b| a.partial_cmp(b).unwrap());
        let n = v.len().max(1);
        Summary {
            n: self.samples.len(),
            min: v.first().copied().unwrap_or(0.0),
            avg: v.iter().sum::<f64>() / n as f64,
            p50: percentile(&v, 0.50),
            p95: percentile(&v, 0.95),
            max: v.last().copied().unwrap_or(0.0),
        }
    }

    pub fn print(&self, label: &str) {
        let s = self.summary();
        println!(
            "  {:<34} n={:<4} min={:>8.3}  p50={:>8.3}  p95={:>8.3}  max={:>8.3}  (ms)",
            label, s.n, s.min, s.p50, s.p95, s.max
        );
    }

    pub fn avg_ms(&self) -> f64 {
        if self.samples.is_empty() {
            0.0
        } else {
            self.samples.iter().sum::<f64>() / self.samples.len() as f64
        }
    }
}

fn percentile(sorted: &[f64], p: f64) -> f64 {
    if sorted.is_empty() {
        return 0.0;
    }
    let idx = ((sorted.len() - 1) as f64 * p).round() as usize;
    sorted[idx.min(sorted.len() - 1)]
}

pub fn time_ms<F: FnOnce() -> R, R>(f: F) -> (f64, R) {
    let t = std::time::Instant::now();
    let r = f();
    (t.elapsed().as_secs_f64() * 1000.0, r)
}

/// 把一份结果写成 JSON 到 poc/results/，同时打印路径。
pub fn save_report(name: &str, value: &serde_json::Value) {
    let dir = results_dir();
    let _ = std::fs::create_dir_all(&dir);
    let path = dir.join(format!("{name}.json"));
    if let Ok(s) = serde_json::to_string_pretty(value) {
        let _ = std::fs::write(&path, s);
    }
    println!("\n[结果已写入] {}", path.display());
}

pub fn results_dir() -> PathBuf {
    // 从 exe 位置回溯到 poc/ 目录；找不到就用当前目录
    let mut p = std::env::current_exe().unwrap_or_default();
    for _ in 0..5 {
        p.pop();
        if p.join("Cargo.toml").exists() {
            return p.join("results");
        }
    }
    PathBuf::from("results")
}

/// 简易键值表，供各 demo 汇总到 JSON。
#[derive(Default)]
pub struct Report {
    pub map: BTreeMap<String, serde_json::Value>,
}

impl Report {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn put(&mut self, key: &str, v: impl Into<serde_json::Value>) {
        self.map.insert(key.to_string(), v.into());
    }

    pub fn put_stats(&mut self, key: &str, s: &Stats) {
        let sm = s.summary();
        self.map.insert(
            format!("{key}_ms"),
            serde_json::json!({
                "n": sm.n, "min": sm.min, "avg": sm.avg,
                "p50": sm.p50, "p95": sm.p95, "max": sm.max
            }),
        );
    }

    pub fn finish(self, name: &str) {
        let v = serde_json::Value::Object(self.map.into_iter().collect());
        save_report(name, &v);
    }
}
