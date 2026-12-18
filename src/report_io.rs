//! Report writes are fallible even when every assertion passed. Keep output
//! failures distinct so --json-errors never appends JSON to a partial report.
use std::{
    fmt,
    io::{self, Write},
};

#[derive(Debug)]
pub(crate) struct OutputError(pub io::Error);

impl fmt::Display for OutputError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.0.kind() == io::ErrorKind::BrokenPipe {
            f.write_str("output pipe closed before the report finished")
        } else {
            write!(
                f,
                "cannot write output. Check the destination and free space ({})",
                self.0
            )
        }
    }
}
impl std::error::Error for OutputError {}

// write! and writeln! call this method. Keep each formatted line together
// without holding the stdout lock during input, child processes or HTTP calls.
pub(crate) struct Reporter;

impl Reporter {
    pub(crate) fn write_fmt(&self, data: fmt::Arguments<'_>) -> Result<(), OutputError> {
        io::stdout().lock().write_fmt(data).map_err(OutputError)
    }
}

pub(crate) fn flush() -> Result<(), OutputError> {
    io::stdout().flush().map_err(OutputError)
}
