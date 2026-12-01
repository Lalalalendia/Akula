//! Strictly bounded and independently tagged audio-session mixer fields.
use super::{Decoder,id,string,invalid};
use crate::volume::{Level,Request,Status,MAX_SESSIONS,channel::{Command,Answer,Row}};
use std::io;

fn check_index(index:u8)->io::Result<u8>{
    if usize::from(index)>=MAX_SESSIONS{return Err(invalid("invalid mixer row index"));}
    Ok(index)
}
impl Decoder<'_> {
    fn level(&mut self)->io::Result<Level>{
        Level::new(self.byte()?).ok_or_else(||invalid("invalid mixer level"))
    }
    fn mixer_status(&mut self)->io::Result<Status>{
        Ok(Status{level:self.level()?,muted:self.boolean()?})
    }
    pub(in super::super) fn mixer_command(&mut self)->io::Result<Command<u64>>{
        Ok(match self.byte()? {
            0=>Command::List,
            1=>Command::Select{listing:self.id()?,index:check_index(self.byte()?)?},
            2=>Command::Confirm{selection:self.id()?},
            3=>Command::Status{selection:self.id()?},
            4=>Command::Set{selection:self.id()?,request:Request::Level(self.level()?)},
            5=>Command::Set{selection:self.id()?,request:Request::Mute(self.boolean()?)},
            6=>Command::Clear,
            _=>return Err(invalid("unknown mixer command")),
        })
    }
    fn mixer_rows(&mut self)->io::Result<Vec<Row>>{
        let n=usize::from(self.byte()?);
        if n>MAX_SESSIONS{return Err(invalid("oversized mixer listing"));}
        let mut rows=Vec::with_capacity(n);
        for _ in 0..n {
            let label=self.string()?;
            let pid=if self.boolean()? {
                let value=u32::from_le_bytes(self.array()?);
                if value==0{return Err(invalid("zero mixer process hint"));}
                Some(value)
            }else{None};
            let status=if self.boolean()?{Some(self.mixer_status()?)}else{None};
            rows.push(Row{label,pid,status});
        }
        Ok(rows)
    }
    pub(in super::super) fn mixer_answer(&mut self)->io::Result<Answer>{
        Ok(match self.byte()?{
            0=>Answer::Listed(self.mixer_rows()?),
            1=>Answer::Selected(self.mixer_status()?),
            2=>Answer::Confirmed(self.mixer_status()?),
            3=>Answer::Status(self.mixer_status()?),
            4=>Answer::Applied(self.mixer_status()?),
            5=>Answer::Cleared,
            6=>Answer::Unavailable,
            _=>return Err(invalid("unknown mixer answer")),
        })
    }
}
pub(in super::super) fn write_mixer_command(out:&mut Vec<u8>,command:Command<u64>)->io::Result<()>{
    match command {
        Command::List=>out.push(0),
        Command::Select{listing,index}=>{out.push(1);id(out,listing)?;out.push(check_index(index)?);}
        Command::Confirm{selection}=>{out.push(2);id(out,selection)?;}
        Command::Status{selection}=>{out.push(3);id(out,selection)?;}
        Command::Set{selection,request:Request::Level(level)}=>{
            out.push(4);id(out,selection)?;out.push(level.percent());
        }
        Command::Set{selection,request:Request::Mute(mute)}=>{
            out.push(5);id(out,selection)?;out.push(u8::from(mute));
        }
        Command::Clear=>out.push(6),
    }
    Ok(())
}
fn status(out:&mut Vec<u8>,value:Status){out.extend([value.level.percent(),u8::from(value.muted)]);}
pub(in super::super) fn write_mixer_answer(out:&mut Vec<u8>,answer:&Answer)->io::Result<()>{
    match answer {
        Answer::Listed(rows)=>{
            if rows.len()>MAX_SESSIONS{return Err(invalid("oversized mixer listing"));}
            out.extend([0,rows.len() as u8]);
            for row in rows {
                string(out,&row.label)?;
                match row.pid {
                    Some(0)=>return Err(invalid("zero mixer process hint")),
                    Some(pid)=>{out.push(1);out.extend(pid.to_le_bytes());}
                    None=>out.push(0),
                }
                if let Some(value)=row.status {out.push(1);status(out,value);}
                else {out.push(0);}
            }
        }
        Answer::Selected(value)=>{out.push(1);status(out,*value);}
        Answer::Confirmed(value)=>{out.push(2);status(out,*value);}
        Answer::Status(value)=>{out.push(3);status(out,*value);}
        Answer::Applied(value)=>{out.push(4);status(out,*value);}
        Answer::Cleared=>out.push(5),
        Answer::Unavailable=>out.push(6),
    }
    Ok(())
}
