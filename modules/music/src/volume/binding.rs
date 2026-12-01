use super::{Error,Identity,MAX_SESSIONS};

/// Revisions are scoped to this owner. A new helper/owner must not receive
/// any previously admitted request. No name or process-id fallback.
#[derive(Default)]
pub struct Binding {
    revision:u64,
    listing:Option<(u64,Vec<Identity>)>,
    selection:Option<(u64,Identity)>,
    confirmed:bool,
}
impl Binding {
    fn next(&mut self)->Result<u64,Error> {
        self.revision=self.revision.checked_add(1).ok_or(Error::Exhausted)?;
        Ok(self.revision)
    }
    pub fn clear(&mut self) {
        self.listing=None;self.selection=None;self.confirmed=false;
    }
    pub fn revoke(&mut self) {self.selection=None;self.confirmed=false;}

    pub fn list(&mut self,rows:Vec<Identity>)->Result<u64,Error> {
        self.clear();
        if rows.len()>MAX_SESSIONS{return Err(Error::TooMany);}
        if rows.iter().enumerate().any(|(i,id)|rows[..i].contains(id)){
            return Err(Error::Ambiguous);
        }
        let revision=self.next()?;
        self.listing=Some((revision,rows));
        Ok(revision)
    }

    pub fn select(&mut self,listing:u64,index:usize)->Result<u64,Error> {
        self.revoke();
        let (revision,rows)=self.listing.as_ref().ok_or(Error::Stale)?;
        if *revision!=listing{return Err(Error::Stale);}
        let id=rows.get(index).ok_or(Error::InvalidSelection)?.clone();
        let revision=self.next()?;
        self.selection=Some((revision,id));
        Ok(revision)
    }

    /// Return the exact current enumeration index; duplicate and missing
    /// identities fail closed and revoke authorization.
    pub fn resolve(&mut self,selection:u64,live:&[Identity],require_confirmed:bool)->Result<usize,Error> {
        let result=(||{
            if live.len()>MAX_SESSIONS{return Err(Error::TooMany);}
            let (revision,id)=self.selection.as_ref().ok_or(Error::Stale)?;
            if *revision!=selection{return Err(Error::Stale);}
            if require_confirmed && !self.confirmed{return Err(Error::Unconfirmed);}
            let mut matches=live.iter().enumerate().filter(|(_,other)|*other==id);
            let (index,_)=matches.next().ok_or(Error::Stale)?;
            if matches.next().is_some(){return Err(Error::Ambiguous);}
            Ok(index)
        })();
        if result.is_err(){self.revoke();}
        result
    }

    pub fn confirm(&mut self,selection:u64,live:&[Identity])->Result<usize,Error> {
        if self.confirmed{return Err(Error::Stale);}
        let index=self.resolve(selection,live,false)?;
        self.confirmed=true;
        Ok(index)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn id(device:&str,session:&str)->Identity {
        Identity::new(device.into(),session.into()).unwrap()
    }
    #[test]
    fn reorder_exact_instance_and_explicit_confirmation() {
        let a=id("speaker","a");let b=id("speaker","b");
        let mut binding=Binding::default();
        let l=binding.list(vec![a.clone(),b.clone()]).unwrap();
        let s=binding.select(l,1).unwrap();
        let live=[b.clone(),a.clone()];
        assert_eq!(binding.resolve(s,&live,false),Ok(0));
        assert_eq!(binding.resolve(s,&live,true),Err(Error::Unconfirmed));
        let s=binding.select(l,1).unwrap();
        assert_eq!(binding.confirm(s,&live),Ok(0));
        assert_eq!(binding.resolve(s,&[a.clone(),b.clone()],true),Ok(1));
        assert_eq!(binding.resolve(s,&[a.clone(),id("headphones","b")],true),Err(Error::Stale));
        assert_eq!(binding.resolve(s,&live,true),Err(Error::Stale));
    }
    #[test]
    fn relist_duplicates_invalid_indices_and_new_instances_revoke() {
        let a=id("device","a");
        let b=id("device","b");
        let mut binding=Binding::default();
        let l=binding.list(vec![a.clone()]).unwrap();
        let s=binding.select(l,0).unwrap();
        binding.confirm(s,&[a.clone()]).unwrap();
        assert_eq!(binding.resolve(s,&[a.clone(),a.clone()],true),Err(Error::Ambiguous));
        let s=binding.select(l,0).unwrap();
        assert_eq!(binding.confirm(s,&[b.clone()]),Err(Error::Stale));
        assert_eq!(binding.list(vec![a.clone(),a.clone()]),Err(Error::Ambiguous));
        assert_eq!(binding.select(l,0),Err(Error::Stale));
        assert_eq!(binding.list(vec![a.clone();MAX_SESSIONS+1]),Err(Error::TooMany));
        let l2=binding.list(vec![b.clone()]).unwrap();
        assert_ne!(l,l2);
        assert_eq!(binding.select(l2,1),Err(Error::InvalidSelection));
        let s2=binding.select(l2,0).unwrap();
        assert_eq!(binding.confirm(s2,&[b.clone()]),Ok(0));
        binding.clear();
        assert_eq!(binding.resolve(s2,&[b],true),Err(Error::Stale));
    }
}
