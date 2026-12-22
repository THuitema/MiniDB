mod storage;

use storage::Storage;
use std::path::PathBuf;
use std::net::SocketAddr;
use clap::{Parser, Subcommand};
#[derive(Parser)]
struct Cli {
    #[command(subcommand)]
    role: Role
}

#[derive(Subcommand)]
enum Role {
    Leader {
        #[arg(short, long)]
        db: PathBuf,

        #[arg(short, long)]
        addr: SocketAddr,
    },
    Follower {
        #[arg(short, long)]
        db: PathBuf,

        #[arg(short, long)]
        addr: SocketAddr,

        #[arg(short, long)]
        leader_addr: SocketAddr
    }
}

fn main() -> anyhow::Result<()> {
    let args = Cli::parse();

    match args.role {
        Role::Leader { db, addr } => {
            println!("Starting leader");
            let db: Storage = Storage::open_or_create(db)?;
        },
        Role::Follower { db, addr, leader_addr } => {
            println!("Starting follower");
            let db: Storage = Storage::open_or_create(db)?;
        }
    }

    Ok(())
}

/*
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