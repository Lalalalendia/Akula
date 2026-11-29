use super::{Reports,Dashboard,ReportReader};

impl Reports {
    /// Caller admits the browser only with no in-flight dashboard query.
    /// Keep its cached totals; wait for the real reader to finish before
    /// opening another reader with the shared exclusive lease.
    pub(in super::super) fn take_reader(&mut self)->Option<ReportReader<Dashboard>> {
        let mut reader=self.reader.take()?;
        reader.close();Some(reader)
    }
}
