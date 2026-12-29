use anyhow::Context;
use std::{
    io::{BufRead, BufReader},
    net::SocketAddr,
    path::PathBuf,
    process::{Child, Command, Stdio},
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

const START_TIMEOUT: Duration = Duration::from_secs(5);
const ASSERT_TIMEOUT: Duration = Duration::from_secs(2);
const POLL_INTERVAL: Duration = Duration::from_millis(10);

pub struct TestNode {
    child: Child,
    log: PathBuf,
    pub addr: SocketAddr,
    leader_addr: Option<SocketAddr>,
    follower_added: mpsc::Receiver<()>,
}

impl Drop for TestNode {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        let _ = std::fs::remove_file(&self.log);
    }
}

impl TestNode {
    pub fn start_leader() -> anyhow::Result<Self> {
        Self::start(None)
    }

    pub fn start_follower(&self) -> anyhow::Result<Self> {
        let follower = Self::start(Some(self.addr))?;
        // The follower announces its address before it subscribes.
        self.follower_added
            .recv_timeout(START_TIMEOUT)
            .context("Leader did not register the follower")?;
        Ok(follower)
    }

    fn start(leader_addr: Option<SocketAddr>) -> anyhow::Result<Self> {
        let log = std::env::temp_dir().join(format!("mini-db-{}.log", rand::random::<u64>()));
        Self::spawn(log, ([127, 0, 0, 1], 0).into(), leader_addr)
    }

    fn spawn(
        log: PathBuf,
        addr: SocketAddr,
        leader_addr: Option<SocketAddr>,
    ) -> anyhow::Result<Self> {
        let mut command = Command::new(env!("CARGO_BIN_EXE_mini-db"));
        if let Some(leader) = leader_addr {
            command.args(["follower", "--leader-addr", &leader.to_string()]);
        } else {
            command.arg("leader");
        }

        let mut child = command
            .args(["--addr", &addr.to_string(), "--db"])
            .arg(&log)
            .stdout(Stdio::piped())
            .spawn()?;

        let stdout = child.stdout.take().unwrap();
        let (tx, rx) = mpsc::channel();
        let (added_tx, follower_added) = mpsc::channel();
        thread::spawn(move || {
            for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                if let Some(addr) = line.strip_prefix("Listening on ") {
                    let _ = tx.send(addr.parse::<SocketAddr>());
                } else if line.starts_with("Added follower with last applied=") {
                    let _ = added_tx.send(());
                }
            }
        });

        let mut node = Self {
            child,
            log,
            addr,
            leader_addr,
            follower_added,
        };
        node.addr = rx
            .recv_timeout(START_TIMEOUT)
            .context("Node did not announce its address")??;
        Ok(node)
    }

    pub fn restart(&mut self) -> anyhow::Result<()> {
        self.child.kill()?;
        self.child.wait()?;
        let log = std::mem::take(&mut self.log);
        *self = Self::spawn(log, self.addr, self.leader_addr)?;
        Ok(())
    }

    pub fn has_exited_gracefully(&mut self) -> anyhow::Result<bool> {
        match self.child.try_wait()? {
            Some(status) if status.success() => Ok(true),
            Some(status) => anyhow::bail!("Process exited unsuccessfully: {status}"),
            None => Ok(false),
        }
    }
}

#[track_caller]
pub fn assert_eventually(
    mut condition: impl FnMut() -> anyhow::Result<bool>,
) -> anyhow::Result<()> {
    let start = Instant::now();

    while start.elapsed() < ASSERT_TIMEOUT {
        if condition()? {
            return Ok(());
        }

        thread::sleep(POLL_INTERVAL);
    }

    panic!("Condition was not satisfied within {ASSERT_TIMEOUT:?}")
}
