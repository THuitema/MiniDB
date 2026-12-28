use mini_db::Client;
use std::{
    io::{self, BufRead, BufReader},
    net::SocketAddr,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::mpsc,
    thread,
    time::Duration,
};

struct TestLeader {
    child: Child,
    log: PathBuf,
    addr: SocketAddr,
}

impl Drop for TestLeader {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        let _ = std::fs::remove_file(&self.log);
    }
}

impl TestLeader {
    fn start() -> anyhow::Result<Self> {
        let log = std::env::temp_dir().join(format!("mini-db-{}.log", rand::random::<u64>()));
        let (child, addr) = Self::spawn(&log, ([127, 0, 0, 1], 0).into())?;
        Ok(Self { child, log, addr })
    }

    fn spawn(log: &Path, addr: SocketAddr) -> anyhow::Result<(Child, SocketAddr)> {
        let mut child = Command::new(env!("CARGO_BIN_EXE_mini-db"))
            .args(["leader", "--addr", &addr.to_string(), "--db"])
            .arg(log)
            .stdout(Stdio::piped())
            .spawn()?;

        // Wait for the actual bound address, including when the OS chooses the port.
        let stdout = child.stdout.take().unwrap();
        let (tx, rx) = mpsc::channel();
        thread::spawn(move || {
            for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                if let Some(addr) = line.strip_prefix("Listening on ") {
                    let _ = tx.send(addr.parse::<SocketAddr>());
                }
            }
        });

        let ready = rx.recv_timeout(Duration::from_secs(5));
        match ready {
            Ok(Ok(bound_addr)) => Ok((child, bound_addr)),
            err => {
                // No TestLeader exists yet to clean up a failed start.
                let _ = child.kill();
                let _ = child.wait();
                anyhow::bail!("Leader failed to announce its address: {err:?}")
            }
        }
    }

    fn stop(&mut self) -> io::Result<()> {
        self.child.kill()?;
        self.child.wait()?;
        Ok(())
    }

    fn restart(&mut self) -> anyhow::Result<()> {
        self.stop()?;
        let (child, _) = Self::spawn(&self.log, self.addr)?;
        self.child = child;
        Ok(())
    }
}

#[test]
fn client_can_put_get_and_delete() -> anyhow::Result<()> {
    let leader = TestLeader::start()?;
    let client = Client::new(leader.addr);

    client.put("x", "42")?;
    assert_eq!(client.get("x")?, Some(b"42".to_vec()));
    assert_eq!(client.delete("x")?, Some(b"42".to_vec()));
    assert_eq!(client.get("x")?, None);
    Ok(())
}

#[test]
fn data_survives_leader_restart() -> anyhow::Result<()> {
    let mut leader = TestLeader::start()?;
    let client = Client::new(leader.addr);

    client.put("x", "42")?;
    leader.restart()?;
    assert_eq!(client.get("x")?, Some(b"42".to_vec()));

    Ok(())
}

#[test]
fn multiple_clients_can_put_get_and_delete() -> anyhow::Result<()> {
    let leader = TestLeader::start()?;
    let client1 = Client::new(leader.addr);
    let client2 = Client::new(leader.addr);

    client1.put("x", "42")?;
    assert_eq!(client2.get("x")?, Some(b"42".to_vec()));

    client2.put("y", "49")?;
    assert_eq!(client1.get("y")?, Some(b"49".to_vec()));

    client2.delete("y")?;
    assert_eq!(client1.get("y")?, None);

    Ok(())
}
