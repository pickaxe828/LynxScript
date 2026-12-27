//! Reads as much as possible of a file that has syntax errors.
//!
//! The grammar can't continue after an error, so the file is cut into statements and headers of
//! functions and `on` blocks first, and the grammar is used on each of them. An error can't affect
//! more than its own piece then.

use std::ops::Range;

use pest::Parser as _;
use pest::error::InputLocation;
use pest::iterators::Pairs;

use super::{Builder, Item, MAX_NESTING, Parsed, Parser, Program, Rule, Statement, SyntaxError};
use super::{Span, push_item};

#[derive(Debug, PartialEq, Clone, Copy)]
enum TokenKind {
  Word,
  Text,
  UnclosedText,
  Symbol,
}

/// The smallest piece of source code. Whitespace and comments are left out.
#[derive(Debug, Clone)]
struct Token {
  kind: TokenKind,
  range: Range<usize>,
  starts_line: bool,
}

/// How to read a string that isn't closed on the line where it starts.
#[derive(PartialEq, Clone, Copy)]
enum Strings {
  /// Like the grammar: it goes on until the next quote.
  Exact,
  /// Only go on if the next quote looks like the end of this string and not like the start of
  /// another one. Otherwise, a missing quote would turn all strings after it inside out.
  Guess,
}

fn tokenize(source: &str, strings: Strings) -> Vec<Token> {
  let mut tokens = Vec::new();
  let mut starts_line = true;
  let mut at = 0;
  let mut line_end = 0;
  while let Some(character) = source[at..].chars().next() {
    let rest = &source[at..];
    if line_end <= at {
      line_end = at + rest.find(['\n', '\r']).unwrap_or(rest.len());
    }
    let line_length = line_end.saturating_sub(at);
    let (kind, length) = match character {
      '\n' | '\r' => {
        starts_line = true;
        at += 1;
        continue;
      }
      ' ' | '\t' => {
        at += 1;
        continue;
      }
      '/' if rest.starts_with("//") => {
        at += line_length;
        continue;
      }
      '"' => match rest[1..].find('"').map(|index| index + 2) {
        Some(length)
          if length <= line_length
            || strings == Strings::Exact
            || rest[length..]
              .trim_start()
              .starts_with([',', ')', ';', ']', '+', '-', '*', '/', '.']) =>
        {
          (TokenKind::Text, length)
        }
        _ => (
          TokenKind::UnclosedText,
          rest[..line_length].trim_end().len(),
        ),
      },
      _ => {
        let is_word = |character: char| character.is_alphanumeric() || character == '_';
        match rest.find(|character| !is_word(character)) {
          Some(0) => (TokenKind::Symbol, character.len_utf8()),
          length => (TokenKind::Word, length.unwrap_or(rest.len())),
        }
      }
    };
    tokens.push(Token {
      kind,
      range: at..at + length,
      starts_line,
    });
    starts_line = false;
    at += length;
  }
  tokens
}

/// Find the first parenthesis that is inside too many others. The grammar would run out of stack.
pub fn first_too_nested(source: &str) -> Option<usize> {
  let mut open = 0_usize;
  for token in tokenize(source, Strings::Exact) {
    match &source[token.range.clone()] {
      "(" => open += 1,
      ")" => open = open.saturating_sub(1),
      _ => {}
    }
    if open > MAX_NESTING {
      return Some(token.range.start);
    }
  }
  None
}

pub fn parse(source: &str, builder: Builder) -> Parsed {
  // Needed to know which symbols were expected
  pest::set_error_detail(true);
  let mut recovery = Recovery {
    source,
    tokens: tokenize(source, Strings::Guess),
    at: 0,
    builder,
    program: Program::default(),
    errors: Vec::new(),
  };
  recovery.parse_items();
  let Recovery {
    program,
    mut errors,
    tokens,
    builder,
    ..
  } = recovery;
  if errors.is_empty() {
    // The pieces were read differently than the whole, but the file is still invalid
    let range = tokens.first().map_or(0..0, |token| token.range.clone());
    errors.push(SyntaxError {
      message: "This file has a syntax error".to_string(),
      span: builder.lines.span(range),
    });
  }
  errors.sort_by_key(|error| error.span.start.offset);
  Parsed { program, errors }
}

struct Recovery<'a> {
  source: &'a str,
  tokens: Vec<Token>,
  /// Index of the next token.
  at: usize,
  builder: Builder<'a>,
  program: Program,
  errors: Vec<SyntaxError>,
}

impl Recovery<'_> {
  fn text(&self, index: usize) -> &str {
    self
      .tokens
      .get(index)
      .map_or("", |token| &self.source[token.range.clone()])
  }

  fn span(&self, index: usize) -> Span {
    self.builder.lines.span(self.tokens[index].range.clone())
  }

  fn error(&mut self, span: Span, message: impl Into<String>) {
    self.errors.push(SyntaxError {
      message: message.into(),
      span,
    });
  }

  /// Describe a token that shouldn't be there.
  fn unexpected(&self, index: usize) -> String {
    let token = &self.tokens[index];
    let text = self.text(index);
    match token.kind {
      TokenKind::Text | TokenKind::UnclosedText => "Unexpected string".to_string(),
      _ if text.len() > 40 => "Unexpected text".to_string(),
      _ => format!("Unexpected `{text}`"),
    }
  }

  /// Whether the token starts an import, an attribute, a function or an `on` block. These are all
  /// reserved words, but someone may still use them as names by mistake.
  fn is_item(&self, index: usize) -> bool {
    match self.text(index) {
      "import" | "function" | "on" => !matches!(self.text(index + 1), "," | "}" | ")"),
      "#" => self.text(index + 1) == "[",
      _ => false,
    }
  }

  /// Whether the token starts a line with an item.
  fn starts_item(&self, index: usize) -> bool {
    self.is_item(index) && self.tokens[index].starts_line
  }

  /// Whether the token is a string that took the rest of its line with it.
  fn is_unclosed(&self, index: usize) -> bool {
    self.tokens[index].kind == TokenKind::UnclosedText
  }

  /// Find the first token after the next one that ends a piece, or the end of the file.
  fn find_end(&self, is_end: impl Fn(usize) -> bool) -> usize {
    (self.at + 1..self.tokens.len())
      .find(|&index| is_end(index) || self.is_unclosed(index - 1))
      .unwrap_or(self.tokens.len())
  }

  fn skip_to_item(&mut self) {
    self.at = self.find_end(|index| {
      self.starts_item(index)
        || self.is_item(index) && matches!(self.text(index - 1), "}" | ";" | "]")
    });
  }

  fn parse_items(&mut self) {
    while self.at < self.tokens.len() {
      match self.text(self.at) {
        "import" => self.parse_import(),
        "function" | "on" => self.parse_block_item(),
        "#" if self.is_item(self.at) => self.parse_attribute(),
        _ => {
          let message = format!(
            "{}, expected a function or an `on` block",
            self.unexpected(self.at)
          );
          self.error(self.span(self.at), message);
          self.skip_to_item();
        }
      }
    }
  }

  fn parse_import(&mut self) {
    let start = self.at;
    let end = self.find_end(|index| self.starts_item(index) || self.text(index - 1) == ";");
    let import = self.parse_piece(Rule::SingleImport, start..end, |builder, mut pairs| {
      let pair = pairs.next().expect("There should be an import statement");
      Ok(builder.build_import_statement(pair))
    });
    if let Some(import) = import {
      if !self.program.main_block.is_empty() {
        self.error(
          self.span(start),
          "Imports must come before functions and `on` blocks",
        );
      }
      self.program.import_statements.push(import);
    }
  }

  fn parse_attribute(&mut self) {
    let end = self.find_end(|index| self.tokens[index].starts_line || self.text(index - 1) == "]");
    let attribute = self.parse_piece(Rule::SingleAttribute, self.at..end, |builder, mut pairs| {
      builder.build_item(pairs.next().expect("There should be an attribute"))
    });
    if let Some(attribute) = attribute {
      self.program.main_block.push(attribute);
    }
  }

  /// Parse a function or an `on` block.
  fn parse_block_item(&mut self) {
    let start = self.at;
    let errors_before = self.errors.len();
    let end =
      self.find_end(|index| matches!(self.text(index), "{" | "}" | ";") || self.starts_item(index));
    let header = if self.text(start) == "function" {
      self.parse_piece(
        Rule::SingleFunctionHeader,
        start..end,
        |builder, pairs: Pairs<Rule>| builder.build_function(pairs),
      )
    } else {
      let position = self.span(start).start;
      self.parse_piece(Rule::SingleEventHeader, start..end, |builder, pairs| {
        builder.build_event_handler(pairs, position)
      })
    };

    let mut block = Vec::new();
    if self.text(end) == "{" {
      self.at = end;
      block = self.parse_block(start);
    } else {
      if self.errors.len() == errors_before {
        self.error(self.span(end - 1), "Expected `{` after this");
      }
      self.at = end;
      if end < self.tokens.len() && !self.starts_item(end) {
        self.skip_to_item();
      }
    }

    let Some(mut item) = header else {
      // These belong to the item that is left out
      while let Some(Item::Attribute(_)) = self.program.main_block.last() {
        self.program.main_block.pop();
      }
      return;
    };
    if let Item::FunctionDeclaration(super::FunctionDeclaration { body, .. })
    | Item::EventHandler(super::EventHandler { body, .. }) = &mut item
    {
      *body = block;
    }
    self.errors.extend(push_item(&mut self.program, item).err());
  }

  /// Parse the block that starts at the next token, which belongs to the item at `item`.
  fn parse_block(&mut self, item: usize) -> Vec<Statement> {
    let open = self.at;
    let indentation = self.span(item).start.column;
    // An item that isn't indented more than the block's own item can't be inside of the block
    let is_outside = |this: &Self, index: usize| {
      this.starts_item(index) && this.span(index).start.column <= indentation
    };

    self.at += 1;
    let mut statements = Vec::new();
    loop {
      if self.at >= self.tokens.len() || is_outside(self, self.at) {
        self.error(self.span(open), "This `{` is never closed");
        return statements;
      }
      if self.text(self.at) == "}" {
        self.at += 1;
        return statements;
      }

      let mut open_braces = 0;
      let mut end = self.at;
      while end < self.tokens.len() && !is_outside(self, end) {
        match self.text(end) {
          "{" => open_braces += 1,
          "}" if open_braces == 0 => break,
          "}" => open_braces -= 1,
          _ => {}
        }
        end += 1;
        let is_done = match self.text(end - 1) {
          ";" => open_braces == 0,
          // Keep going for `} else {` or `});`
          "}" => open_braces == 0 && self.tokens.get(end).is_none_or(|token| token.starts_line),
          _ => open_braces == 0 && self.is_unclosed(end - 1),
        };
        if is_done {
          break;
        }
      }
      let statement =
        self.parse_piece(Rule::SingleStatement, self.at..end, |builder, mut pairs| {
          builder.build_statement(pairs.next().expect("There should be a statement"))
        });
      statements.extend(statement);
    }
  }

  /// Parse some tokens with the grammar and continue after them, or report what's wrong with them.
  fn parse_piece<T>(
    &mut self,
    rule: Rule,
    piece: Range<usize>,
    build: impl Fn(&Builder, Pairs<Rule>) -> Result<T, SyntaxError>,
  ) -> Option<T> {
    self.at = piece.end;
    if let Some(error) = self.find_error_before_parsing(rule, &piece) {
      self.errors.push(error);
      return None;
    }

    let start = self.tokens[piece.start].range.start;
    self.builder.base = start;
    let text = &self.source[start..self.tokens[piece.end - 1].range.end];
    let error = match Parser::parse(rule, text) {
      Ok(pairs) => {
        return build(&self.builder, pairs)
          .map_err(|error| self.errors.push(error))
          .ok();
      }
      Err(error) => error,
    };

    let attempts = error.parse_attempts();
    let offset = match (&attempts, error.location) {
      (Some(attempts), _) => attempts.max_position,
      (None, InputLocation::Pos(position) | InputLocation::Span((position, _))) => position,
    };
    let found = piece
      .clone()
      .find(|&index| self.tokens[index].range.end > start + offset);

    if let Some((end, symbol)) = self.find_missing_end(rule, &piece, found) {
      let last = self.tokens[end - 1].range.end;
      let completed = format!("{}{symbol}", &self.source[start..last]);
      if let Ok(pairs) = Parser::parse(rule, &completed) {
        self.error(
          self.span(end - 1),
          format!("Expected `{symbol}` after this"),
        );
        self.at = end;
        return build(&self.builder, pairs).ok();
      }
    }

    let expected = attempts.and_then(|attempts| {
      // pest doesn't export the type of these
      let tokens = attempts.expected_tokens();
      describe_expected(&tokens.iter().map(ToString::to_string).collect::<Vec<_>>())
    });
    let error = self.describe_error(rule, piece, found, expected);
    self.errors.push(error);
    None
  }

  /// Find what the grammar can't handle, or wouldn't explain well.
  fn find_error_before_parsing(&self, rule: Rule, piece: &Range<usize>) -> Option<SyntaxError> {
    if let Some(index) = piece.clone().find(|&index| self.is_unclosed(index)) {
      return Some(SyntaxError {
        message: "This string is never closed".to_string(),
        span: self.span(index),
      });
    }
    if rule == Rule::SingleStatement && self.is_item(piece.start) {
      return Some(SyntaxError {
        message: format!(
          "{}, it can't be inside a block",
          self.unexpected(piece.start)
        ),
        span: self.span(piece.start),
      });
    }
    let start = self.tokens[piece.start].range.start;
    let end = self.tokens[piece.end - 1].range.end;
    let offset = start + first_too_nested(&self.source[start..end])?;
    Some(SyntaxError {
      message: "Too many parentheses inside each other".to_string(),
      span: self.builder.lines.span(offset..offset + 1),
    })
  }

  /// If a piece may only miss its last symbol, return the end of what comes before the symbol, and
  /// the symbol. The lines after that may be fine.
  fn find_missing_end(
    &self,
    rule: Rule,
    piece: &Range<usize>,
    found: Option<usize>,
  ) -> Option<(usize, &'static str)> {
    let end = match found {
      None => piece.end,
      Some(index) if index > piece.start && self.tokens[index].starts_line => index,
      Some(_) => return None,
    };
    match rule {
      Rule::SingleStatement | Rule::SingleImport => Some((end, ";")),
      Rule::SingleFunctionHeader | Rule::SingleEventHeader => Some((end, ")")),
      _ => None,
    }
  }

  /// Explain why the grammar doesn't accept a piece. `found` is the token where it stopped, if that
  /// isn't the end.
  fn describe_error(
    &self,
    rule: Rule,
    piece: Range<usize>,
    found: Option<usize>,
    expected: Option<String>,
  ) -> SyntaxError {
    if let Some(index) = self.find_reserved_name(rule, &piece, found, expected.as_deref()) {
      let mut message = format!(
        "`{}` is a reserved word, so it can't be used as a name",
        self.text(index)
      );
      let is_site = |index: usize| self.text(index - 1) == "}" && self.text(index) == "site";
      if rule == Rule::SingleImport && (index + 1..piece.end).any(is_site) {
        message += ". Rename the UI object in CatWeb";
      }
      return SyntaxError {
        message,
        span: self.span(index),
      };
    }

    let message = match (found, expected) {
      (Some(index), _) if self.text(index) == "{" && rule == Rule::SingleStatement => {
        "Unexpected `{`, only functions and `on` blocks can have a block".to_string()
      }
      (Some(index), Some(expected)) => format!("{}, expected {expected}", self.unexpected(index)),
      (Some(index), None) => self.unexpected(index),
      (None, Some(expected)) => format!("Expected {expected} after this"),
      (None, None) => "This is incomplete".to_string(),
    };
    SyntaxError {
      message,
      span: self.span(found.unwrap_or(piece.end - 1)),
    }
  }

  /// Find the reserved word that made the grammar stop, if it's written where a name should be.
  fn find_reserved_name(
    &self,
    rule: Rule,
    piece: &Range<usize>,
    found: Option<usize>,
    expected: Option<&str>,
  ) -> Option<usize> {
    let is_reserved_name = |index: usize| match self.text(index) {
      // Someone may try to write a function without a name
      "function" if rule == Rule::SingleStatement => self.text(index + 1) != "(",
      "import" | "function" | "let" | "on" => true,
      // These are fine in expressions, where the grammar expects something else after them
      "true" | "false" => matches!(expected, None | Some("a name")),
      _ => false,
    };
    // The grammar only notices some reserved words after reading them
    let stopped_at = found.unwrap_or(piece.end);
    [stopped_at, stopped_at - 1]
      .into_iter()
      .filter(|index| (piece.start + 1..piece.end).contains(index))
      .find(|&index| is_reserved_name(index))
  }
}

/// Describe what the grammar expected, or return None if there are too many possibilities.
fn describe_expected(symbols: &[String]) -> Option<String> {
  let contains = |symbol: &str| symbols.iter().any(|expected| expected == symbol);
  // Only expressions can start with it
  if contains("!") {
    return Some("an expression".to_string());
  }
  if let Some(symbol) = [";", ")", "]", "}", "{", "=", "from", "(", ".", "["]
    .iter()
    .find(|symbol| contains(symbol))
  {
    return Some(format!("`{symbol}`"));
  }
  if contains("\"") {
    return Some("a string".to_string());
  }
  contains("_").then(|| "a name".to_string())
}
