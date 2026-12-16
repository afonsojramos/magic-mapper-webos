//! Native webOS adapter for the portable Magic Mapper rules.
mod actions;
mod display;
mod luna_call;
mod process;
mod relaunch;
mod tv;
pub use actions::{Services, execute, toast};
use luna_call::call_luna;
pub use magic_mapper_core as core;
pub use relaunch::prepare_luma_launch;
pub use tv::{Tv, luna_args, luna_reply};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Error {
    Cancelled,
    Deadline,
    Rejected,
    Missing,
    InvalidResponse,
    TooLarge,
    Io(std::io::ErrorKind),
}

impl From<std::io::Error> for Error {
    fn from(error: std::io::Error) -> Self {
        match error.kind() {
            std::io::ErrorKind::TimedOut => Error::Deadline,
            kind => Error::Io(kind),
        }
    }
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Cancelled => f.write_str("Operation cancelled"),
            Self::Deadline => f.write_str("Operation timed out"),
            Self::Rejected => f.write_str("TV service refused the request"),
            Self::Missing => f.write_str("Required TV service or device is unavailable"),
            Self::InvalidResponse => f.write_str("Unexpected TV service response"),
            Self::TooLarge => f.write_str("TV service response exceeded the size limit"),
            Self::Io(kind) => write!(f, "I/O error: {kind}"),
        }
    }
}
impl std::error::Error for Error {}
pub type Result<T> = std::result::Result<T, Error>;
pub mod input;
