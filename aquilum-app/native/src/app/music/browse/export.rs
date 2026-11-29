use super::{Browser,ExportState};
use akula_music_storage::external::report::{ReportError,history::{Filter,export::{Format,Exported,write_history}},worker::HistoryTask};
use std::{io::{self,BufWriter,Write},path::{Path,PathBuf},sync::{Arc,atomic::{AtomicU8,Ordering}},time::Instant};

#[derive(Clone,Default)]
pub(super) struct Cancel(Arc<AtomicU8>);
impl Cancel {
    // Cancellation and publication race at one atomic linearization point.
    pub(super) fn cancel(&self)->bool {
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
fn save(directory:&Path,scope:&str,filter:Filter,format:Format,destination:&Path,cancel:&Cancel)->Result<Exported,ReportError> {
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
#[cfg(test)]
mod tests {
    use super::*;
    use akula_music_storage::external::report::history::Field;
    fn filter()->Filter {Filter{lo_ms:0,hi_ms:1000,source:None,field:Field::Any,search:String::new()}}
    #[test]
    fn pre_cancellation_and_collision_never_replace_destination() {
        let dir=tempfile::tempdir().unwrap();
        let path=dir.path().join("export.json");
        std::fs::write(&path,"keep").unwrap();
        let cancel=Cancel::default();
        assert!(save(dir.path(),"local",filter(),Format::Json,&path,&cancel).is_err());
        assert_eq!(std::fs::read_to_string(&path).unwrap(),"keep");
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(),1);
        let fresh=dir.path().join("fresh.json");
        let cancel=Cancel::default();assert!(cancel.cancel());
        assert!(save(dir.path(),"local",filter(),Format::Json,&fresh,&cancel).is_err());
        assert!(!fresh.exists());
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(),1);
    }
    #[test]
    fn completed_publication_wins_late_cancellation() {
        let dir=tempfile::tempdir().unwrap();let path=dir.path().join("empty.csv");
        let cancel=Cancel::default();
        assert_eq!(save(dir.path(),"local",filter(),Format::Csv,&path,&cancel).unwrap().rows,0);
        assert!(path.exists());assert!(!cancel.cancel());
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(),1);
        assert!(save(dir.path(),"local",filter(),Format::Csv,&dir.path().join("external-history.sqlite3"),&Cancel::default()).is_err());
    }
}
