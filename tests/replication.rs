pub mod common;

use common::{TestNode, assert_eventually};
use mini_db::Client;
use std::io;

#[test]
fn client_put_in_leader_replicates() -> anyhow::Result<()> {
    // Startup a leader and follower, and a client connected to each
    let leader = TestNode::start_leader()?;
    let follower = leader.start_follower()?;
    let client_leader = Client::new(leader.addr);
    let client_follower = Client::new(follower.addr);

    // client_leader writes to leader, then client_follower tries to read from the follower
    assert_eq!(client_follower.get("x")?, None);
    client_leader.put("x", "42")?;
    assert_eventually(|| Ok(client_follower.get("x")? == Some(b"42".to_vec())))?;
    Ok(())
}

#[test]
fn client_delete_in_leader_replicates() -> anyhow::Result<()> {
    let leader = TestNode::start_leader()?;
    let follower = leader.start_follower()?;
    let client_leader = Client::new(leader.addr);
    let client_follower = Client::new(follower.addr);

    client_leader.put("x", "42")?;
    assert_eventually(|| Ok(client_follower.get("x")? == Some(b"42".to_vec())))?;
    client_leader.delete("x")?;
    assert_eventually(|| Ok(client_follower.get("x")?.is_none()))?;
    Ok(())
}

#[test]
fn client_overwrite_in_leader_replicates() -> anyhow::Result<()> {
    let leader = TestNode::start_leader()?;
    let follower = leader.start_follower()?;
    let client_leader = Client::new(leader.addr);
    let client_follower = Client::new(follower.addr);

    client_leader.put("x", "42")?;
    assert_eventually(|| Ok(client_follower.get("x")? == Some(b"42".to_vec())))?;
    client_leader.put("x", "43")?;
    assert_eventually(|| Ok(client_follower.get("x")? == Some(b"43".to_vec())))?;
    Ok(())
}

#[test]
fn writes_replicate_to_multiple_followers() -> anyhow::Result<()> {
    let leader = TestNode::start_leader()?;
    let follower1 = leader.start_follower()?;
    let follower2 = leader.start_follower()?;

    let client_leader = Client::new(leader.addr);
    let client_f1 = Client::new(follower1.addr);
    let client_f2 = Client::new(follower2.addr);

    client_leader.put("x", "42")?;
    assert_eventually(|| Ok(client_f1.get("x")? == Some(b"42".to_vec())))?;
    assert_eventually(|| Ok(client_f2.get("x")? == Some(b"42".to_vec())))?;

    client_leader.put("x", "43")?;
    assert_eventually(|| Ok(client_f1.get("x")? == Some(b"43".to_vec())))?;
    assert_eventually(|| Ok(client_f2.get("x")? == Some(b"43".to_vec())))?;

    client_leader.delete("x")?;
    assert_eventually(|| Ok(client_f1.get("x")?.is_none()))?;
    assert_eventually(|| Ok(client_f2.get("x")?.is_none()))?;

    Ok(())
}

#[test]
fn consecutive_writes_preserve_order() -> anyhow::Result<()> {
    let leader = TestNode::start_leader()?;
    let follower = leader.start_follower()?;
    let client_leader = Client::new(leader.addr);
    let client_follower = Client::new(follower.addr);

    client_leader.put("x", "42")?;
    assert_eventually(|| Ok(client_follower.get("x")? == Some(b"42".to_vec())))?;

    client_leader.put("x", "43")?;
    assert_eventually(|| Ok(client_follower.get("x")? == Some(b"43".to_vec())))?;

    client_leader.put("x", "44")?;
    assert_eventually(|| Ok(client_follower.get("x")? == Some(b"44".to_vec())))?;

    client_leader.delete("x")?;
    assert_eventually(|| Ok(client_follower.get("x")?.is_none()))?;

    client_leader.put("x", "45")?;
    assert_eventually(|| Ok(client_follower.get("x")? == Some(b"45".to_vec())))?;

    client_leader.delete("x")?;
    assert_eventually(|| Ok(client_follower.get("x")?.is_none()))?;

    client_leader.put("x", "46")?;
    assert_eventually(|| Ok(client_follower.get("x")? == Some(b"46".to_vec())))?;

    client_leader.put("x", "47")?;
    assert_eventually(|| Ok(client_follower.get("x")? == Some(b"47".to_vec())))?;

    client_leader.put("x", "48")?;
    assert_eventually(|| Ok(client_follower.get("x")? == Some(b"48".to_vec())))?;

    Ok(())
}

#[test]
fn follower_rejects_writes() -> anyhow::Result<()> {
    let leader = TestNode::start_leader()?;
    let follower = leader.start_follower()?;
    let client_leader = Client::new(leader.addr);
    let client_follower = Client::new(follower.addr);

    client_leader.put("x", "41")?;

    let err = client_follower.put("x", "42").unwrap_err();
    assert_eq!(err.kind(), io::ErrorKind::Other);
    assert_eq!(err.to_string(), "Follower node is read-only");
    assert_eventually(|| Ok(client_follower.get("x")? == Some(b"41".to_vec())))?;

    let err = client_follower.delete("x").unwrap_err();
    assert_eq!(err.kind(), io::ErrorKind::Other);
    assert_eq!(err.to_string(), "Follower node is read-only");
    assert_eventually(|| Ok(client_follower.get("x")? == Some(b"41".to_vec())))?;

    Ok(())
}

#[test]
fn leader_continues_serving_after_follower_disconnects() -> anyhow::Result<()> {
    let leader = TestNode::start_leader()?;
    let follower = leader.start_follower()?;
    let client_leader = Client::new(leader.addr);

    client_leader.put("x", "42")?;

    drop(follower);

    assert_eq!(client_leader.get("x")?, Some(b"42".to_vec()));

    client_leader.put("x", "43")?;
    assert_eq!(client_leader.get("x")?, Some(b"43".to_vec()));
    Ok(())
}

#[test]
fn follower_disconnect_does_not_affect_other_followers() -> anyhow::Result<()> {
    let leader = TestNode::start_leader()?;
    let follower1 = leader.start_follower()?;
    let follower2 = leader.start_follower()?;
    let client_leader = Client::new(leader.addr);
    let client_f2 = Client::new(follower2.addr);

    client_leader.put("x", "42")?;

    drop(follower1);

    assert_eventually(|| Ok(client_f2.get("x")? == Some(b"42".to_vec())))?;

    client_leader.put("x", "43")?;
    assert_eventually(|| Ok(client_f2.get("x")? == Some(b"43".to_vec())))?;

    Ok(())
}

#[test]
fn follower_exits_when_leader_disconnects() -> anyhow::Result<()> {
    let leader = TestNode::start_leader()?;
    let mut follower = leader.start_follower()?;

    drop(leader);

    assert_eventually(|| follower.has_exited_gracefully())?;

    Ok(())
}
