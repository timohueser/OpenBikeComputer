//! The stages of a step: the time and the peak own memory of each, for its log and its metrics.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use serde_json::{json, Value};

use super::Request;

/// How often [`Stages`] samples the own memory.
const SAMPLE: Duration = Duration::from_millis(100);

struct Record {
    ended: Vec<Value>,
    name: &'static str,
    started: Instant,
    peak: Option<u64>,
}

/// The record of the step of this process; `None` without [`Stages`].
static RECORD: Mutex<Option<Record>> = Mutex::new(None);

/// Records the time and the peak own memory of each stage of a step, and prints each stage when
/// it ends. A thread samples the own memory every 100 ms: a sample at the end of a stage misses a
/// table that the stage frees before its end. A step runs in a process of its own, so [`stage`]
/// names the next stage from anywhere in its code.
pub struct Stages {
    stop: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Stages {
    /// Starts the record with the stage `first`.
    pub fn start(first: &'static str) -> Self {
        Self::watch(first, |_, _| {})
    }

    /// [`Stages::start`], and each sample goes to `watch` with the name of its stage.
    pub fn watch(first: &'static str, watch: fn(&'static str, u64)) -> Self {
        *lock() = Some(Record { ended: Vec::new(), name: first, started: Instant::now(), peak: own_memory() });
        let stop = Arc::new(AtomicBool::new(false));
        let stopped = Arc::clone(&stop);
        let thread = std::thread::spawn(move || {
            while !stopped.load(Ordering::Relaxed) {
                std::thread::sleep(SAMPLE);
                // The sample is read under the lock, so that it belongs to the stage that it names.
                let (name, sample) = {
                    let mut record = lock();
                    let Some(record) = record.as_mut() else { return };
                    let sample = own_memory();
                    record.peak = record.peak.max(sample);
                    (record.name, sample)
                };
                if let Some(sample) = sample {
                    watch(name, sample);
                }
            }
        });
        Self { stop, thread: Some(thread) }
    }

    /// Ends the last stage, and writes `metrics`, a JSON object, with the stages as `stages` to
    /// the metrics of the step.
    pub fn write(mut self, request: &Request, mut metrics: Value) -> Result<(), String> {
        metrics["stages"] = Value::Array(self.end());
        std::fs::write(&request.metrics, metrics.to_string()).map_err(|e| format!("{}: {e}", request.metrics.display()))
    }

    fn end(&mut self) -> Vec<Value> {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
        let Some(mut record) = lock().take() else { return Vec::new() };
        close(&mut record);
        record.ended
    }
}

impl Drop for Stages {
    fn drop(&mut self) {
        self.end();
    }
}

/// Ends the stage that runs, and starts the stage `name`. Without [`Stages`], nothing.
pub fn stage(name: &'static str) {
    if let Some(record) = lock().as_mut() {
        close(record);
        (record.name, record.started, record.peak) = (name, Instant::now(), own_memory());
    }
}

fn lock() -> MutexGuard<'static, Option<Record>> {
    RECORD.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Adds the stage that runs to the ended stages, and prints it.
fn close(record: &mut Record) {
    record.peak = record.peak.max(own_memory());
    let wall_ms = record.started.elapsed().as_millis() as u64;
    let peak = record.peak.map_or("unknown".into(), |peak| format!("{} MiB", peak >> 20));
    eprintln!("Stage {}: {:.1} s, own memory peak {peak}", record.name, wall_ms as f64 / 1000.0);
    record.ended.push(json!({"stage": record.name, "wall_ms": wall_ms, "peak_bytes": record.peak}));
}

/// The anonymous memory of this process (`RssAnon`): its own memory, without the pages of mapped
/// files. `None` where the system does not report it.
pub fn own_memory() -> Option<u64> {
    kib(&std::fs::read_to_string("/proc/self/status").ok()?, "RssAnon:")
}

/// The value of `key` in the text of a `/proc` file, in kB, as bytes.
pub(crate) fn kib(text: &str, key: &str) -> Option<u64> {
    let value = text.lines().find_map(|line| line.strip_prefix(key))?;
    Some(value.trim().strip_suffix("kB")?.trim().parse::<u64>().ok()? * 1024)
}
