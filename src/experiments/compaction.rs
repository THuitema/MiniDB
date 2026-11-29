/*
Experiment: Compaction Effectiveness

Question: How does compaction frequency affect write throughput, operation
          latency, and disk space amplification in an append-only storage engine?

Hypothesis: As compaction becomes more frequent,
    (1) Peak and average log size will decrease since obsolete records are removed sooner
    (2) Overall write throughput will decrease since more time is spent compacting
*/

use crate::storage::append_log::AppendLogDB;
use rand::{Rng, RngExt, SeedableRng, rngs::StdRng};
use std::{
    cmp::max,
    fs, io,
    path::{Path, PathBuf},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

const UNIQUE_KEYS: usize = 1000;
const WRITES_PER_TRIAL: usize = 10000;
const TRIALS: usize = 3;
const KEY_SIZE: usize = 16;
const VALUE_SIZE: usize = 256;
const BASE_SEED: u64 = 0x5eed_5eed_5eed_5eed;
// Zero means no compaction.
const COMPACT_INTERVALS: [usize; 9] = [0, 5000, 3333, 2500, 2000, 1500, 1000, 500, 250];

struct Workload {
    initial_values: Vec<Vec<u8>>,
    writes: Vec<(usize, Vec<u8>)>,
}

// Treat path as a prefix for per-trial log files, which are removed after each run.
pub fn run_experiment(path: impl AsRef<Path>) -> io::Result<()> {
    // A fresh prefix avoids collisions with files left by interrupted runs.
    let run_id = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(io::Error::other)?
        .as_nanos();
    let mut run_prefix = path.as_ref().as_os_str().to_os_string();
    run_prefix.push(format!(".run-{}-{run_id}", std::process::id()));

    // Use the same 16-byte key set in every run.
    let keys: Vec<Vec<u8>> = (0..UNIQUE_KEYS)
        .map(|key_id| {
            let mut key = vec![0u8; KEY_SIZE];
            key[..8].copy_from_slice(&(key_id as u64).to_le_bytes());
            key
        })
        .collect();

    println!("starting experiment!");

    for trial in 0..TRIALS {
        // Generate one seeded workload per trial so every interval sees identical writes.
        let workload = Workload::for_trial(trial);

        for interval in COMPACT_INTERVALS {
            let mut log_name = run_prefix.clone();
            log_name.push(format!(".trial-{trial}.interval-{interval}.log"));
            let log_path = PathBuf::from(log_name);

            let (elapsed, size_sum, max_size) =
                run_interval(&log_path, &keys, &workload, interval)?;
            let writes_per_second = WRITES_PER_TRIAL as f64 / elapsed.as_secs_f64();
            let average_size = size_sum as f64 / WRITES_PER_TRIAL as f64;
            println!(
                "trial={trial} compact_every={interval} elapsed={elapsed:?} writes_per_second={writes_per_second:.0} avg size={average_size} max size={max_size}"
            );
        }
    }

    Ok(())
}

impl Workload {
    fn for_trial(trial: usize) -> Self {
        let mut rng = StdRng::seed_from_u64(BASE_SEED.wrapping_add(trial as u64));

        let initial_values = (0..UNIQUE_KEYS).map(|_| random_value(&mut rng)).collect();

        let writes = (0..WRITES_PER_TRIAL)
            .map(|_| (rng.random_range(0..UNIQUE_KEYS), random_value(&mut rng)))
            .collect();

        Self {
            initial_values,
            writes,
        }
    }
}

fn random_value(rng: &mut StdRng) -> Vec<u8> {
    let mut value = vec![0u8; VALUE_SIZE];
    rng.fill_bytes(&mut value);
    value
}

// Returns elapsed time, sum of file sizes, max file size
fn run_interval(
    path: &Path,
    keys: &[Vec<u8>],
    workload: &Workload,
    interval: usize,
) -> io::Result<(Duration, u64, u64)> {
    let mut db = AppendLogDB::create(path)?;

    let result = (|| -> io::Result<_> {
        // Populate the live key set before starting the timed workload.
        for (key, value) in keys.iter().zip(&workload.initial_values) {
            db.put(key.clone(), value)?;
        }

        // Time writes and compactions together; compact after each full interval.
        let start = Instant::now();
        let mut size_sum: u64 = 0;
        let mut max_size: u64 = 0;
        for (i, (key_id, value)) in workload.writes.iter().enumerate() {
            db.put(keys[*key_id].clone(), value)?;

            let file_size = fs::metadata(path)?.len();
            size_sum += file_size;
            max_size = max(max_size, file_size);

            if interval != 0 && (i + 1) % interval == 0 {
                db.compact()?;
            }
        }

        Ok((start.elapsed(), size_sum, max_size))
    })();

    // Close and remove this run's log even if a write or compaction failed.
    drop(db);
    let cleanup = fs::remove_file(path);
    let measurements = result?;
    cleanup?;
    Ok(measurements)
}
