use mini_db::Storage;
use mini_db::replication::{Leader, Follower};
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
        leader_addr: SocketAddr
    }
}

fn main() -> anyhow::Result<()> {
    let args = Cli::parse();

    match args.role {
        Role::Leader { db, addr } => {
            println!("Starting leader");
            let db: Storage = Storage::open_or_create(db)?;
            let mut leader = Leader::new(db);
            leader.run(addr)?;
        },
        Role::Follower { db, leader_addr } => {
            println!("Starting follower");
            let db: Storage = Storage::open_or_create(db)?;
            let mut follower = Follower::new(db);
            follower.run(leader_addr)?;
        }
    }

    Ok(())
}

/*
Follower:
1. Open or create its DB
2. Connect to leader
3. Send a subscribe message
4. Wait for incoming messages from leader
*/