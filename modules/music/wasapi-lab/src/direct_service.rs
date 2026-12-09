//! Direct playback uses the same pinned helper and private pipe as v5.
//! No external player, credentials, network requests or provider parsing here.
use crate::{direct_player::{DirectPlayer,DirectError},output_worker::OutputPhase};
use akula_music::{TrackKey,playback::Track,direct_ipc::{self,Command,Phase,Status}};
use akula_music::external::worker::{Backend,Fault};
use std::{io::{self,Read,Write},num::NonZeroU64,path::PathBuf,time::{Duration,Instant}};

pub(crate) fn route<B:Backend>(input:&mut impl Read,output:&mut impl Write,open:impl FnOnce()->Result<B,Fault>)->io::Result<()>{
    let mut magic=[0;4];
    match input.read_exact(&mut magic[..1]){
        Ok(())=>{},Err(e) if e.kind()==io::ErrorKind::UnexpectedEof=>return Ok(()),Err(e)=>return Err(e),
    }
    input.read_exact(&mut magic[1..])?;
    if magic==direct_ipc::MAGIC{serve(input,output)}
    else{akula_music::external::worker::service::serve(&mut magic.as_slice().chain(input),output,open)}
}
fn failed()->io::Error{io::Error::other("direct playback failed")}
fn serve(input:&mut impl Read,output:&mut impl Write)->io::Result<()>{
    let source=direct_ipc::read_source(input)?;
    let path=PathBuf::from(source.path);
    // MediaDecoder independently validates absolute local disk paths and formats.
    if !path.is_absolute() || path.extension().and_then(|e|e.to_str())!=Some("mp3"){
        return Err(failed());
    }
    let track=Track::new(TrackKey::new("direct","one").map_err(|_|failed())?,source.duration_ms)
        .map_err(|_|failed())?;
    let mut player=DirectPlayer::start_local(NonZeroU64::new(1).unwrap(),track,path).map_err(|_|failed())?;
    let mut command=Command::Status;
    loop{
        let accepted=apply_command(&mut player,command)?;
        let s=command_status(&mut player,command,accepted)?;
        direct_ipc::write_status(output,s)?;
        if s.joined{return Ok(());}
        match direct_ipc::read_command(input)?{
            Some(next)=>command=next,None=>{player.stop();return Ok(());}
        }
    }
}
fn apply_command(player:&mut DirectPlayer,command:Command)->io::Result<bool>{
    let accepted=match command{
        Command::Status=>Ok(()),Command::Pause=>player.set_paused(true),
        Command::Resume=>player.set_paused(false),Command::Seek(ms)=>player.seek(ms),
        Command::Stop=>{player.stop();Ok(())}
    };
    Ok(match accepted{
        Ok(())=>true,Err(DirectError::NotReady|DirectError::Domain(_))=>false,Err(_)=>return Err(failed()),
    })
}

fn command_status(player:&mut DirectPlayer,command:Command,accepted:bool)->io::Result<Status>{
    Ok(if command==Command::Stop {
        let end=Instant::now()+Duration::from_secs(3);
        loop{
            let s=snapshot(player,accepted)?;
            if s.joined{break s;}
            if Instant::now()>=end{return Err(failed());}
            std::thread::sleep(Duration::from_millis(10));
        }
    }else{snapshot(player,accepted)?})
}

fn snapshot(player:&mut DirectPlayer,accepted:bool)->io::Result<Status>{
    let Some(s)=player.poll().map_err(|_|failed())? else{
        return Ok(Status{phase:Phase::Loading,accepted,pending:true,joined:false,position_ms:0,listened_ms:0});
    };
    let phase=match s.output.phase{
        OutputPhase::Playing=>Phase::Playing,OutputPhase::Paused=>Phase::Paused,
        OutputPhase::Ended=>Phase::Ended,OutputPhase::Stopped=>Phase::Stopped,
        OutputPhase::Failed(_)|OutputPhase::DeviceLost=>Phase::Failed,
        _=>Phase::Loading,
    };
    if s.output.phase==OutputPhase::DeviceLost{player.stop();}
    Ok(Status{phase,accepted,pending:s.pending,joined:s.joined,
        position_ms:s.position_ms,listened_ms:s.output.listened_ms})
}
