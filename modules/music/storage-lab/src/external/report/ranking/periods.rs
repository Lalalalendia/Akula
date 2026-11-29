use super::{RankedLabel,RankedList,Rankings,query::Kind};
use super::super::Bounds;
use rusqlite::{Connection,params};

/// One grouping per metadata kind, not four separate period scans.
/// Null optional starts suppress the extra windows for single-period callers.
pub(super) fn rank_windows(conn:&Connection,scope:&str,lo:i64,hi:i64,limit:usize,kind:Kind,starts:[Option<i64>;3])
    ->rusqlite::Result<[RankedList;4]>
{
    let mut statement=conn.prepare(include_str!("rank.sql"))?;
    let rows=statement.query_map(params![scope,hi,lo,kind as i64,(limit+1) as i64,starts[0],starts[1],starts[2]],|row|Ok((
        row.get::<_,i64>(0)?,RankedLabel{
            source:row.get(1)?,title:row.get(2)?,artist:row.get(3)?,album:row.get(4)?,
            estimated_ms:row.get(5)?,observations:row.get(6)?,
        }
    )))?;
    let mut lists:[RankedList;4]=Default::default();
    for row in rows {
        let (period,label)=row?;
        let list=usize::try_from(period).ok().and_then(|i|lists.get_mut(i)).ok_or(rusqlite::Error::InvalidQuery)?;
        if list.entries.len()==limit {list.truncated=true;}else{list.entries.push(label);}
    }
    Ok(lists)
}

pub(in super::super) fn dashboard_rankings(conn:&Connection,scope:&str,b:Bounds,limit:usize)->rusqlite::Result<[Rankings;4]> {
    let starts=[Some(b.day_start_ms),Some(b.week_start_ms),Some(b.month_start_ms)];
    let mut tracks=rank_windows(conn,scope,0,b.end_ms,limit,Kind::Track,starts)?;
    let mut artists=rank_windows(conn,scope,0,b.end_ms,limit,Kind::Artist,starts)?;
    let mut albums=rank_windows(conn,scope,0,b.end_ms,limit,Kind::Album,starts)?;
    Ok(std::array::from_fn(|i|Rankings{tracks:std::mem::take(&mut tracks[i]),
        artists:std::mem::take(&mut artists[i]),albums:std::mem::take(&mut albums[i])}))
}
