//! Places in source code.

/// A point in a source file.
#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub struct Position {
  /// Bytes from the start of the file.
  pub offset: usize,
  /// Counted from 1.
  pub line: usize,
  /// Counted in characters, from 1.
  pub column: usize,
}

impl std::fmt::Display for Position {
  fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
    write!(f, "{}:{}", self.line, self.column)
  }
}

/// A piece of a source file, without the character at `end`.
#[derive(PartialEq, Eq, Clone, Copy)]
pub struct Span {
  pub start: Position,
  pub end: Position,
}

impl Span {
  /// The piece from the start of `self` to the end of `other`.
  pub fn to(self, other: Span) -> Span {
    Span {
      start: self.start,
      end: other.end,
    }
  }
}

// Short, as there are many of them in a syntax tree
impl std::fmt::Debug for Span {
  fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
    write!(f, "{}-{}", self.start, self.end)
  }
}

/// Something from a source file, together with where it was.
#[derive(Debug, PartialEq, Clone)]
pub struct Spanned<T> {
  pub value: T,
  pub span: Span,
}

impl<T> Spanned<T> {
  pub fn new(value: T, span: Span) -> Self {
    Self { value, span }
  }
}

/// Finds lines and columns in a source file.
pub struct Lines {
  /// Offset of the first byte of each line.
  starts: Vec<usize>,
  /// Offsets of the bytes that don't start a character.
  continuations: Vec<usize>,
}

impl Lines {
  pub fn new(source: &str) -> Self {
    let after_newline = |(offset, _)| offset + 1;
    Self {
      starts: std::iter::once(0)
        .chain(source.match_indices('\n').map(after_newline))
        .collect(),
      continuations: (0..source.len())
        .filter(|&offset| !source.is_char_boundary(offset))
        .collect(),
    }
  }

  pub fn position(&self, offset: usize) -> Position {
    let line = self.starts.partition_point(|&start| start <= offset);
    let start = self.starts[line - 1];
    let continuations_before = |end: usize| self.continuations.partition_point(|&byte| byte < end);
    let extra_bytes = continuations_before(offset) - continuations_before(start);
    Position {
      offset,
      line,
      column: offset - start - extra_bytes + 1,
    }
  }

  pub fn span(&self, range: std::ops::Range<usize>) -> Span {
    Span {
      start: self.position(range.start),
      end: self.position(range.end),
    }
  }
}
