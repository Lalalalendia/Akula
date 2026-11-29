use super::*;
use akula_music_storage::{Store,StoreError,external::writer::maintenance::{
    clear_history,ClearError,ClearReceipt,ClearTask,TaskError,
}};

#[test]
fn absent_history_is_not_created_and_scope_is_validated() {
    let f=Fixture::new();
    assert!(matches!(clear_history(&f.0," "),Err(ClearError::Store(StoreError::InvalidInput))));
    assert_eq!(fs::read_dir(&f.0).unwrap().count(),0);
    assert_eq!(clear_history(&f.0,"local").unwrap(),ClearReceipt::default());
    assert!(!f.path().exists());
    assert!(f.0.join("external-history.owner.lock").is_file());
    assert_eq!(fs::read_dir(&f.0).unwrap().count(),1);
}

#[test]
fn scope_clear_is_atomic_idempotent_and_fences_old_session_ids() {
    let f=Fixture::new();let mut db=f.open();
    let a=db.begin("local").unwrap();let b=db.begin("local").unwrap();
    let other=db.begin("other").unwrap();
    for (id,seq) in [(a,1),(a,2),(b,1)] {
        db.append("local",id,Observation{seq,observed_at_ms:seq*5000,estimated_ms:4900,
            source:"player",title:"track",artist:"artist",album:"album"}).unwrap();
    }
    let r=Observation{seq:1,observed_at_ms:5000,estimated_ms:4900,
        source:"player",title:"other",artist:"artist",album:"album"};
    db.append("other",other,r).unwrap();
    drop(db);
    assert_eq!(clear_history(&f.0,"local").unwrap(),ClearReceipt{
        existed:true,sessions_deleted:2,observations_deleted:3});
    assert_eq!(clear_history(&f.0,"local").unwrap(),ClearReceipt{existed:true,..ClearReceipt::default()});
    let mut db=f.open();
    assert_eq!(db.totals("local",0,100_000).unwrap(),ExternalTotals::default());
    assert_eq!(db.totals("other",0,100_000).unwrap().estimated_ms,4900);
    assert!(matches!(db.append("local",a,r),Err(StoreError::UnknownSession)));
    let next=db.begin("local").unwrap();assert!(next>other);
    assert!(db.append("local",next,r).unwrap());
}

#[test]
fn active_and_detached_writer_refuse_clear_until_real_teardown() {
    let f=Fixture::new();let w=f.spawn();ready(&w);
    assert!(matches!(clear_history(&f.0,"local"),Err(ClearError::Owner(Failure::Busy))));
    let mut blocker=Connection::open(f.path()).unwrap();
    let tx=blocker.transaction_with_behavior(TransactionBehavior::Immediate).unwrap();
    submit(&w,&receipt(1));drop(w);
    assert!(matches!(clear_history(&f.0,"local"),Err(ClearError::Owner(Failure::Busy))));
    tx.commit().unwrap();drop(blocker);
    let r=wait(||match clear_history(&f.0,"local") {
        Ok(r)=>Some(r),Err(ClearError::Owner(Failure::Busy))=>None,
        Err(e)=>panic!("clear after drain: {e:?}"),
    });
    assert_eq!(r,ClearReceipt{existed:true,sessions_deleted:1,observations_deleted:1});
    assert_eq!(f.open().totals("local",0,100_000).unwrap(),ExternalTotals::default());
}

#[test]
fn deletion_rolls_back_on_database_error() {
    let f=Fixture::new();let mut db=f.open();
    let a=db.begin("local").unwrap();let b=db.begin("local").unwrap();
    let r=Observation{seq:1,observed_at_ms:5000,estimated_ms:4900,
        source:"player",title:"track",artist:"artist",album:"album"};
    db.append("local",a,r).unwrap();db.append("local",b,r).unwrap();
    drop(db);
    let conn=Connection::open(f.path()).unwrap();
    conn.execute_batch(&format!("CREATE TRIGGER reject_clear BEFORE DELETE ON observation_session WHEN OLD.id={b} BEGIN SELECT RAISE(ABORT,'clear blocked'); END;")).unwrap();
    drop(conn);
    assert!(matches!(clear_history(&f.0,"local"),Err(ClearError::Store(StoreError::Sql(_)))));
    assert_eq!(f.open().totals("local",0,100_000).unwrap().observations,2);
    let conn=Connection::open(f.path()).unwrap();
    conn.execute_batch("DROP TRIGGER reject_clear;").unwrap();drop(conn);
    assert_eq!(clear_history(&f.0,"local").unwrap().observations_deleted,2);
}

#[test]
fn foreign_database_and_nonregular_path_are_not_deleted() {
    let f=Fixture::new();drop(Store::open(&f.path()).unwrap());
    assert!(matches!(clear_history(&f.0,"local"),Err(ClearError::Store(StoreError::ForeignDatabase))));
    drop(Store::open(&f.path()).unwrap());
    let other=Fixture::new();fs::create_dir(other.path()).unwrap();
    assert!(matches!(clear_history(&other.0,"local"),Err(ClearError::Owner(Failure::InvalidDirectory))));
    assert!(other.path().is_dir());
}

#[test]
fn clear_task_returns_one_committed_receipt_and_keeps_scope() {
    let f=Fixture::new();let mut w=f.spawn();ready(&w);submit(&w,&receipt(1));
    w.close();assert!(matches!(finished(&mut w),State::Closed(_)));
    assert!(matches!(ClearTask::spawn(f.0.clone()," ".into()),Err(TaskError::InvalidScope)));
    let mut task=ClearTask::spawn(f.0.clone(),"local".into()).unwrap();
    assert!(task.pending());
    let result=wait(||task.poll().unwrap()).unwrap();
    assert_eq!(result,ClearReceipt{existed:true,sessions_deleted:1,observations_deleted:1});
    assert!(!task.pending());assert!(task.poll().unwrap().is_none());
    wait(||task.join_finished().unwrap().then_some(()));
    assert_eq!(f.open().totals("local",0,100_000).unwrap(),ExternalTotals::default());
}
