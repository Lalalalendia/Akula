//! Owner-machine manual diagnostic; not installed or used by the app.
#[cfg(not(windows))]
fn main() {
    eprintln!("Windows 10 1809 or later is required.");
}

#[cfg(windows)]
fn main()->Result<(),Box<dyn std::error::Error>> {
    windows_probe::run()
}

#[cfg(windows)]
mod windows_probe {
    use akula_music_wasapi_lab::external::{
        modes::{ModeRequest,RepeatMode},native::Probe,
    };
    use std::io::{self,BufRead,Write};

    fn request(words:&[&str])->Option<ModeRequest> {
        Some(match words {
            ["shuffle","on"]=>ModeRequest::Shuffle(true),
            ["shuffle","off"]=>ModeRequest::Shuffle(false),
            ["repeat","off"]=>ModeRequest::Repeat(RepeatMode::Off),
            ["repeat","track"]=>ModeRequest::Repeat(RepeatMode::Track),
            ["repeat","list"]=>ModeRequest::Repeat(RepeatMode::List),
            _=>return None,
        })
    }

    pub(super) fn run()->Result<(),Box<dyn std::error::Error>> {
        println!("Start the intended player. App IDs are not website identities.");
        println!("list | select INDEX | confirm | modes | shuffle on/off | repeat off/track/list | quit");
        let mut probe=Probe::open()?;
        let mut selected=false;
        let mut approved=false;
        let stdin=io::stdin();
        let mut input=stdin.lock();
        loop {
            print!("modes> ");io::stdout().flush()?;
            let mut line=String::new();
            if input.read_line(&mut line)?==0 {break;}
            let words=line.split_whitespace().collect::<Vec<_>>();
            match words.as_slice() {
                ["quit"]=>break,
                ["list"]=>{
                    selected=false;approved=false;
                    match probe.list() {
                        Ok(names)=>for (index,name) in names.iter().enumerate(){println!("{index}: {name:?}");},
                        Err(error)=>println!("List failed: {error}"),
                    }
                }
                ["select",index]=>{
                    selected=false;approved=false;probe.unselect();
                    if let Ok(index)=index.parse::<usize>() {
                        match probe.select(index) {
                            Ok(status)=>{
                                println!("source={:?}, track={:?}, artist={:?}, album={:?}",
                                    status.source,status.title,status.artist,status.album);
                                selected=true;
                                println!("Verify the intended session, then type confirm.");
                            }
                            Err(error)=>println!("Selection failed: {error}"),
                        }
                    }
                }
                ["confirm"] if selected=>{
                    match probe.status() {
                        Ok(status)=>{
                            println!("source={:?}, track={:?}, artist={:?}",status.source,status.title,status.artist);
                            approved=true;
                        }
                        Err(_)=>{selected=false;approved=false;probe.unselect();}
                    }
                }
                ["modes"] if approved=>{
                    match probe.playback_modes() {
                        Ok(modes)=>println!("{modes:?}"),
                        Err(error)=>{
                            println!("Read failed: {error}");
                            selected=false;approved=false;probe.unselect();
                        }
                    }
                }
                _ if approved && request(&words).is_some()=>{
                    match probe.request_mode(request(&words).unwrap()) {
                        Ok(accepted)=>{
                            println!("Accepted: {accepted}; verify actual state in the player.");
                            match probe.playback_modes() {
                                Ok(modes)=>println!("{modes:?}"),
                                Err(_)=>{selected=false;approved=false;probe.unselect();}
                            }
                        }
                        Err(error)=>{
                            println!("Request refused or failed: {error}; select again. No retry.");
                            selected=false;approved=false;probe.unselect();
                        }
                    }
                }
                _=>println!("List, select and confirm the intended player first; use an exact command."),
            }
        }
        Ok(())
    }
}
