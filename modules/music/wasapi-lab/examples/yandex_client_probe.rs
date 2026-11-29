#[cfg(not(windows))]
fn main() {
    eprintln!("This diagnostic requires Windows 10 version 1809 or later.");
}

#[cfg(windows)]
#[path = "yandex_client_probe/console.rs"]
mod console;

#[cfg(windows)]
fn main() -> std::io::Result<()> { console::run() }
