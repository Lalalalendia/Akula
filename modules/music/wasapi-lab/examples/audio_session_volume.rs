//! Manual owner-machine diagnostic, independent of the installed player.
#[cfg(not(windows))]
fn main(){eprintln!("Windows Core Audio is required.");}

#[cfg(windows)]
fn main()->Result<(),Box<dyn std::error::Error>>{
    use akula_music::volume::{Level,Request};
    use akula_music_wasapi_lab::volume::Probe;
    use std::io::{self,BufRead,Write};

    println!("Select an audio session separately from the media player.");
    println!("A browser or shared session may include other sounds; labels and PIDs are hints.");
    println!("list | select INDEX | confirm | status | volume 0..100 | mute on/off | quit");
    let mut probe=Probe::open()?;
    let (mut listing,mut selection,mut approved)=(None,None,false);
    let stdin=io::stdin();let mut input=stdin.lock();
    loop {
        print!("volume> ");io::stdout().flush()?;
        let mut line=String::new();
        if input.read_line(&mut line)?==0{break;}
        let args=line.split_whitespace().collect::<Vec<_>>();
        let result=match args.as_slice(){
            ["quit"]=>break,
            ["list"]=>{
                listing=None;selection=None;approved=false;
                probe.list().map(|(revision,rows)|{
                    listing=Some(revision);
                    for (i,row) in rows.iter().enumerate(){
                        println!("{i}: {:?} PID {:?} {:?}",row.label,row.pid,row.status);
                    }
                })
            }
            ["select",index]=>{
                selection=None;approved=false;
                match listing.zip(index.parse::<usize>().ok()){
                    Some((revision,index))=>probe.select(revision,index).map(|(s,status)|{
                        selection=Some(s);println!("{status:?}; verify in Windows Volume Mixer, then confirm.");
                    }),
                    None=>{println!("List first and choose an exact row.");continue;}
                }
            }
            ["confirm"] if selection.is_some() && !approved=>
                probe.confirm(selection.unwrap()).map(|status|{approved=true;println!("{status:?}");}),
            ["status"] if approved=>probe.status(selection.unwrap()).map(|status|println!("{status:?}")),
            ["volume",value] if approved=>{
                let Some(level)=value.parse::<u8>().ok().and_then(Level::new) else{
                    println!("Use an integer between 0 and 100.");continue;
                };
                probe.request(selection.unwrap(),Request::Level(level)).map(|status|println!("{status:?}"))
            }
            ["mute",value] if approved && matches!(*value,"on"|"off")=>
                probe.request(selection.unwrap(),Request::Mute(*value=="on")).map(|status|println!("{status:?}")),
            _=>{println!("List, select and confirm the intended audio session first.");continue;}
        };
        if let Err(error)=result{
            println!("Failed: {error}. No retry. List and select again.");
            listing=None;selection=None;approved=false;
        }
    }
    Ok(())
}
