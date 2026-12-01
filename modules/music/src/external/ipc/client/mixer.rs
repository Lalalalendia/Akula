use super::{Client,ClientError,Revision,Command as WireCommand,Response as WireResponse};
use crate::volume::channel::{Command,Answer};
use std::io::{Read,Write};

impl<R:Read,W:Write> Client<R,W> {
    /// Media and mixer selections have disjoint revisions and consent.
    /// A valid unavailable answer does not terminate the media connection.
    pub fn mixer(&mut self,command:Command<Revision>)->Result<(Revision,Answer),ClientError>{
        self.check_open()?;
        if self.mixer.admit(command).is_none(){return Err(ClientError::Stale);}
        let reply=self.exchange(WireCommand::Mixer(command.map(|revision|revision.request)));
        let (revision,answer)=match reply {
            Ok((revision,WireResponse::Mixer(answer)))=>(revision,answer),
            Ok(_)=>return self.terminate(ClientError::Protocol),
            Err(error)=>{self.mixer.clear();return Err(error);}
        };
        if !self.mixer.complete(revision,command,&answer){return self.terminate(ClientError::Protocol);}
        Ok((revision,answer))
    }
}
