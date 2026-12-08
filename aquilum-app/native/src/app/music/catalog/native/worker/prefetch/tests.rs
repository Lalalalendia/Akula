use super::*;

fn playing(position_ms:u64)->Status{
    Status{phase:Phase::Playing,accepted:true,pending:false,joined:false,position_ms,listened_ms:position_ms}
}
#[test]
fn threshold_requires_confirmed_playing_position(){
    assert!(!eligible(playing(54_999),100_000));
    assert!(eligible(playing(55_000),100_000));
    assert!(eligible(playing(0),40_000));
    assert!(!eligible(playing(100_001),100_000));
    assert!(!eligible(Status{phase:Phase::Paused,..playing(90_000)},100_000));
    assert!(!eligible(Status{pending:true,..playing(90_000)},100_000));
    assert!(!eligible(Status{accepted:false,..playing(90_000)},100_000));
    assert!(!eligible(Status{joined:true,..playing(90_000)},100_000));
}
#[test]
fn prepared_result_is_consumed_only_by_its_track(){
    let stop=AtomicBool::new(false);
    let flight=Flight::spawn("2".into(),|_|Ok(42));
    assert_eq!(flight.take("2",&stop),Some(Ok(42)));
    let denied=Flight::<u32>::spawn("2".into(),|_|Err(Error::AccessDenied));
    assert_eq!(denied.take("2",&stop),Some(Err(Error::AccessDenied)));
}
#[test]
fn replacement_and_drop_cancel_and_join_old_transfer(){
    let exited=Arc::new(AtomicBool::new(false));let witness=exited.clone();
    let flight=Flight::<u32>::spawn("2".into(),move|cancel|{
        while !cancel.load(Ordering::Acquire){thread::sleep(Duration::from_millis(1));}
        witness.store(true,Ordering::Release);Err(Error::Cancelled)
    });
    assert_eq!(flight.take("3",&AtomicBool::new(false)),None);
    assert!(exited.load(Ordering::Acquire));
}
#[test]
fn parent_cancel_interrupts_matching_transfer(){
    let flight=Flight::<u32>::spawn("2".into(),|cancel|{
        while !cancel.load(Ordering::Acquire){thread::sleep(Duration::from_millis(1));}
        Err(Error::Cancelled)
    });
    assert_eq!(flight.take("2",&AtomicBool::new(true)),Some(Err(Error::Cancelled)));
}
