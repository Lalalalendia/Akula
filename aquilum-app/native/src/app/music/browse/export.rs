use super::Browser;
use akula_music_storage::external::report::{ReportError,history::{Filter,export::{Format,Exported,write_history}},worker::{HistoryReply,HistoryTask,ReportReader}};
use std::{io::{self,BufWriter,Write},path::{Path,PathBuf},sync::{Arc,atomic::{AtomicU8,Ordering}},time::Instant};

#[derive(Clone,Default)]
pub(in super::super) struct Cancel(Arc<AtomicU8>);
impl Cancel {
    // Cancellation and publication race at one atomic linearization point.
    pub(in super::super) fn cancel(&self)->bool {
        self.0.compare_exchange(0,1,Ordering::AcqRel,Ordering::Acquire).is_ok()
    }
    pub(super) fn canceled(&self)->bool {self.0.load(Ordering::Acquire)==1}
    fn check(&self)->io::Result<()> {
        if self.canceled(){Err(io::Error::other("history export canceled"))}else{Ok(())}
    }
    fn publish(&self)->io::Result<()> {
        self.0.compare_exchange(0,2,Ordering::AcqRel,Ordering::Acquire)
            .map(|_|()).map_err(|_|io::Error::other("history export canceled"))
    }
}
struct Checked<'a,W>{inner:W,cancel:&'a Cancel}
impl<W:Write> Write for Checked<'_,W> {
    fn write(&mut self,bytes:&[u8])->io::Result<usize>{self.cancel.check()?;self.inner.write(bytes)}
    fn flush(&mut self)->io::Result<()>{self.cancel.check()?;self.inner.flush()}
}
pub(in super::super) fn save(directory:&Path,scope:&str,filter:Filter,format:Format,destination:&Path,cancel:&Cancel)->Result<Exported,ReportError> {
    cancel.check()?;
    let ext=match format {Format::Csv=>"csv",Format::Json=>"json"};
    if !destination.extension().and_then(|s|s.to_str()).is_some_and(|s|s.eq_ignore_ascii_case(ext)) {
        return Err(io::Error::other("wrong export file extension").into());
    }
    let parent=destination.parent().filter(|p|!p.as_os_str().is_empty())
        .ok_or_else(||io::Error::other("missing export directory"))?;
    let mut temporary=tempfile::Builder::new().prefix(".akula-music-export-").tempfile_in(parent)?;
    let result={
        let mut writer=Checked{inner:BufWriter::new(temporary.as_file_mut()),cancel};
        write_history(directory,scope,filter,format,&mut writer)?
    };
    temporary.as_file().sync_all()?;
    cancel.publish()?;
    // Never replace an existing file, even if it appeared during export.
    // NamedTempFile removes the temporary file on every ordinary failure.
    temporary.persist_noclobber(destination).map_err(|e|e.error)?;
    Ok(result)
}
impl Browser {
    pub(in super::super) fn start_export(&mut self,format:Format,destination:PathBuf,now:Instant)->bool {
        if !self.view.navigable(){return false;}
        let Some(filter)=self.current.as_ref().map(|r|r.filter().clone()) else{return false;};
        let Some(reader)=self.reader.as_mut() else{return false;};
        let cancel=Cancel::default();let worker=cancel.clone();
        let task=HistoryTask::Export(Box::new(move|dir,scope|save(dir,scope,filter,format,&destination,&worker)));
        if reader.request(task).is_err(){return false;}
        self.export_cancel=Some(cancel);self.view.export=ExportState::Running;self.due=Some(now);true
    }
    pub(super) fn cancel_export(&mut self)->bool {
        if self.export_cancel.as_ref().is_some_and(Cancel::cancel) {
            self.view.export=ExportState::Canceling;true
        }else{false}
    }
}

#[derive(Clone,Copy,Debug,Default,Eq,PartialEq)]
pub(in super::super) enum ExportState {#[default] Idle,Running,Canceling,Done(u64),Failed,Canceled}
impl ExportState {
    pub(in super::super) fn busy(self)->bool {matches!(self,Self::Running|Self::Canceling)}
}


impl Browser {
    pub(super) fn poll_export(&mut self,now:Instant)->bool {
        let reply=self.reader.as_mut().map(ReportReader::poll);
        if matches!(reply,Some(Ok(None))){return self.later(now);}
        let canceled=self.export_cancel.take().is_some_and(|c|c.canceled());
        self.view.export=match reply {
            Some(Ok(Some(Ok(HistoryReply::Export(result)))))=>ExportState::Done(result.rows),
            _ if canceled=>ExportState::Canceled,
            _=>ExportState::Failed,
        };
        self.due=None;true
    }
}
