use super::{Browser,PAGE_SIZE,PREVIOUS_LIMIT,Phase,Request};
use super::super::reports::{Period,calendar};
use akula_music_storage::external::report::history::{Filter,PageRequest,MAX_SEARCH_BYTES};
use chrono::Local;
use std::time::Instant;

impl Browser {
    pub(in super::super) fn edit(&mut self,text:&str)->bool {
        if !self.view.editable(){return false;}
        let invalid=text.len()>MAX_SEARCH_BYTES || text.contains('\0');
        let mut end=text.len().min(MAX_SEARCH_BYTES);
        while !text.is_char_boundary(end){end-=1;}
        self.view.draft=text[..end].replace('\0',"");
        self.view.export=Default::default();
        self.view.invalid=invalid;self.view.dirty=true;true
    }
    pub(in super::super) fn action(&mut self,request:Request,now:Instant)->bool {
        if request==Request::CancelExport {return self.cancel_export();}
        if !self.view.editable(){return false;}
        match request {
            Request::Open=>false,
            Request::Back=>{
                if let Some(r)=self.reader.as_mut(){r.close();}
                self.view.phase=Phase::Closing;self.view.page=None;self.due=Some(now);true
            }
            Request::Period(p) if self.view.period!=p=>{self.view.period=p;self.view.dirty=true;true}
            Request::Field(f) if self.view.field!=f=>{self.view.field=f;self.view.dirty=true;true}
            Request::Search=>{self.first(now);true}
            Request::Next if self.view.navigable()=>{
                let Some(next)=self.view.page.as_ref().and_then(|p|p.next_request()) else{return false;};
                if let Some(current)=self.current.take(){
                    if self.previous.len()==PREVIOUS_LIMIT{self.previous.pop_front();}
                    self.previous.push_back(current);
                }
                self.queue(next,now);true
            }
            Request::Previous if self.view.navigable()=>{
                let Some(previous)=self.previous.pop_back() else{return false;};
                self.queue(previous,now);true
            }
            _=>false,
        }
    }
    pub(super) fn first(&mut self,now:Instant) {
        self.previous.clear();self.current=None;self.view.page=None;
        self.view.previous=false;
        if self.view.invalid{self.view.phase=Phase::Failed;return;}
        let Some(b)=calendar::bounds_at(Local::now()) else{self.view.phase=Phase::Failed;return;};
        let lo=match self.view.period {Period::Day=>b.day_start_ms,Period::Week=>b.week_start_ms,
            Period::Month=>b.month_start_ms,Period::AllTime=>0};
        let filter=Filter{lo_ms:lo,hi_ms:b.end_ms,source:None,field:self.view.field,search:self.view.draft.clone()};
        match PageRequest::first(filter,PAGE_SIZE) {
            Ok(request)=>self.queue(request,now),
            Err(_)=>self.view.phase=Phase::Failed,
        }
    }
    fn queue(&mut self,request:PageRequest,now:Instant) {
        self.current=Some(request.clone());self.pending=Some(request);
        self.view.phase=Phase::Loading;self.view.page=None;
        self.view.export=Default::default();self.view.dirty=false;self.view.previous=false;self.due=Some(now);
    }
}
