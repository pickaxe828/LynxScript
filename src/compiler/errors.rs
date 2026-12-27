//! What the compiler has to say about source code, and where.

use std::path::PathBuf;

use crate::parser::Span;

/// Place in a source file.
#[derive(Debug, PartialEq, Clone)]
pub struct Location {
  /// `None` if the program being compiled didn't come from a file.
  pub path: Option<PathBuf>,
  pub span: Span,
}

impl std::fmt::Display for Location {
  fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
    if let Some(path) = &self.path {
      write!(f, "{}:", path.display())?;
    }
    write!(f, "{}", self.span.start)
  }
}

/// Something in the source code that compiles, but is probably a mistake.
#[derive(Debug, PartialEq, Clone)]
pub struct Warning {
  pub location: Location,
  pub message: String,
}

impl std::fmt::Display for Warning {
  fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
    write!(f, "{}: {}", self.location, self.message)
  }
}

/// Something in the source code that can't be compiled.
#[derive(Debug, Clone)]
pub struct Error {
  /// Describes the error to someone who only sees the message, including the function it's in.
  pub full_message: String,
  /// Describes the error to someone who sees where it is.
  pub message: String,
  pub location: Location,
  /// If the error is in an imported file, the path in the compiled file's import that led there.
  pub imported_at: Option<Span>,
}

impl std::fmt::Display for Error {
  fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
    write!(f, "{}: {}", self.location, self.full_message)
  }
}

/// An error that knows which part of its file it's about, but not which file that is.
#[derive(Debug)]
pub struct Located {
  pub span: Span,
  error: anyhow::Error,
}

impl Located {
  pub fn new(span: Span, error: anyhow::Error) -> Self {
    Self { span, error }
  }
}

impl std::fmt::Display for Located {
  fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
    write!(f, "{:#}", self.error)
  }
}

impl std::error::Error for Located {}

pub trait At<T> {
  /// Add a place to an error, unless it already has a more precise one.
  fn at(self, span: Span) -> Result<T, Located>;
}

impl<T> At<T> for Result<T, anyhow::Error> {
  fn at(self, span: Span) -> Result<T, Located> {
    self.map_err(|error| {
      error
        .downcast::<Located>()
        .unwrap_or_else(|error| Located::new(span, error))
    })
  }
}
