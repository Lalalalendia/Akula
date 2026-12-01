//! Same owner and serial operation budget; independent consent.
use crate::volume::channel::{Action,Answer,Command,Gate};
use super::{Backend,Token};

#[derive(Default)]
pub(super) struct Mixer {
    gate:Gate<Token>,
}
impl Mixer {
    pub(super) fn execute(&mut self,backend:&mut impl Backend,id:Token,command:Command<Token>)->Answer {
        let Some(action)=self.gate.admit(command) else {
            backend.mixer(Action::Clear);return Answer::Unavailable;
        };
        let reply=backend.mixer(action);
        if !self.gate.complete(id,command,&reply) || matches!(reply,Answer::Unavailable){
            backend.mixer(Action::Clear);return Answer::Unavailable;
        }
        reply
    }
}
