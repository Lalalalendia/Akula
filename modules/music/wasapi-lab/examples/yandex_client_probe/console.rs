use akula_music_wasapi_lab::external::{Control,worker::{ExternalWorker,Operation,Phase,Response,Token,WorkerError}};
use std::{io::{self,BufRead,Write},thread,time::Duration};

fn error(e:WorkerError)->io::Error {io::Error::other(format!("{e:?}"))}

pub(super) fn run()->io::Result<()> {
    println!("Open the official Yandex Music application or https://music.yandex.ru/ first.");
    println!("Select and verify your intended session; an app ID is not a website identity.");
    println!("Commands: list | select INDEX | confirm | status | play | pause | next | previous | seek MS | quit");
    let mut worker=ExternalWorker::start_native().map_err(error)?;
    loop {
        match worker.phase() {
            Phase::Ready=>break,
            Phase::Opening=>thread::sleep(Duration::from_millis(10)),
            _=>return Err(io::Error::other("Could not open Windows media controls")),
        }
    }
    let stdin=io::stdin();
    let mut input=stdin.lock();
    let mut listing=None;
    let mut selection=None;
    let mut confirmed=None;
    loop {
        print!("music> ");io::stdout().flush()?;
        let mut line=String::new();
        if input.read_line(&mut line)?==0 {break}
        let args=line.split_whitespace().collect::<Vec<_>>();
        if args.as_slice()==["quit"] {break}
        if args.first()==Some(&"list") {listing=None;selection=None;confirmed=None;}
        if args.first()==Some(&"select") {selection=None;confirmed=None;}
        let Some(op)=operation(&args,listing,selection,confirmed) else {
            println!("Unknown or unavailable command. List, select, verify and confirm a session first.");
            continue
        };
        let request=worker.submit(op).map_err(error)?;
        let reply=loop {
            if let Some(reply)=worker.poll().map_err(error)? {break reply}
            thread::sleep(Duration::from_millis(10));
        };
        if reply.request!=request {return Err(io::Error::other("Mismatched reply"))}
        match reply.result {
            Ok(Response::Listed{listing:token,names})=>{
                listing=Some(token);
                for (i,name) in names.iter().enumerate(){println!("{i}: {name:?}");}
                if names.is_empty(){println!("No media sessions found.");}
            }
            Ok(Response::Selected{selection:token,status})=>{
                selection=Some(token);confirmed=None;println!("{status:#?}");
                println!("Verify the intended session, then type confirm.");
            }
            Ok(Response::Confirmed)=>{
                let Operation::Confirm{selection:token}=op else {
                    return Err(io::Error::other("Unexpected confirmation"));
                };
                if selection!=Some(token) {return Err(io::Error::other("Stale confirmation"));}
                confirmed=Some(token);
                println!("Session confirmed.");
            }
            Ok(Response::Status(status))=>println!("{status:#?}"),
            Ok(Response::Accepted(accepted))=>println!("Command accepted: {accepted}; use status to verify."),
            Ok(Response::Cleared)=>{selection=None;confirmed=None;} Ok(Response::Mixer(_))=>return Err(io::Error::other("Unexpected mixer reply")),
            Err(e)=>{selection=None;confirmed=None;eprintln!("Request failed: {e:?}. Re-select the session.");}
        }
    }
    worker.stop();
    Ok(())
}

fn operation(args:&[&str],listing:Option<Token>,selection:Option<Token>,confirmed:Option<Token>)->Option<Operation>{
    let approved=confirmed.filter(|token|Some(*token)==selection);
    Some(match args {
        ["list"]=>Operation::List,
        ["select",i]=>Operation::Select{listing:listing?,index:i.parse().ok()?},
        ["confirm"]=>Operation::Confirm{selection:selection?},
        ["status"]=>Operation::Status{selection:approved?},
        ["play"]=>Operation::Control{selection:approved?,command:Control::Play},
        ["pause"]=>Operation::Control{selection:approved?,command:Control::Pause},
        ["next"]=>Operation::Control{selection:approved?,command:Control::Next},
        ["previous"]=>Operation::Control{selection:approved?,command:Control::Previous},
        ["seek",ms]=>Operation::Control{selection:approved?,command:Control::SeekMs(ms.parse().ok()?)},
        _=>return None,
    })
}
