//! What the editor shows for a source file. These functions don't know about open connections, so
//! they can be tested with only text.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use lsp_types::{Diagnostic, DiagnosticSeverity, InlayHint, InlayHintKind, Position, Range};

use crate::compiler::Compiler;
use crate::events;
use crate::parser::{Item, Parsed, Parser, Span};

/// Finds positions like the language server protocol counts them: from 0, and in UTF-16.
struct Positions<'a> {
  text: &'a str,
  /// Offset of the first byte of each line.
  line_starts: Vec<usize>,
}

impl<'a> Positions<'a> {
  fn new(text: &'a str) -> Self {
    let ends_line = |&(offset, character): &(usize, char)| match character {
      '\n' => true,
      '\r' => !text[offset + 1..].starts_with('\n'),
      _ => false,
    };
    let after = |(offset, _)| offset + 1;
    Self {
      text,
      line_starts: std::iter::once(0)
        .chain(text.char_indices().filter(ends_line).map(after))
        .collect(),
    }
  }

  fn position(&self, offset: usize) -> Position {
    let line = self.line_starts.partition_point(|&start| start <= offset) - 1;
    let before = &self.text[self.line_starts[line]..offset];
    Position::new(line as u32, before.encode_utf16().count() as u32)
  }

  fn range(&self, span: Span) -> Range {
    Range::new(
      self.position(span.start.offset),
      self.position(span.end.offset),
    )
  }
}

/// Find everything that is wrong with a file. `path` is `None` if it was never saved, and
/// `open_files` has the contents of other files that may differ from the disk, by canonical path.
pub fn diagnostics(
  text: &str,
  path: Option<&Path>,
  open_files: HashMap<PathBuf, String>,
) -> Vec<Diagnostic> {
  let positions = Positions::new(text);
  let mut diagnostics = Vec::new();
  let mut add = |severity, span, message| {
    diagnostics.push(Diagnostic {
      range: positions.range(span),
      severity: Some(severity),
      source: Some("lynxscript".to_string()),
      message,
      ..Default::default()
    });
  };

  let Parsed {
    mut program,
    errors,
  } = Parser::new().parse_with_recovery(text);
  let mut is_missing_names = !errors.is_empty();
  for error in errors {
    add(DiagnosticSeverity::ERROR, error.span, error.message);
  }

  let mut compiler = match path {
    Some(path) => Compiler::new_for_file(program, path),
    None => {
      // Relative imports can't be found without knowing where the file is
      program.import_statements.retain(|import| {
        let is_absolute = Path::new(&import.path.value).is_absolute();
        if !is_absolute {
          is_missing_names = true;
          add(
            DiagnosticSeverity::INFORMATION,
            import.path.span,
            "Save this file to check its imports".to_string(),
          );
        }
        is_absolute
      });
      Compiler::new(program)
    }
  };
  compiler.set_open_files(open_files);
  if is_missing_names {
    compiler.allow_missing_names();
  }

  let errors = compiler.compile().err().unwrap_or_default();
  let mut in_imports: Vec<(Span, String, usize)> = Vec::new();
  for error in errors {
    let Some(span) = error.imported_at else {
      add(
        DiagnosticSeverity::ERROR,
        error.location.span,
        error.message,
      );
      continue;
    };
    // The place of the error is in another file, so show it at the import
    match in_imports.iter_mut().find(|import| import.0 == span) {
      Some((_, _, others)) => *others += 1,
      None => {
        let message = format!("Error in {}: {}", error.location, error.message);
        in_imports.push((span, message, 0));
      }
    }
  }
  for (span, mut message, others) in in_imports {
    if others > 0 {
      message += &format!(" (and {others} more)");
    }
    add(DiagnosticSeverity::ERROR, span, message);
  }

  // Warnings about imported files don't stop this one from working, so those files show them
  for warning in compiler.warnings() {
    if warning.location.path.as_deref() == compiler.source_path() {
      add(
        DiagnosticSeverity::WARNING,
        warning.location.span,
        warning.message.clone(),
      );
    }
  }
  diagnostics
}

/// Find the names of the values that events provide, to show before the author's event parameters.
pub fn inlay_hints(text: &str) -> Vec<InlayHint> {
  let positions = Positions::new(text);
  let program = Parser::new().parse_with_recovery(text).program;
  let mut hints = Vec::new();
  for item in &program.main_block {
    let Item::EventHandler(handler) = item else {
      continue;
    };
    let Some(event) = events::find(&handler.event.name.value, handler.event.target_kind()) else {
      continue;
    };
    for (parameter, provided) in handler.parameters.iter().zip(event.parameters) {
      hints.push(InlayHint {
        position: positions.position(parameter.span.start.offset),
        label: format!("{}:", provided.name).into(),
        kind: Some(InlayHintKind::PARAMETER),
        text_edits: None,
        tooltip: None,
        padding_left: None,
        padding_right: Some(true),
        data: None,
      });
    }
  }
  hints
}
