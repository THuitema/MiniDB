use std::io::{self, Write};
use crate::Client;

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

        let args: Vec<&str> = input.split_whitespace().collect();

        match args.as_slice() {
            ["get", key] => {
                match client.get(*key) {
                    Ok(Some(value)) => println!("{}", String::from_utf8_lossy(&value)),
                    Ok(None) => println!("(not found)"),
                    Err(e) => eprintln!("Error: {e}")
                }
            },
            ["put", key, value] => {
                match client.put(*key, *value) {
                    Ok(()) => println!("OK"),
                    Err(e) => eprintln!("Error: {e}")
                }
            }
            ["delete", key] => {
                match client.delete(*key) {
                    Ok(Some(value)) => println!("{}", String::from_utf8_lossy(&value)),
                    Ok(None) => println!("(not found)"),
                    Err(e) => eprintln!("Error: {e}")
                }
            }
            ["exit"] | ["quit"] => break,
            [] => continue,
            _ => println!("Invalid command. Usage: get [KEY], put [KEY] [VALUE], delete [KEY], exit, quit."),
        }
    }
    Ok(())
}
