use mini_db::experiments::compaction::run_experiment;

fn main() -> std::io::Result<()> {
    let log_prefix = std::env::temp_dir().join("compaction-test");
    run_experiment(log_prefix)
}
