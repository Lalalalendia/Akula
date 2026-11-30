//! Durable, approximate external-player history in a separate SQLite file.
//! No playback, network, automatic observation or actual-audio claims.
mod append; mod schema;
mod query; pub mod writer; pub mod report;

use crate::{StoreError,valid_text};
use rusqlite::{Connection,TransactionBehavior,params};
use std::{path::Path,time::Duration};

const APPLICATION_ID:i64=1095454038;
const VERSION:i64=2;
pub const MAX_ESTIMATED_MS:i64=8000;

pub struct ExternalHistory {
    conn:Connection,
}

/// Timestamp of the successful observation, not an inferred listening interval.
/// Host supplies a local profile scope, not an authenticated provider account.
#[derive(Clone,Copy,Debug,Eq,PartialEq)]
pub struct Observation<'a> {
    pub seq:i64,
    pub observed_at_ms:i64,
    pub estimated_ms:i64,
    pub source:&'a str,
    pub title:&'a str,
    pub artist:&'a str,
    pub album:&'a str,
}

impl Observation<'_> {
    fn validate(&self)->Result<(),StoreError> {
        if self.seq<=0 || self.observed_at_ms<0
            || !(1..=MAX_ESTIMATED_MS).contains(&self.estimated_ms) {
            return Err(StoreError::InvalidInput);
        }
        valid_text(self.source,2048)?;
        valid_text(self.title,2048)?;
        for label in [self.artist,self.album] {
            if label.len()>2048 || label.contains('\0') {return Err(StoreError::InvalidInput);}
        }
        Ok(())
    }
}

#[derive(Clone,Copy,Debug,Default,Eq,PartialEq)]
pub struct ExternalTotals {
    pub estimated_ms:i64,
    pub observations:i64,
    /// Metadata tuples with credited progress, not provider-unique tracks.
    pub distinct_labels:i64,
}

impl ExternalHistory {
    /// Pass a dedicated local file, not the exact history database or vault.
    /// A foreign/nonempty unmarked database is refused before WAL setup.
    pub fn open(path:&Path)->Result<Self,StoreError> {
        let mut conn=Connection::open(path)?;
        conn.busy_timeout(Duration::from_secs(2))?;
        conn.pragma_update(None,"foreign_keys","ON")?;
        {
            let tx=conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
            let app:i64=tx.pragma_query_value(None,"application_id",|r|r.get(0))?;
            let version:i64=tx.pragma_query_value(None,"user_version",|r|r.get(0))?;
            match (app,version) {
                (0,0)=>{
                    let objects:i64=tx.query_row("SELECT COUNT(*) FROM sqlite_schema",[],|r|r.get(0))?;
                    if objects!=0 {return Err(StoreError::ForeignDatabase);}
                    tx.execute_batch(include_str!("schema.sql"))?;
                }
                (APPLICATION_ID,1|VERSION)=>{},
                _=>return Err(StoreError::ForeignDatabase),
            }
            schema::migrate(&tx)?;tx.commit()?;
        }
        let mode:String=conn.query_row("PRAGMA journal_mode=WAL",[],|r|r.get(0))?;
        if !mode.eq_ignore_ascii_case("wal") {return Err(StoreError::ForeignDatabase);}
        conn.pragma_update(None,"synchronous","FULL")?;
        Ok(Self{conn})
    }

    /// Allocate a new durable identity. Reopen never adopts an old observer.
    /// AUTOINCREMENT prevents an old ID from being reused after clearing.
    pub fn begin(&mut self,scope:&str)->Result<i64,StoreError> {
        valid_text(scope,128)?;
        let tx=self.conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute("INSERT INTO observation_session(scope) VALUES (?1)",params![scope])?;
        let id=tx.last_insert_rowid();
        tx.commit()?;
        Ok(id)
    }

    /// Logical deletion only; a stale writer's session is invalid afterwards.
    /// Host must stop observation before starting a replacement session.
    pub fn clear_scope(&mut self,scope:&str)->Result<(),StoreError> {
        valid_text(scope,128)?;
        self.conn.execute("DELETE FROM observation_session WHERE scope=?1",params![scope])?;
        Ok(())
    }
}
