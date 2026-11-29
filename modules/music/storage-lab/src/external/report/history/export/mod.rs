//! Bounded streaming export of committed observation receipts, not plays.
use super::{Filter,HistoryRow,MAX_PAGE,PageRequest,query,snapshot,ReportError};
use crate::valid_text;
use std::{io::{self,Write},path::Path};

mod encoding;
use encoding::{header,row,footer};

#[derive(Clone,Copy,Debug,Eq,PartialEq)]
pub enum Format {Csv,Json}
#[derive(Clone,Copy,Debug,Eq,PartialEq)]
pub struct Exported {
    pub exists:bool,
    pub rows:u64,
}

/// Run on a background owner. Export the entire applied filter, independent
/// of the browser page. Keep one read-only SQLite transaction for consistency
/// and at most MAX_PAGE+1 validated rows in Rust memory.
/// The caller owns the destination: on any error discard partial output.
/// CSV is UTF-8 with a BOM and formula-like text is prefixed by an apostrophe;
/// JSON is lossless and has an explicit receipt schema version.
pub fn write_history(
    directory:&Path,scope:&str,filter:Filter,format:Format,out:&mut impl Write,
)->Result<Exported,ReportError> {
    valid_text(scope,128)?;
    let first=PageRequest::first(filter,MAX_PAGE)?;
    let result=snapshot::read(directory,|conn| {
        header(out,format)?;
        let mut request=first;
        let mut count=0u64;
        loop {
            let mut rows=query::page(conn,scope,&request)?;
            let more=rows.len()>request.limit;
            rows.truncate(request.limit);
            for entry in &rows {
                row(out,format,entry,count==0)?;
                count=count.checked_add(1).ok_or_else(||io::Error::other("export row count overflow"))?;
            }
            if !more {break;}
            request.before=rows.last().map(|r:&HistoryRow|r.key);
        }
        footer(out,format)?;
        Ok(count)
    })?;
    if result.is_none() {
        header(out,format)?;
        footer(out,format)?;
    }
    out.flush()?;
    Ok(Exported{exists:result.is_some(),rows:result.unwrap_or(0)})
}
