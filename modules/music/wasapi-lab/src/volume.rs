//! Separate Core Audio session volume, not endpoint/master volume.
//! Owner-thread only; production use must go through the bounded helper.
use akula_music::volume::{Binding,Identity,Level,Request,Status,MAX_SESSIONS};
use std::{io,marker::PhantomData,ptr,rc::Rc};
use windows::{core::Interface,Win32::{
    Media::Audio::{AudioSessionStateActive,AudioSessionStateInactive,IAudioSessionControl,
        IAudioSessionControl2,IAudioSessionManager2,IMMDeviceEnumerator,ISimpleAudioVolume,
        MMDeviceEnumerator,eConsole,eRender},
    System::Com::{CoCreateInstance,CoInitializeEx,CoUninitialize,CLSCTX_ALL,COINIT_MULTITHREADED},
}};
mod identity;
type Result<T>=std::result::Result<T,Box<dyn std::error::Error>>;

struct Apartment(PhantomData<Rc<()>>);
impl Apartment {
    fn enter()->Result<Self>{
        unsafe{CoInitializeEx(None,COINIT_MULTITHREADED).ok()?};
        Ok(Self(PhantomData))
    }
}
impl Drop for Apartment {fn drop(&mut self){unsafe{CoUninitialize()}}}

#[derive(Clone,Debug)]
pub struct Row {
    /// Display name and process ID are hints only, never identity keys.
    pub label:String,
    pub pid:Option<u32>,
    pub status:Option<Status>,
}
struct Entry {id:Identity,control:IAudioSessionControl,row:Row}

pub struct Probe {
    devices:IMMDeviceEnumerator,
    binding:Binding,
    // Release all COM interfaces before uninitialization.
    _apartment:Apartment,
}
fn invalid()->io::Error {io::Error::other("audio session is unavailable or invalid")}
fn readable(control:&IAudioSessionControl)->Result<bool> {
    let state=unsafe{control.GetState()?};
    Ok(state==AudioSessionStateActive || state==AudioSessionStateInactive)
}
fn interface(control:&IAudioSessionControl)->Result<ISimpleAudioVolume>{
    if !readable(control)?{return Err(invalid().into());}
    Ok(control.cast()?)
}
fn read(volume:&ISimpleAudioVolume)->Result<Status>{
    let level=Level::from_scalar(unsafe{volume.GetMasterVolume()?}).ok_or_else(invalid)?;
    let muted=unsafe{volume.GetMute()?}.as_bool();
    Ok(Status{level,muted})
}
fn ids(rows:&[Entry])->Vec<Identity> {rows.iter().map(|e|e.id.clone()).collect()}

impl Probe {
    pub fn open()->Result<Self>{
        let apartment=Apartment::enter()?;
        let devices=unsafe{CoCreateInstance(&MMDeviceEnumerator,None,CLSCTX_ALL)?};
        Ok(Self{devices,binding:Binding::default(),_apartment:apartment})
    }

    fn enumerate(&self)->Result<Vec<Entry>> {
        let device=unsafe{self.devices.GetDefaultAudioEndpoint(eRender,eConsole)?};
        let endpoint=identity::owned(unsafe{device.GetId()?})?;
        let manager:IAudioSessionManager2=unsafe{device.Activate(CLSCTX_ALL,None)?};
        let list=unsafe{manager.GetSessionEnumerator()?};
        let count=unsafe{list.GetCount()?};
        if count<0 || count as usize>MAX_SESSIONS{return Err(invalid().into());}
        let mut rows=Vec::new();
        for index in 0..count {
            let Ok(control)=(unsafe{list.GetSession(index)}) else{continue;};
            if !readable(&control).unwrap_or(false){continue;}
            let Ok(details)=control.cast::<IAudioSessionControl2>() else{continue;};
            // S_FALSE, not any successful HRESULT, means non-system audio.
            if unsafe{details.IsSystemSoundsSession()}.0!=1{continue;}
            let Ok(raw)=(unsafe{details.GetSessionInstanceIdentifier()}) else{continue;};
            let Ok(instance)=identity::owned(raw) else{continue;};
            let Some(id)=Identity::new(endpoint.clone(),instance) else{continue;};
            let pid=unsafe{details.GetProcessId()}.ok().filter(|n|*n!=0);
            let label=unsafe{control.GetDisplayName()}.ok().and_then(|p|identity::owned(p).ok())
                .map(|s|s.chars().filter(|c|!c.is_control()).take(160).collect::<String>())
                .filter(|s|!s.trim().is_empty())
                .unwrap_or_else(||pid.map_or_else(||"Unnamed audio session".into(),|n|format!("Audio session (PID {n})")));
            let status=interface(&control).and_then(|v|read(&v)).ok();
            rows.push(Entry{id,control,row:Row{label,pid,status}});
        }
        Ok(rows)
    }

    pub fn list(&mut self)->Result<(u64,Vec<Row>)>{
        self.binding.clear();
        let rows=self.enumerate()?;
        let revision=self.binding.list(ids(&rows))?;
        Ok((revision,rows.into_iter().map(|e|e.row).collect()))
    }

    pub fn select(&mut self,listing:u64,index:usize)->Result<(u64,Status)>{
        self.checked(|this|{
            let selection=this.binding.select(listing,index)?;
            let volume=this.resolve(selection,false,false)?;
            Ok((selection,read(&volume)?))
        })
    }

    pub fn confirm(&mut self,selection:u64)->Result<Status>{
        self.checked(|this|read(&this.resolve(selection,false,true)?))
    }

    pub fn status(&mut self,selection:u64)->Result<Status>{
        self.checked(|this|read(&this.resolve(selection,true,false)?))
    }

    /// One absolute write to the exact selected session; no replay. Readback
    /// is authoritative. If the read fails after a write, revoke selection,
    /// since the outcome may already have taken effect.
    pub fn request(&mut self,selection:u64,request:Request)->Result<Status>{
        self.checked(|this|{
            let volume=this.resolve(selection,true,false)?;
            unsafe{
                match request {
                    Request::Level(level)=>volume.SetMasterVolume(level.scalar(),ptr::null())?,
                    Request::Mute(mute)=>volume.SetMute(mute,ptr::null())?,
                }
            }
            read(&volume)
        })
    }

    fn resolve(&mut self,selection:u64,approved:bool,confirm:bool)->Result<ISimpleAudioVolume>{
        let rows=self.enumerate()?;
        let live=ids(&rows);
        let index=if confirm {self.binding.confirm(selection,&live)?}
            else {self.binding.resolve(selection,&live,approved)?};
        interface(&rows.get(index).ok_or_else(invalid)?.control)
    }

    fn checked<T>(&mut self,f:impl FnOnce(&mut Self)->Result<T>)->Result<T>{
        let result=f(self);
        if result.is_err(){self.binding.revoke();}
        result
    }
}
