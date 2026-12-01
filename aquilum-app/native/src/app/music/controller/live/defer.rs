use super::Controller;
use std::time::Instant;

impl Controller {
    /// Postpone only independent display reads while a mounted control owns
    /// the pointer. Never postpone a native reply, recovery or recording.
    pub(in super::super::super) fn defer_live(&mut self,now:Instant){
        if self.live.due.is_some_and(|at|at<=now) && self.model.idle(){
            self.live.due=Some(now+std::time::Duration::from_millis(100));
        }
    }
}
