use akula_music_wasapi_lab::external::{Control,worker::{ExternalWorker,Operation,Phase,Response,Token,WorkerError}};
use std::{io::{self,BufRead,Write},thread,time::Duration};

fn error(e:WorkerError)->io::Error {io::Error::other(format!("{e:?}"))}

pub(super) fn run()->io::Result<()> {
    println!("Open the official Yandex Music application or https://music.yandex.ru/ first.");
    println!("Select and verify your intended session; an app ID is not a website identity.");
    println!("Commands: list | select INDEX | status | play | pause | next | previous | seek MS | quit");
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
    loop {
        print!("music> ");io::stdout().flush()?;
        let mut line=String::new();
        if input.read_line(&mut line)?==0 {break}
        let args=line.split_whitespace().collect::<Vec<_>>();
        if args.as_slice()==["quit"] {break}
        if args.first()==Some(&"list") {listing=None;selection=None;}
        if args.first()==Some(&"select") {selection=None;}
        let Some(op)=operation(&args,listing,selection) else {
            println!("Unknown or unavailable command. List and select a session first.");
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
            Ok(Response::Selected{selection:token,status})=>{selection=Some(token);println!("{status:#?}");}
            Ok(Response::Status(status))=>println!("{status:#?}"),
            Ok(Response::Accepted(accepted))=>println!("Command accepted: {accepted}; use status to verify."),
            Ok(Response::Cleared)=>selection=None,
            Err(e)=>{selection=None;eprintln!("Request failed: {e:?}. Re-select the session.");}
        }
    }
    worker.stop();
    Ok(())
}

fn operation(args:&[&str],listing:Option<Token>,selection:Option<Token>)->Option<Operation>{
    Some(match args {
        ["list"]=>Operation::List,
        ["select",i]=>Operation::Select{listing:listing?,index:i.parse().ok()?},
        ["status"]=>Operation::Status{selection:selection?},
        ["play"]=>Operation::Control{selection:selection?,command:Control::Play},
        ["pause"]=>Operation::Control{selection:selection?,command:Control::Pause},
        ["next"]=>Operation::Control{selection:selection?,command:Control::Next},
        ["previous"]=>Operation::Control{selection:selection?,command:Control::Previous},
        ["seek",ms]=>Operation::Control{selection:selection?,command:Control::SeekMs(ms.parse().ok()?)},
        _=>return None,
    })
}
