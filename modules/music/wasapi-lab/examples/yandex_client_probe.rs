#[cfg(not(windows))]
fn main() {
    eprintln!("This diagnostic requires Windows 10 version 1809 or later.");
}

#[cfg(windows)]
fn main()->Result<(),Box<dyn std::error::Error>> {
    use akula_music_wasapi_lab::external::{Control, native::Probe};
    use std::io::{self,BufRead,Write};

    println!("Open the official Yandex Music application or https://music.yandex.ru/ first.");
    println!("No automatic app identity detection. Select and verify your intended session.");
    println!("Commands: list | select INDEX | status | play | pause | next | previous | seek MS | quit");
    let mut probe=Probe::open()?;
    let stdin=io::stdin();
    let mut input=stdin.lock();
    loop {
        print!("music> ");io::stdout().flush()?;
        let mut line=String::new();
        if input.read_line(&mut line)?==0 {break;}
        let args=line.split_whitespace().collect::<Vec<_>>();
        if args.first()==Some(&"select") {probe.unselect();}
        let result=match args.as_slice() {
            ["quit"]=>break,
            ["list"]=>probe.list().map(|rows|{
                for (i,app) in rows.iter().enumerate(){println!("{i}: {app:?}");}
                if rows.is_empty(){println!("No media sessions found.");}
            }),
            ["select",i]=>i.parse::<usize>().map_err(|e|Box::new(e) as Box<dyn std::error::Error>)
                .and_then(|i|probe.select(i))
                .map(|s|println!("{s:#?}")),
            ["status"]=>probe.status().map(|s|println!("{s:#?}")),
            ["play"]=>probe.request(Control::Play).map(report),
            ["pause"]=>probe.request(Control::Pause).map(report),
            ["next"]=>probe.request(Control::Next).map(report),
            ["previous"]=>probe.request(Control::Previous).map(report),
            ["seek",ms]=>ms.parse::<u64>().map_err(|e|Box::new(e) as Box<dyn std::error::Error>)
                .and_then(|ms|probe.request(Control::SeekMs(ms))).map(report),
            _=>{println!("Unknown command.");continue;}
        };
        if let Err(e)=result {eprintln!("Request failed: {e}");}
    }
    Ok(())
}
#[cfg(windows)]
fn report(accepted:bool) {
    println!("Command accepted: {accepted}; use status to verify the result.");
}
