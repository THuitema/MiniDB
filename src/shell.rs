use crate::Client;
use std::io::{self, Write};

enum Command<'a> {
    Get(&'a str),
    Put(&'a str, &'a str),
    Delete(&'a str),
    Exit,
    Empty,
}

fn parse_command(input: &str) -> Result<Command<'_>, &'static str> {
    let args: Vec<&str> = input.split_whitespace().collect();

    match args.as_slice() {
        ["get", key] => Ok(Command::Get(*key)),
        ["put", key, value] => Ok(Command::Put(*key, *value)),
        ["delete", key] => Ok(Command::Delete(*key)),
        ["exit"] | ["quit"] => Ok(Command::Exit),
        [] => Ok(Command::Empty),
        _ => Err("Invalid command. Usage: get [KEY], put [KEY] [VALUE], delete [KEY], exit, quit."),
    }
}

pub fn run_shell(client: Client) -> io::Result<()> {
    let mut input = String::new();

    loop {
        print!("mini-db> ");
        io::stdout().flush()?;

        input.clear();

        // CTRL-D to quit
        if io::stdin().read_line(&mut input)? == 0 {
            break;
        }

        match parse_command(&input) {
            Ok(Command::Get(key)) => match client.get(key) {
                Ok(Some(value)) => println!("{}", String::from_utf8_lossy(&value)),
                Ok(None) => println!("(not found)"),
                Err(e) => eprintln!("Error: {e}"),
            },
            Ok(Command::Put(key, value)) => match client.put(key, value) {
                Ok(()) => println!("OK"),
                Err(e) => eprintln!("Error: {e}"),
            },
            Ok(Command::Delete(key)) => match client.delete(key) {
                Ok(Some(value)) => println!("{}", String::from_utf8_lossy(&value)),
                Ok(None) => println!("(not found)"),
                Err(e) => eprintln!("Error: {e}"),
            },
            Ok(Command::Exit) => break,
            Ok(Command::Empty) => continue,
            Err(e) => println!("{e}"),
        }
    }
    Ok(())
}
