//! Explicit collection actions; scans are read-only and page-scoped.
//! Every mutation consumes a fresh selection and explicit confirmation.
use crate::ui::{dialog::{DialogAnswer,Modal},widgets::Pressed};
use masonry::{app::RenderRoot,core::{ErasedAction,NewWidget,WidgetId},widgets::Flex};
use std::time::Instant;

mod card;
mod protocol;
mod worker; mod filter; mod listing; mod completion;
use protocol::{Control,Reply,Request,Window};
use worker::Job; use filter::Category;

#[derive(Clone,Copy)]
enum Action {Scan,Filter(Category),Choose(usize),Confirm,Cancel,Back}

struct Snapshot {window:Window,controls:Vec<Control>}
pub(in super::super) struct Page {
    job:Option<Job>, snapshot:Option<Snapshot>, choice:Option<usize>,
    actions:Vec<(WidgetId,Action)>, message:&'static str, sending:bool, category:Category, last_sent:bool,
}
impl Page {
    pub(in super::super) fn new(scan:bool)->(NewWidget<Flex>,Self) {
        let mut page=Self{job:None,snapshot:None,choice:None,actions:Vec::new(),
            message:"musicCollection.ready",sending:false,category:Category::All,last_sent:false};
        if scan {page.start(Request::Scan);}
        (page.build(),page)
    }
    fn rebuild(&mut self,root:&mut RenderRoot,layer:WidgetId) {
        let card=self.build();
        root.edit_widget(layer,|mut w|Modal::set_card(&mut w.downcast(),card,&crate::i18n::t("musicCollection.title")));
        root.focus_on(Some(layer));
    }
    pub(in super::super) fn deadline(&self)->Option<Instant> {
        self.job.as_ref().map(Job::deadline)
    }
    pub(in super::super) fn poll(&mut self,root:&mut RenderRoot,layer:WidgetId,now:Instant) {
        let Some(reply)=self.job.as_mut().and_then(|job|job.poll(now)) else{return;};
        self.job=None;
        if self.complete(reply){self.start(Request::Scan);}
        self.rebuild(root,layer);
    }
    fn start(&mut self,request:Request) {
        self.sending=matches!(&request,Request::Act{..});if self.sending{self.last_sent=false;}
        self.snapshot=None;self.choice=None;
        match Job::start(request,Instant::now()) {
            Ok(job)=>{self.job=Some(job);self.message=if self.sending{"musicCollection.sending"}else{"musicCollection.scanning"};}
            Err(())=>{self.sending=false;self.message="musicCollection.busy";}
        }
    }
    pub(in super::super) fn action(&mut self,root:&mut RenderRoot,layer:WidgetId,id:WidgetId,event:&ErasedAction)->bool {
        if id==layer && event.downcast_ref::<DialogAnswer>()==Some(&DialogAnswer::Cancel){return true;}
        if event.downcast_ref::<Pressed>().is_none(){return false;}
        let Some(action)=self.actions.iter().find(|(widget,_)|*widget==id).map(|(_,a)|*a) else{return false;};
        if matches!(action,Action::Back){return true;}
        if self.job.is_some(){return false;}
        match action {
            Action::Scan=>self.start(Request::Scan),
            Action::Filter(category)=>{self.category=category;self.choice=None;}
            Action::Choose(index)=>{
                if self.snapshot.as_ref().is_some_and(|s|s.distinct(index) && s.controls.get(index).is_some_and(|c|self.category.includes(&c.name))){
                    self.choice=Some(index);
                }
            }
            Action::Confirm=>{
                if let Some((snapshot,index))=self.snapshot.as_ref().zip(self.choice)
                    && snapshot.distinct(index) && let Some(control)=snapshot.controls.get(index) {
                    let request=Request::Act{window:snapshot.window.clone(),control:control.clone()};
                    self.start(request);
                }
            }
            Action::Cancel=>self.choice=None,
            Action::Back=>unreachable!(),
        }
        self.rebuild(root,layer);false
    }
}
impl Snapshot {
    fn distinct(&self,index:usize)->bool {
        let Some(c)=self.controls.get(index) else{return false;};
        self.controls.iter().filter(|other|other.name==c.name &&
            other.pattern==c.pattern && other.state==c.state).count()==1
    }
}

#[cfg(test)] mod tests;
#[cfg(test)] pub(super) use tests::contract;
