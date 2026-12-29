mod shell;

use clap::{Parser, Subcommand};
use mini_db::{Client, Follower, Leader, Storage};
use shell::run_shell;
use std::net::SocketAddr;
use std::path::PathBuf;

#[derive(Parser)]
struct Cli {
    #[command(subcommand)]
    role: Role,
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
        leader_addr: SocketAddr,
    },
    Client {
        #[arg(short, long)]
        addr: SocketAddr,
    },
}

fn main() -> anyhow::Result<()> {
    let args = Cli::parse();

    match args.role {
        Role::Leader { db, addr } => {
            println!("Starting leader");
            let db: Storage = Storage::open_or_create(db)?;
            let mut leader = Leader::new(db);
            leader.run(addr)?;
        }
        Role::Follower {
            db,
            addr,
            leader_addr,
        } => {
            println!("Starting follower");
            let db: Storage = Storage::open_or_create(db)?;
            let follower = Follower::new(db);
            follower.run(addr, leader_addr)?;
        }
        Role::Client { addr } => {
            let client = Client::new(addr);
            run_shell(client)?;
        }
    }

    Ok(())
}
