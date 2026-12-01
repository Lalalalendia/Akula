//! Test-only resource sampling of the exact source-built pinned helper.
//! No process enumeration, account control, or production resource policy.
use super::{fixture,HELPER,fs,io,mpsc,thread,Duration};
use akula_music::external::ipc::{client::{Client,ClientError},Fault};
use std::{mem::size_of,os::windows::io::{AsRawHandle,OwnedHandle,RawHandle},time::Instant};

#[repr(C)]
#[derive(Default)]
struct FileTime {low:u32,high:u32}
impl FileTime {fn ticks(&self)->u64{(u64::from(self.high)<<32)|u64::from(self.low)}}

#[repr(C)]
#[derive(Default)]
struct Memory {
    cb:u32,page_faults:u32,
    peak_working:usize,working:usize,
    peak_paged_pool:usize,paged_pool:usize,
    peak_nonpaged_pool:usize,nonpaged_pool:usize,
    pagefile:usize,peak_pagefile:usize,private_bytes:usize,
}
#[link(name="kernel32")]
unsafe extern "system" {
    fn GetProcessTimes(process:RawHandle,creation:*mut FileTime,exit:*mut FileTime,kernel:*mut FileTime,user:*mut FileTime)->i32;
    fn GetProcessHandleCount(process:RawHandle,count:*mut u32)->i32;
    fn K32GetProcessMemoryInfo(process:RawHandle,counters:*mut Memory,bytes:u32)->i32;
}
#[derive(Debug)]
struct Sample {cpu_ticks:u64,working:usize,peak_working:usize,private_bytes:usize,handles:u32}
fn sample(process:&OwnedHandle)->io::Result<Sample>{
    let handle=process.as_raw_handle();
    let (mut creation,mut exit,mut kernel,mut user)=(FileTime::default(),FileTime::default(),FileTime::default(),FileTime::default());
    let mut memory=Memory{cb:size_of::<Memory>() as u32,..Memory::default()};
    let mut handles=0;
    // SAFETY: exact live owned process handle; fixed-layout ABI structures
    // and writable output buffers remain live for all three calls.
    if unsafe{GetProcessTimes(handle,&mut creation,&mut exit,&mut kernel,&mut user)}==0 ||
        unsafe{K32GetProcessMemoryInfo(handle,&mut memory,size_of::<Memory>() as u32)}==0 ||
        unsafe{GetProcessHandleCount(handle,&mut handles)}==0 {
        return Err(io::Error::last_os_error());
    }
    Ok(Sample{cpu_ticks:kernel.ticks()+user.ticks(),working:memory.working,
        peak_working:memory.peak_working,private_bytes:memory.private_bytes,handles})
}
fn report(cycle:usize,phase:&str,value:&Sample){
    assert!(value.peak_working>=value.working);
    assert!(value.private_bytes>0 && value.handles>0);
    println!("AKULA_MUSIC_RESOURCE_SAMPLE cycle={cycle} phase={phase} cpu_100ns={} working_bytes={} peak_working_bytes={} private_bytes={} handles={}",
        value.cpu_ticks,value.working,value.peak_working,value.private_bytes,value.handles);
}
enum Run {Ready,Listed(usize),Unavailable}
#[test]
#[ignore = "requires source-built Windows music helper from hosted CI"]
fn real_helper_resource_samples_and_repeated_lifecycle(){
    const CYCLES:usize=3;
    const LISTS:usize=32;
    for cycle in 0..CYCLES{
        let (dir,mut session)=fixture();
        let super::super::ParentEnds{input,output,diagnostics}=session.take_pipes().unwrap();
        let (command,commands)=mpsc::sync_channel::<bool>(1);
        let (result,results)=mpsc::sync_channel::<Result<Run,ClientError>>(1);
        let worker=thread::spawn(move||{
            let mut client=match Client::connect(output,input){
                Ok(client)=>client,Err(error)=>{let _=result.send(Err(error));return;}
            };
            if result.send(Ok(Run::Ready)).is_err(){return;}
            while let Ok(run)=commands.recv(){
                if !run{break;}
                let mut count=0;
                let outcome=(||{
                    for _ in 0..LISTS{
                        match client.list(){
                            Ok((_revision,_names))=>count+=1,
                            Err(ClientError::Remote(Fault::Native)) if count==0=>return Ok(Run::Unavailable),
                            Err(error)=>return Err(error),
                        }
                    }
                    Ok(Run::Listed(count))
                })();
                let unavailable=matches!(&outcome,Ok(Run::Unavailable));
                if result.send(outcome).is_err() || unavailable{break;}
            }
        });
        // Always drain diagnostics, retaining only a byte count. The real
        // helper must not produce an unbounded stream or retain account data.
        let drain=thread::spawn(move||{
            use std::io::Read;
            let mut input=diagnostics.take(64*1024+1);
            let mut sink=io::sink();
            io::copy(&mut input,&mut sink)
        });
        let outcome=results.recv_timeout(Duration::from_secs(8));
        if outcome.is_err(){let _=session.cancel();}
        assert!(matches!(outcome.expect("bounded Ready").unwrap(),Run::Ready));
        let start=sample(session.process.handle()).unwrap();
        report(cycle,"ready",&start);
        let idle=Instant::now();
        thread::sleep(Duration::from_millis(500));
        let after=sample(session.process.handle()).unwrap();
        assert!(after.cpu_ticks>=start.cpu_ticks);
        report(cycle,"idle",&after);
        println!("AKULA_MUSIC_IDLE_DELTA cycle={cycle} wall_us={} cpu_100ns={}",idle.elapsed().as_micros(),after.cpu_ticks-start.cpu_ticks);
        command.send(true).unwrap();
        let outcome=results.recv_timeout(Duration::from_secs(40));
        if outcome.is_err(){let _=session.cancel();}
        match outcome.expect("bounded native listing").unwrap(){
            Run::Listed(count)=>{
                assert_eq!(count,LISTS);
                let active=sample(session.process.handle()).unwrap();
                assert!(active.cpu_ticks>=after.cpu_ticks);
                report(cycle,"after_list",&active);
                println!("AKULA_MUSIC_NATIVE_READS cycle={cycle} listed={count} native_available=1");
                command.send(false).unwrap();
            }
            Run::Unavailable=>println!("AKULA_MUSIC_NATIVE_READS cycle={cycle} listed=0 native_available=0"),
            Run::Ready=>panic!("unexpected second handshake"),
        }
        drop(command);
        // Keep pins until exact child exit is observed, then verify release.
        if session.wait(5000).unwrap().is_none(){
            session.cancel().unwrap();
            panic!("helper did not exit after EOF");
        }
        worker.join().unwrap();
        assert!(drain.join().unwrap().unwrap()<=64*1024);
        drop(session);
        assert!(fs::OpenOptions::new().write(true).open(dir.path().join(HELPER)).is_ok());
    }
    println!("AKULA_MUSIC_RESOURCE_LIFECYCLE_PASS cycles={CYCLES} real_helper=1 native_control=0");
}
