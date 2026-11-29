use super::*;
use akula_music_storage::external::report::{Bounds,read_report,dashboard::{DASHBOARD_LIMIT,read_dashboard},
    worker::{ReportReader,ReaderError}};
use std::{thread,time::{Duration,Instant}};

fn bounds()->Bounds {Bounds{day_start_ms:70,week_start_ms:30,month_start_ms:50,end_ms:100}}
fn wait<T>(mut f:impl FnMut()->Option<T>)->T {
    let end=Instant::now()+Duration::from_secs(8);
    loop {
        if let Some(value)=f(){return value;}
        assert!(Instant::now()<end,"dashboard worker deadline");
        thread::sleep(Duration::from_millis(2));
    }
}

#[test]
fn dashboard_empty_and_invalid_are_distinct_without_creating_history() {
    let f=Fixture::new();let b=bounds();
    let d=read_dashboard(&f.0,"local",b).unwrap();
    assert!(!d.report.exists);
    assert_eq!(d.report,read_report(&f.0,"local",b).unwrap());
    assert!(d.rankings.iter().all(|r|*r==Rankings::default()));
    assert!(matches!(read_dashboard(&f.0,"local",Bounds{day_start_ms:b.end_ms,..b}),
        Err(ReportError::Store(StoreError::InvalidInput))));
    assert_eq!(fs::read_dir(&f.0).unwrap().count(),0);
}

#[test]
fn dashboard_four_periods_match_individual_totals_and_rankings() {
    let f=Fixture::new();let mut db=f.open();
    let a=db.begin("local").unwrap();let other=db.begin("other").unwrap();
    for n in 0..24 {
        let title=format!("track-{n:02}");
        let artist=format!("artist-{}",n%3);
        let album=format!("album-{}",n%2);
        db.append("local",a,Observation{artist:&artist,album:&album,
            ..receipt(n+1,20+n*3,500+n*10,&title)}).unwrap();
    }
    db.append("local",a,receipt(25,100,8000,"future")).unwrap();
    db.append("other",other,receipt(1,80,8000,"other")).unwrap();
    for b in [bounds(),Bounds{week_start_ms:50,month_start_ms:30,..bounds()}] {
        let d=read_dashboard(&f.0,"local",b).unwrap();
        assert_eq!(d.report,read_report(&f.0,"local",b).unwrap());
        for (i,lo) in [b.day_start_ms,b.week_start_ms,b.month_start_ms,0].into_iter().enumerate() {
            assert_eq!(d.rankings[i],f.ranks("local",RankingRequest{lo_ms:lo,hi_ms:b.end_ms,limit:DASHBOARD_LIMIT}));
        }
        assert_eq!(d.rankings[3].tracks.entries.len(),DASHBOARD_LIMIT);
        assert!(d.rankings[3].tracks.truncated);
        assert!(!d.rankings[0].tracks.truncated);
        assert_eq!(d.report.totals.all_time.distinct_labels,24);
        assert_eq!(d.report.totals.all_time.estimated_ms,(0..24).map(|n|500+n*10).sum::<i64>());
    }
}

#[test]
fn dashboard_and_totals_reader_share_lease_and_committed_snapshot() {
    let f=Fixture::new();let mut db=f.open();let a=db.begin("local").unwrap();
    db.append("local",a,receipt(1,75,1000,"a")).unwrap();
    let mut conn=Connection::open(f.path()).unwrap();
    let tx=conn.transaction_with_behavior(TransactionBehavior::Immediate).unwrap();
    tx.execute("INSERT INTO observation VALUES(?1,2,80,2000,'other','b','other artist','other album')",[a]).unwrap();
    let mut reader=ReportReader::spawn_exclusive_dashboard(f.0.clone(),"local".into()).unwrap();
    assert!(matches!(ReportReader::spawn_exclusive(f.0.clone(),"local".into()),Err(ReaderError::Busy)));
    reader.request(bounds()).unwrap();
    assert_eq!(reader.request(bounds()),Err(ReaderError::Busy));
    let before=wait(||reader.poll().unwrap()).unwrap();
    assert_eq!(before.report.totals.all_time.estimated_ms,1000);
    for rankings in before.rankings {
        for list in [rankings.tracks,rankings.artists,rankings.albums] {
            assert_eq!(list.entries.len(),1);assert_eq!(list.entries[0].estimated_ms,1000);
        }
    }
    tx.commit().unwrap();
    reader.request(bounds()).unwrap();
    let after=wait(||reader.poll().unwrap()).unwrap();
    assert_eq!(after.report.totals.day.estimated_ms,3000);
    for rankings in after.rankings {
        assert_eq!(rankings.tracks.entries[0].title,"b");
        assert_eq!(rankings.artists.entries[0].artist,"other artist");
        assert_eq!(rankings.albums.entries[0].album,"other album");
    }
    reader.close();
    wait(||reader.join_finished().unwrap().then_some(()));
    let mut next=ReportReader::spawn_exclusive(f.0.clone(),"local".into()).unwrap();
    next.close();
    wait(||next.join_finished().unwrap().then_some(()));
}
