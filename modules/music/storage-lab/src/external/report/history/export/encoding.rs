use super::{Format,HistoryRow};
use std::io::{self,Write};

pub(super) fn header(out:&mut impl Write,format:Format)->io::Result<()> {
    match format {
        Format::Csv=>out.write_all(b"\xef\xbb\xbfobserved_at_ms,session_id,seq,estimated_ms,source,title,artist,album\r\n"),
        Format::Json=>out.write_all(br#"{"schema_version":1,"kind":"external_observation_receipts","observations":["#),
    }
}
pub(super) fn footer(out:&mut impl Write,format:Format)->io::Result<()> {
    if format==Format::Json {out.write_all(b"]}\n")?;}
    Ok(())
}
pub(super) fn row(out:&mut impl Write,format:Format,r:&HistoryRow,first:bool)->io::Result<()> {
    let k=r.key;
    match format {
        Format::Csv=>{
            write!(out,"{},{},{},{},",k.observed_at_ms,k.session_id,k.seq,r.estimated_ms)?;
            for (i,s) in [&r.source,&r.title,&r.artist,&r.album].into_iter().enumerate() {
                if i>0 {out.write_all(b",")?;}
                csv_text(out,s)?;
            }
            out.write_all(b"\r\n")
        }
        Format::Json=>{
            if !first {out.write_all(b",")?;}
            write!(out,"{{\"observed_at_ms\":{},\"session_id\":{},\"seq\":{},\"estimated_ms\":{}",
                k.observed_at_ms,k.session_id,k.seq,r.estimated_ms)?;
            for (name,value) in [("source",&r.source),("title",&r.title),("artist",&r.artist),("album",&r.album)] {
                write!(out,",\"{name}\":")?;
                json_text(out,value)?;
            }
            out.write_all(b"}")
        }
    }
}

/// Quoting protects delimiters, not spreadsheet formula execution.
fn csv_text(out:&mut impl Write,value:&str)->io::Result<()> {
    out.write_all(b"\"")?;
    let first=value.chars().next();
    let significant=value.trim_start_matches(|c:char|c.is_whitespace()||c.is_control()||c=='\u{feff}').chars().next();
    if first.is_some_and(|c|c.is_control()||c=='\u{feff}') ||
        significant.is_some_and(|c|matches!(c,'='|'+'|'-'|'@'|'＝'|'＋'|'－'|'＠')) {
        out.write_all(b"'")?;
    }
    let mut parts=value.split('"');
    if let Some(part)=parts.next(){out.write_all(part.as_bytes())?;}
    for part in parts {out.write_all(b"\"\"")?;out.write_all(part.as_bytes())?;}
    out.write_all(b"\"")
}
fn json_text(out:&mut impl Write,value:&str)->io::Result<()> {
    out.write_all(b"\"")?;
    for c in value.chars() {
        match c {
            '"'=>out.write_all(b"\\\"")?,
            '\\'=>out.write_all(b"\\\\")?,
            '\n'=>out.write_all(b"\\n")?,
            '\r'=>out.write_all(b"\\r")?,
            '\t'=>out.write_all(b"\\t")?,
            c if c<'\u{20}'=>write!(out,"\\u{:04x}",c as u32)?,
            c=>out.write_all(c.encode_utf8(&mut [0;4]).as_bytes())?,
        }
    }
    out.write_all(b"\"")
}
