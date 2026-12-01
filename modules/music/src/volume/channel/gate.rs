use super::{Action,Answer,Command,MAX_SESSIONS};

/// A second consent fence above native session-instance binding.
/// Successful list/select responses use the outer request revision.
pub struct Gate<R> {
    listing:Option<(R,usize)>,
    selected:Option<(R,bool)>,
}
impl<R> Default for Gate<R> {
    fn default()->Self {Self{listing:None,selected:None}}
}
impl<R:Copy+Eq> Gate<R> {
    pub fn clear(&mut self){*self=Self::default();}
    pub fn admit(&mut self,op:Command<R>)->Option<Action>{
        let action=match op {
            Command::List=>{self.clear();Some(Action::List)}
            Command::Select{listing,index}=>{
                self.selected=None;
                self.listing.filter(|(r,n)|*r==listing && usize::from(index)<*n)
                    .map(|_|Action::Select(index))
            }
            Command::Confirm{selection}=>self.selected.filter(|(r,approved)|*r==selection && !*approved)
                .map(|_|Action::Confirm),
            Command::Status{selection}=>self.selected.filter(|(r,approved)|*r==selection && *approved)
                .map(|_|Action::Status),
            Command::Set{selection,request}=>self.selected.filter(|(r,approved)|*r==selection && *approved)
                .map(|_|Action::Set(request)),
            Command::Clear=>{self.clear();Some(Action::Clear)}
        };
        if action.is_none(){self.clear();}
        action
    }

    pub fn complete(&mut self,id:R,op:Command<R>,answer:&Answer)->bool{
        match (op,answer){
            (_,Answer::Unavailable)=>{self.clear();true}
            (Command::List,Answer::Listed(rows)) if rows.len()<=MAX_SESSIONS=>{
                self.listing=Some((id,rows.len()));true
            }
            (Command::Select{..},Answer::Selected(_))=>{
                self.selected=Some((id,false));true
            }
            (Command::Confirm{selection},Answer::Confirmed(_))=>{
                if self.selected!=Some((selection,false)){self.clear();return false;}
                self.selected=Some((selection,true));true
            }
            (Command::Status{selection},Answer::Status(_)) |
            (Command::Set{selection,..},Answer::Applied(_))=>{
                if self.selected!=Some((selection,true)){self.clear();return false;}
                true
            }
            (Command::Clear,Answer::Cleared)=>{self.clear();true}
            _=>{self.clear();false}
        }
    }
}
