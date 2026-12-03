//! Failures of a source document. Each variant is a closed reason a check can print.

use std::fmt;

/// Why a source document was refused.
#[derive(Debug)]
pub enum SourceError {
    /// A filesystem call failed at `path`.
    Io {
        /// Relative or absolute path the call used.
        path: String,
        /// The operating-system error.
        source: std::io::Error,
    },
    /// The document is not this format, or it contradicts itself.
    Bad(String),
}

impl fmt::Display for SourceError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io { path, source } => write!(f, "io {path}: {source}"),
            Self::Bad(reason) => f.write_str(reason),
        }
    }
}

impl std::error::Error for SourceError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io { source, .. } => Some(source),
            Self::Bad(_) => None,
        }
    }
}

pub(crate) fn bad(reason: impl Into<String>) -> SourceError {
    SourceError::Bad(reason.into())
}

pub(crate) fn io_err(path: impl fmt::Display, source: std::io::Error) -> SourceError {
    SourceError::Io {
        path: path.to_string(),
        source,
    }
}
