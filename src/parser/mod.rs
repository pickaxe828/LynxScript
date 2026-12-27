use pest::{Parser as _Parser, iterators::Pair, iterators::Pairs, pratt_parser::PrattParser};
use pest_derive::Parser as _Parser;

use crate::events;

mod recovery;
mod span;
mod test;

pub use span::{Lines, Span, Spanned};

pub type Identifier = Spanned<String>;

#[derive(Debug, PartialEq, Clone, Default)]
pub struct Program {
  pub import_statements: Vec<ImportStatement>,
  pub main_block: Vec<Item>,
}

#[derive(Debug, PartialEq, Clone)]
pub struct ImportStatement {
  pub identifiers: Vec<Identifier>,
  /// The span includes the quotes.
  pub path: Spanned<String>,
  pub is_site: bool,
}

#[derive(Debug, PartialEq, Clone)]
pub enum Item {
  Attribute(Spanned<Attribute>),
  FunctionDeclaration(FunctionDeclaration),
  EventHandler(EventHandler),
}

#[derive(Debug, PartialEq, Clone)]
pub enum Attribute {
  Inline,
  ExportAs(String),
}

#[derive(Debug, PartialEq, Clone)]
pub struct FunctionDeclaration {
  pub name: Identifier,
  pub parameters: Vec<Expression>,
  pub body: Vec<Statement>,
}

/// An `on` block.
#[derive(Debug, PartialEq, Clone)]
pub struct EventHandler {
  pub event: EventReference,
  /// Names for the values the event provides, where `_` skips one.
  pub parameters: Vec<Identifier>,
  pub body: Vec<Statement>,
}

/// The event an `on` block handles, which may not exist.
#[derive(Debug, PartialEq, Clone)]
pub struct EventReference {
  pub target: Option<EventTarget>,
  pub name: Identifier,
}

#[derive(Debug, PartialEq, Clone)]
pub enum EventTarget {
  UIObject(Identifier),
  /// `key("E")`, where the span includes the quotes.
  Key(Spanned<String>),
  /// `key` without a name
  AnyKey,
}

impl EventReference {
  pub fn target_kind(&self) -> events::Target {
    match self.target {
      None => events::Target::None,
      Some(EventTarget::UIObject(_)) => events::Target::UIObject,
      Some(EventTarget::Key(_)) => events::Target::Key,
      Some(EventTarget::AnyKey) => events::Target::AnyKey,
    }
  }
}

impl std::fmt::Display for EventReference {
  fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
    match &self.target {
      None => {}
      Some(EventTarget::UIObject(name)) => write!(f, "{}.", name.value)?,
      Some(EventTarget::Key(name)) => write!(f, "key(\"{}\").", name.value)?,
      Some(EventTarget::AnyKey) => write!(f, "key.")?,
    }
    write!(f, "{}", self.name.value)
  }
}

#[derive(Debug, PartialEq, Clone)]
pub enum Statement {
  Expression { expr: Expression },
  Assignment { lhs: Expression, rhs: Expression },
}

impl Statement {
  /// Where the statement is, without the `let` and the semicolon.
  pub fn span(&self) -> Span {
    match self {
      Statement::Expression { expr } => expr.span,
      Statement::Assignment { lhs, rhs } => lhs.span.to(rhs.span),
    }
  }
}

#[derive(Debug, PartialEq, Clone)]
pub enum Literal {
  Integer(String),
  Float(String),
  String(String),
  RawString(String),
  Bool(bool),
}

pub type Expression = Spanned<ExpressionKind>;

#[derive(Debug, PartialEq, Clone)]
pub enum ExpressionKind {
  // TODO: Implement other expression types
  Literal(Literal),
  CWScriptBlockID(String),
  Identifier(String),
  BinOperation {
    lhs: Box<Expression>,
    op: BinOperator,
    rhs: Box<Expression>,
  },
  UnaryOperation {
    op: UnaryOperator,
    expr: Box<Expression>,
  },
  Call {
    // Identifier or CWScriptBlockID
    function: Box<Expression>,
    arguments: Vec<Expression>,
  },
}

#[derive(Debug, PartialEq, Clone)]
pub enum BinOperator {
  Addition,
  Subtraction,
  Multiplication,
  Division,
  Power,
  Dot,
  Comma,
}

#[derive(Debug, PartialEq, Clone)]
pub enum UnaryOperator {
  NumeralNegation,
  LogicalNegation,
}

/// Something that isn't valid LynxScript, whatever the names in it mean.
#[derive(Debug, PartialEq, Clone)]
pub struct SyntaxError {
  pub message: String,
  pub span: Span,
}

impl std::fmt::Display for SyntaxError {
  fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
    write!(f, "{}: {}", self.span.start, self.message)
  }
}

impl std::error::Error for SyntaxError {}

/// What could be read from a source file.
#[derive(Debug, PartialEq, Clone)]
pub struct Parsed {
  /// Leaves out what has syntax errors.
  pub program: Program,
  /// In the order of the file.
  pub errors: Vec<SyntaxError>,
}

/// How much stack a thread needs to parse and compile code that is as deep as the limits below
/// allow. In a debug build, that takes up to 9 KB for each parenthesis and 6 KB for each step of
/// depth, so less than half of this. Threads usually have less, depending on the operating system.
pub const STACK_SIZE: usize = 64 * 1024 * 1024;
/// How many parentheses can be open at once.
const MAX_NESTING: usize = 1000;
/// How deep an expression's tree can be, which also grows with every operator in a row.
const MAX_DEPTH: usize = 4000;

// Defines the associativity and precedence of operators
lazy_static::lazy_static! {
  static ref PRATT_PARSER: PrattParser<Rule> = {
    use pest::pratt_parser::{Assoc::*, Op};
    use Rule::*;

    // Precedence is defined lowest to highest
    PrattParser::new()
      // Addition and subtract have equal precedence
      .op(Op::infix(Comma, Left))
      .op(Op::infix(Dot, Left))
      .op(Op::infix(Addition, Left) | Op::infix(Subtraction, Left))
      .op(Op::infix(Multiplication, Left) | Op::infix(Division, Left))
      .op(Op::infix(Power, Left))

      .op(Op::prefix(NumeralNegation) | Op::prefix(LogicalNegation))

      .op(Op::postfix(CallExpression))
  };
}

#[derive(_Parser)]
#[grammar = "grammar.pest"] // relative to src
pub struct Parser;

impl Parser {
  pub fn new() -> Self {
    Parser {}
  }

  /// Parse a program, or return its first syntax error.
  pub fn parse_program_from_str(&self, source: &str) -> Result<Program, anyhow::Error> {
    let Parsed { program, errors } = self.parse_with_recovery(source);
    let rest = errors.len().saturating_sub(1);
    match errors.into_iter().next() {
      None => Ok(program),
      Some(error) if rest == 0 => Err(error.into()),
      Some(error) => anyhow::bail!("{error} (and {rest} more)"),
    }
  }

  /// Parse a program, going on after syntax errors.
  pub fn parse_with_recovery(&self, source: &str) -> Parsed {
    let lines = Lines::new(source);
    let builder = Builder {
      lines: &lines,
      base: 0,
    };
    if recovery::first_too_nested(source).is_none()
      && let Ok(mut pairs) = Parser::parse(Rule::program, source)
    {
      return builder.build_program(pairs.next().expect("Program should match once"));
    }
    recovery::parse(source, builder)
  }
}

/// Adds an item to a program, unless it has attributes that it can't have.
fn push_item(program: &mut Program, item: Item) -> Result<(), SyntaxError> {
  let mut result = Ok(());
  if matches!(item, Item::EventHandler(_)) {
    while let Some(Item::Attribute(attribute)) = program
      .main_block
      .pop_if(|item| matches!(item, Item::Attribute(_)))
    {
      result = Err(SyntaxError {
        message: "Attributes can't be used on `on` blocks".to_string(),
        span: attribute.span,
      });
    }
  }
  program.main_block.push(item);
  result
}

/// Get the contents of a string literal.
fn unquote(literal: &str) -> String {
  literal[1..literal.len() - 1].to_string()
}

/// Turns pest's pairs into a syntax tree.
struct Builder<'a> {
  lines: &'a Lines,
  /// Where in the file the text starts that pest was given.
  base: usize,
}

impl Builder<'_> {
  fn span(&self, pair: &Pair<Rule>) -> Span {
    let span = pair.as_span();
    self
      .lines
      .span(self.base + span.start()..self.base + span.end())
  }

  fn build_program(&self, input: Pair<Rule>) -> Parsed {
    let mut program = Program::default();
    let mut errors = Vec::new();
    for pair in input.into_inner() {
      match pair.as_rule() {
        Rule::ImportStatementList => {
          program.import_statements = pair
            .into_inner()
            .map(|import| self.build_import_statement(import))
            .collect();
        }
        Rule::EOI => {}
        _ => {
          let result = self
            .build_item(pair)
            .and_then(|item| push_item(&mut program, item));
          errors.extend(result.err());
        }
      }
    }
    Parsed { program, errors }
  }

  /// Build an attribute, a function declaration or an `on` block.
  fn build_item(&self, input: Pair<Rule>) -> Result<Item, SyntaxError> {
    match input.as_rule() {
      Rule::Attribute => Ok(Item::Attribute(self.build_attribute(input)?)),
      Rule::FunctionDeclaration => self.build_function(input.into_inner()),
      Rule::EventHandler => self.build_event_handler(input.into_inner()),
      rule => unreachable!("Expected item, found {:?}", rule),
    }
  }

  fn build_attribute(&self, input: Pair<Rule>) -> Result<Spanned<Attribute>, SyntaxError> {
    let span = self.span(&input);
    let inner = input.into_inner();
    let name = inner
      .find_first_tagged("attr_name")
      .expect("There should be attribute name in attribute")
      .as_str();
    let content = inner
      .find_first_tagged("attr_content")
      .map(|content| unquote(content.as_str()));
    let attribute = match name {
      "inline" => Attribute::Inline,
      "export_as" => Attribute::ExportAs(content.unwrap_or(name.to_string())),
      _ => {
        return Err(SyntaxError {
          message: format!("Unknown attribute `{name}`"),
          span,
        });
      }
    };
    Ok(Spanned::new(attribute, span))
  }

  /// Build a function from its header, with the body if there is one.
  fn build_function(&self, input: Pairs<Rule>) -> Result<Item, SyntaxError> {
    let mut name = None;
    let mut parameters = Vec::new();
    let mut body = Vec::new();
    for pair in input {
      match pair.as_rule() {
        Rule::Identifier => name = Some(self.build_identifier(&pair)),
        Rule::Expression => parameters = self.build_list(pair, 0)?,
        Rule::Block => body = self.build_block(pair)?,
        Rule::EOI => {}
        rule => unreachable!("Unexpected rule in function: {:?}", rule),
      }
    }
    Ok(Item::FunctionDeclaration(FunctionDeclaration {
      name: name.expect("Function should have a name"),
      parameters,
      body,
    }))
  }

  /// Build an `on` block from its header, with the body if there is one.
  fn build_event_handler(&self, input: Pairs<Rule>) -> Result<Item, SyntaxError> {
    let mut event = None;
    let mut parameters = Vec::new();
    let mut body = Vec::new();
    for pair in input {
      match pair.as_rule() {
        Rule::Event => event = Some(self.build_event(pair)?),
        Rule::EventParameters => {
          parameters = pair
            .into_inner()
            .flat_map(|list| self.build_identifier_list(list))
            .collect();
        }
        Rule::Block => body = self.build_block(pair)?,
        Rule::EOI => {}
        rule => unreachable!("Unexpected rule in `on` block: {:?}", rule),
      }
    }
    Ok(Item::EventHandler(EventHandler {
      event: event.expect("`on` should be followed by an event"),
      parameters,
      body,
    }))
  }

  fn build_event(&self, input: Pair<Rule>) -> Result<EventReference, SyntaxError> {
    let mut first = None;
    let mut key = None;
    let mut second = None;
    for pair in input.into_inner() {
      match pair.as_node_tag() {
        Some("first") => first = Some(self.build_identifier(&pair)),
        Some("key") => {
          let literal = pair
            .into_inner()
            .next()
            .expect("Key name should be a string");
          key = Some(self.build_string(&literal));
        }
        Some("second") => second = Some(self.build_identifier(&pair)),
        tag => unreachable!("Unexpected tag in event: {:?}", tag),
      }
    }
    let first = first.expect("Event should start with a name");

    if first.value != "key" {
      if key.is_some() {
        return Err(SyntaxError {
          message: format!(
            "`{}` can't be followed by a string, only `key` can",
            first.value
          ),
          span: first.span,
        });
      }
      return Ok(match second {
        Some(name) => EventReference {
          target: Some(EventTarget::UIObject(first)),
          name,
        },
        None => EventReference {
          target: None,
          name: first,
        },
      });
    }
    let name = second.ok_or_else(|| SyntaxError {
      message:
        "`key` needs an event, use `key(\"E\").pressed` for one key or `key.pressed` for any key"
          .to_string(),
      span: first.span,
    })?;
    Ok(EventReference {
      target: Some(key.map_or(EventTarget::AnyKey, EventTarget::Key)),
      name,
    })
  }

  fn build_block(&self, input: Pair<Rule>) -> Result<Vec<Statement>, SyntaxError> {
    input
      .into_inner()
      .map(|statement| self.build_statement(statement))
      .collect()
  }

  fn build_statement(&self, input: Pair<Rule>) -> Result<Statement, SyntaxError> {
    match input.as_rule() {
      Rule::ExpressionStatement => {
        let expression = input
          .into_inner()
          .next()
          .expect("Statement should not be empty");
        Ok(Statement::Expression {
          expr: self.build_expression(expression, 0)?,
        })
      }
      Rule::AssignmentStatement => {
        let assignment = input
          .into_inner()
          .next()
          .expect("Assignment should not be empty");
        let mut lhs = None;
        let mut rhs = None;
        for pair in assignment.into_inner() {
          match pair.as_node_tag() {
            Some("lhs") => lhs = Some(self.build_primary(pair, 0)?),
            Some("rhs") => rhs = Some(self.build_expression(pair, 0)?),
            tag => unreachable!("Unexpected tag in assignment: {:?}", tag),
          }
        }
        Ok(Statement::Assignment {
          lhs: lhs.expect("Assignment should have a left side"),
          rhs: rhs.expect("Assignment should have a right side"),
        })
      }
      rule => unreachable!("Expected statement, found {:?}", rule),
    }
  }

  fn build_primary(&self, input: Pair<Rule>, depth: usize) -> Result<Expression, SyntaxError> {
    let span = self.span(&input);
    let text = input.as_str();
    let kind = match input.as_rule() {
      Rule::Expression => return self.build_expression(input, depth),
      Rule::CWScriptBlockID => ExpressionKind::CWScriptBlockID(text[1..].to_string()),
      Rule::Identifier => ExpressionKind::Identifier(text.to_string()),
      Rule::raw_string_literal => ExpressionKind::Literal(Literal::RawString(unquote(&text[1..]))),
      Rule::string_literal => ExpressionKind::Literal(Literal::String(unquote(text))),
      Rule::float_literal => ExpressionKind::Literal(Literal::Float(text.to_string())),
      Rule::number_literal => ExpressionKind::Literal(Literal::Integer(text.to_string())),
      Rule::boolean_literal => ExpressionKind::Literal(Literal::Bool(text == "true")),
      rule => unreachable!("Expected primary expression, found {:?}", rule),
    };
    Ok(Spanned::new(kind, span))
  }

  fn build_expression(&self, input: Pair<Rule>, depth: usize) -> Result<Expression, SyntaxError> {
    self.build_operations(input.into_inner().collect(), depth)
  }

  /// Build what is separated by commas in an expression.
  fn build_list(&self, input: Pair<Rule>, depth: usize) -> Result<Vec<Expression>, SyntaxError> {
    // Split here instead of taken from the finished tree, as that would be deeper for longer lists
    let pairs: Vec<_> = input.into_inner().collect();
    let mut list = Vec::new();
    for part in pairs.split(|pair| pair.as_rule() == Rule::Comma) {
      Self::flatten_commas(self.build_operations(part.to_vec(), depth)?, &mut list);
    }
    Ok(list)
  }

  fn flatten_commas(input: Expression, list: &mut Vec<Expression>) {
    match input.value {
      ExpressionKind::BinOperation {
        lhs,
        op: BinOperator::Comma,
        rhs,
      } => {
        Self::flatten_commas(*lhs, list);
        list.push(*rhs);
      }
      _ => list.push(input),
    }
  }

  /// Build a chain of operands and operators, which is `depth` levels deep in its expression.
  fn build_operations(
    &self,
    pairs: Vec<Pair<Rule>>,
    depth: usize,
  ) -> Result<Expression, SyntaxError> {
    let is_operator = |pair: &&Pair<Rule>| {
      !matches!(
        pair.as_rule(),
        Rule::Expression
          | Rule::CWScriptBlockID
          | Rule::Identifier
          | Rule::raw_string_literal
          | Rule::string_literal
          | Rule::float_literal
          | Rule::number_literal
          | Rule::boolean_literal
      )
    };
    let depth = depth + 1 + pairs.iter().filter(is_operator).count();
    if depth > MAX_DEPTH {
      let first = self.span(&pairs[0]);
      let last = self.span(&pairs[pairs.len() - 1]);
      return Err(SyntaxError {
        message: "This expression is too long, split it up".to_string(),
        span: first.to(last),
      });
    }

    PRATT_PARSER
      .map_primary(|primary| self.build_primary(primary, depth))
      .map_infix(|lhs, op, rhs| {
        let (lhs, rhs) = (lhs?, rhs?);
        let op = match op.as_rule() {
          Rule::Addition => BinOperator::Addition,
          Rule::Subtraction => BinOperator::Subtraction,
          Rule::Multiplication => BinOperator::Multiplication,
          Rule::Division => BinOperator::Division,
          Rule::Power => BinOperator::Power,
          Rule::Dot => BinOperator::Dot,
          Rule::Comma => BinOperator::Comma,
          rule => unreachable!("Expected infix operation, found {:?}", rule),
        };
        let span = lhs.span.to(rhs.span);
        let (lhs, rhs) = (Box::new(lhs), Box::new(rhs));
        Ok(Spanned::new(
          ExpressionKind::BinOperation { lhs, op, rhs },
          span,
        ))
      })
      .map_prefix(|prefix, expr| {
        let expr = expr?;
        let span = self.span(&prefix).to(expr.span);
        let op = match prefix.as_rule() {
          Rule::NumeralNegation => UnaryOperator::NumeralNegation,
          Rule::LogicalNegation => UnaryOperator::LogicalNegation,
          rule => unreachable!("Expected prefix operation, found {:?}", rule),
        };
        let expr = Box::new(expr);
        Ok(Spanned::new(
          ExpressionKind::UnaryOperation { op, expr },
          span,
        ))
      })
      .map_postfix(|function, call| {
        let function = function?;
        let span = function.span.to(self.span(&call));
        let arguments = match call.into_inner().next() {
          Some(arguments) => self.build_list(arguments, depth)?,
          None => Vec::new(),
        };
        let function = Box::new(function);
        Ok(Spanned::new(
          ExpressionKind::Call {
            function,
            arguments,
          },
          span,
        ))
      })
      .parse(pairs.into_iter())
  }

  fn build_import_statement(&self, input: Pair<Rule>) -> ImportStatement {
    let mut identifiers = Vec::new();
    let mut is_site = false;
    let mut path = None;
    for pair in input.into_inner() {
      match pair.as_rule() {
        Rule::IdentifierList => identifiers = self.build_identifier_list(pair),
        Rule::SiteKeyword => is_site = true,
        Rule::string_literal => path = Some(self.build_string(&pair)),
        rule => unreachable!("Unexpected rule in import statement: {:?}", rule),
      }
    }
    ImportStatement {
      identifiers,
      path: path.expect("Import statement should have a path"),
      is_site,
    }
  }

  fn build_identifier_list(&self, input: Pair<Rule>) -> Vec<Identifier> {
    input
      .into_inner()
      .map(|identifier| self.build_identifier(&identifier))
      .collect()
  }

  fn build_identifier(&self, input: &Pair<Rule>) -> Identifier {
    Spanned::new(input.as_str().to_string(), self.span(input))
  }

  fn build_string(&self, input: &Pair<Rule>) -> Spanned<String> {
    Spanned::new(unquote(input.as_str()), self.span(input))
  }
}
