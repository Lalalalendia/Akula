use super::{Page,Start,Job,POLL};
use masonry::{core::NewWidget,widgets::Flex};
use std::time::Instant;

impl Page{
    pub(in super::super::super) fn open()->(NewWidget<Flex>,Self){
        let mut page=Self::empty();
        page.start(Start::Restore);
        (page.build(),page)
    }
    pub(super) fn start(&mut self,mode:Start){
        self.reset();
        match Job::start(mode){
            Ok(job)=>{
                self.job=Some(job);self.due=Some(Instant::now()+POLL);
                self.message=match mode{Start::Restore=>"musicNative.restoring",Start::Login=>"musicNative.gettingCode",Start::Forget=>"musicNative.forgetting"};
            }
            Err(())=>self.message="musicNative.busy",
        }
    }
}
