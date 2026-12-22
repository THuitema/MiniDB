mod storage;

use storage::Storage;
use std::path::PathBuf;
use std::net::{IpAddr, SocketAddr};
use clap::Parser;

#[derive(Parser)]
struct Cli {
    #[arg(short, long)]
    db: PathBuf,

    #[arg(long)]
    ip: IpAddr,

    #[arg(long)]
    port: u16,

    #[arg(long, requires = "leader_port")]
    leader_ip: Option<IpAddr>,

    #[arg(long, requires = "leader_ip")]
    leader_port: Option<u16>,
}

fn main() -> anyhow::Result<()> {
    let args = Cli::parse();
    let addr = SocketAddr::new(args.ip, args.port);

    let db: Storage = Storage::open_or_create(args.db)?;

    match (args.leader_ip, args.leader_port) {
        (Some(leader_ip), Some(leader_port)) => start_follower(),
        _ => start_leader(),
    }

    Ok(())
}

fn start_leader() {

}

fn start_follower() {

}

/*
Command line args:
--db : file path, required to call Storage::create()
--addr : required, IP:port that this will listen on
--leader : optional, denotes addr of leader node to connect to

Leader:
1. Open or create its DB
2. Start listening on TCP & wait for incoming connections
3. Receive a Subscribe message from a follower --> Register & Retain
4. Continue accepting connections 

Follower:
1. Open or create its DB
2. Connect to leader
3. Send a subscribe message
4. Wait for incoming messages from leader
*/