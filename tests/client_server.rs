pub mod common;

use common::TestNode;
use mini_db::Client;

#[test]
fn client_can_put_get_and_delete() -> anyhow::Result<()> {
    let leader = TestNode::start_leader()?;
    let client = Client::new(leader.addr);

    client.put("x", "42")?;
    assert_eq!(client.get("x")?, Some(b"42".to_vec()));
    assert_eq!(client.delete("x")?, Some(b"42".to_vec()));
    assert_eq!(client.get("x")?, None);
    Ok(())
}

#[test]
fn data_survives_leader_restart() -> anyhow::Result<()> {
    let mut leader = TestNode::start_leader()?;
    let client = Client::new(leader.addr);

    client.put("x", "42")?;
    leader.restart()?;
    assert_eq!(client.get("x")?, Some(b"42".to_vec()));

    Ok(())
}

#[test]
fn multiple_clients_can_put_get_and_delete() -> anyhow::Result<()> {
    let leader = TestNode::start_leader()?;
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
