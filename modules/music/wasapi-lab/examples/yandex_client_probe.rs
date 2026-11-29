#[cfg(not(windows))]
fn main() {
    eprintln!("This diagnostic requires Windows 10 version 1809 or later.");
}

#[cfg(windows)]
#[path = "yandex_client_probe/console.rs"]
mod console;

#[cfg(windows)]
fn main() -> std::io::Result<()> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    if args.is_empty() { return console::run(); }
    if args.len() == 1 && args[0] == "--help" {
        println!("Akula music compatibility witness (Windows x64)");
        println!("Run without arguments. Sign in only in the official music player.");
        println!("Commands: list | select INDEX | confirm | status | play | pause | next | previous | seek MS | quit");
        return Ok(());
    }
    Err(std::io::Error::other("Unknown arguments; use --help"))
}
