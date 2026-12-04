//! Writes the starting corpus of each target into `corpus/<target>/` and replays it once, which
//! also prints the peak read ratio that the read budgets are set from.
//!
//! `cargo run --example seeds [-- TARGET]`

use std::sync::atomic::Ordering;

fn main() {
    let only = std::env::args().nth(1);
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("corpus");
    for (name, run, seeds) in obc_fuzz::TARGETS {
        if only.as_deref().is_some_and(|only| only != *name) {
            continue;
        }
        let dir = root.join(name);
        std::fs::create_dir_all(&dir).expect("the corpus directory");
        let seeds = seeds();
        obc_fuzz::PEAK_READ_PERCENT.store(0, Ordering::Relaxed);
        let mut slowest = std::time::Duration::ZERO;
        for (i, seed) in seeds.iter().enumerate() {
            std::fs::write(dir.join(format!("seed-{i:03}")), seed).expect("a seed file");
            let start = std::time::Instant::now();
            run(seed);
            slowest = slowest.max(start.elapsed());
        }
        let largest = seeds.iter().map(Vec::len).max().unwrap_or(0);
        let reads = obc_fuzz::PEAK_READ_PERCENT.load(Ordering::Relaxed);
        println!("{name}: {} seeds, largest {largest} B, slowest {slowest:.1?}, peak reads {reads} %", seeds.len());
    }
}
