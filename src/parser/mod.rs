use pest::{Parser as _Parser, iterators::Pair, iterators::Pairs, pratt_parser::PrattParser};
use pest_derive::Parser as _Parser;

mod test;

// TODO: Carry source code span in the AST for better error reporting in the future.

#[derive(Debug, PartialEq, Clone)]
pub struct Program {
  pub import_statements: Vec<ImportStatement>,
  pub main_block: Vec<Item>,
}

#[derive(Debug, PartialEq, Clone)]
pub struct ImportStatement {
  pub identifiers: Vec<String>,
  pub path: String,
  pub is_site: bool,
}

#[derive(Debug, PartialEq, Clone)]
pub enum Item {
  Attribute(Attribute),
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
  pub name: String,
  pub parameters: Vec<Expression>,
  pub body: Vec<Statement>,
}

/// Line and column in a source file, counted from 1.
#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub struct Position {
  pub line: usize,
  pub column: usize,
}

impl Position {
  fn of(pair: &Pair<Rule>) -> Self {
    let (line, column) = pair.line_col();
    Self { line, column }
  }
}

impl std::fmt::Display for Position {
  fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
    write!(f, "{}:{}", self.line, self.column)
  }
}

/// An `on` block.
#[derive(Debug, PartialEq, Clone)]
pub struct EventHandler {
  pub event: Event,
  /// Names for the values the event provides, where `_` skips one.
  pub parameters: Vec<String>,
  pub body: Vec<Statement>,
  pub position: Position,
}

/// The event an `on` block handles, which may not exist.
#[derive(Debug, PartialEq, Clone)]
pub struct Event {
  pub target: Option<EventTarget>,
  pub name: String,
}

#[derive(Debug, PartialEq, Clone)]
pub enum EventTarget {
  UIObject(String),
  /// `key("E")`
  Key {
    name: String,
    position: Position,
  },
  /// `key` without a name
  AnyKey,
}

impl std::fmt::Display for Event {
  fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
    match &self.target {
      None => {}
      Some(EventTarget::UIObject(name)) => write!(f, "{}.", name)?,
      Some(EventTarget::Key { name, .. }) => write!(f, "key(\"{}\").", name)?,
      Some(EventTarget::AnyKey) => write!(f, "key.")?,
    }
    write!(f, "{}", self.name)
  }
}

#[derive(Debug, PartialEq, Clone)]
pub enum Statement {
  Expression { expr: Expression },
  Assignment { lhs: Expression, rhs: Expression },
}

#[derive(Debug, PartialEq, Clone)]
pub enum Literal {
  Integer(String),
  Float(String),
  String(String),
  RawString(String),
  Bool(bool),
}

#[derive(Debug, PartialEq, Clone)]
pub enum Expression {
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
  #[allow(dead_code)] // Calls are parsed into `Expression` instead
  CallExpression,
}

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

  pub fn parse_rule<'a>(
    self: &Parser,
    rule: Rule,
    input: &'a str,
  ) -> Result<Pairs<'a, Rule>, anyhow::Error> {
    // Wrapper for the generated parser. We return anyhow::Error for better error handling in the future.
    Ok(Parser::parse(rule, input)?)
  }

  pub fn parse_program_from_str(self: &mut Parser, input: &str) -> Result<Program, anyhow::Error> {
    self.parse_program(
      self
        .parse_rule(Rule::program, input)?
        .next()
        .expect("Program should match once"),
    )
  }

  // Parses the entire program. Only accept a single `program` pair.
  pub fn parse_program(self: &mut Parser, input: Pair<Rule>) -> Result<Program, anyhow::Error> {
    let mut input_iter: Pairs<Rule> = input.into_inner();
    let program_header = input_iter
      .next()
      .unwrap()
      .into_inner()
      .collect::<Vec<Pair<Rule>>>();
    let mut program_body = input_iter.collect::<Vec<Pair<Rule>>>();
    program_body
      .pop()
      .expect("EOF at the end of program body should not be empty"); // Remove EOF
    for pair in program_body.windows(2) {
      if pair[0].as_rule() == Rule::Attribute && pair[1].as_rule() == Rule::EventHandler {
        anyhow::bail!(
          "Attributes can't be used on `on` blocks, found one at {}",
          Position::of(&pair[0])
        );
      }
    }
    Ok(Program {
      import_statements: program_header
        .into_iter()
        .map(|pair| self.parse_import_statement(pair))
        .collect::<Result<Vec<ImportStatement>, anyhow::Error>>()?,
      main_block: program_body
        .into_iter()
        .map(|pair| self.parse_item(pair))
        .collect::<Result<Vec<Item>, anyhow::Error>>()?,
    })
  }

  /// Parses an item, which can be an attribute, a function declaration or an `on` block.
  fn parse_item(self: &mut Parser, input: Pair<Rule>) -> Result<Item, anyhow::Error> {
    match input.as_rule() {
      Rule::FunctionDeclaration => Ok(Item::FunctionDeclaration(
        self.parse_function_declaration(input)?,
      )),
      Rule::Attribute => Ok(Item::Attribute(self.parse_attribute(input)?)),
      Rule::EventHandler => Ok(Item::EventHandler(self.parse_event_handler(input)?)),
      rule => unreachable!("Expected item, found {:?}", rule),
    }
  }

  fn parse_attribute(self: &Parser, input: Pair<Rule>) -> Result<Attribute, anyhow::Error> {
    match input.as_rule() {
      Rule::Attribute => {
        let (line, column) = input.line_col();
        let input_iter = input.into_inner();
        let attribute_name = input_iter
          .find_first_tagged("attr_name")
          .expect("There should be attribute name in attribute")
          .as_str()
          .to_string();
        let attribute_content = input_iter
          .find_first_tagged("attr_content")
          .map(|content_pair| content_pair.as_str().trim_matches('"').to_string());
        match attribute_name.as_str() {
          "inline" => Ok(Attribute::Inline),
          "export_as" => Ok(Attribute::ExportAs(
            attribute_content.unwrap_or(attribute_name),
          )),
          attr_str => Err(anyhow::anyhow!(
            "Unknown attribute `{}` at {}:{}",
            attr_str,
            line,
            column
          )),
        }
      }
      rule => unreachable!("Expected attribute, found {:?}", rule),
    }
  }

  fn parse_function_declaration(
    self: &Parser,
    input: Pair<Rule>,
  ) -> Result<FunctionDeclaration, anyhow::Error> {
    match input.as_rule() {
      Rule::FunctionDeclaration => {
        let mut input_iter: Pairs<Rule> = input.into_inner();
        let function_name = input_iter
          .next()
          .expect("Function name should not be empty")
          .as_str()
          .to_string();

        // The last pair is the block. We pop it from the back.
        let body_pair = input_iter
          .next_back()
          .expect("Function body should not be empty");
        let parsed_body = self.parse_block(body_pair.into_inner());

        // The remaining pair in the middle (if any) is the parameters expression
        let expanded_parameters = if let Some(params_pair) = input_iter.next() {
          let param_expr = self.parse_expression(params_pair);
          self.expand_comma_expression(param_expr)?
        } else {
          vec![]
        };

        Ok(FunctionDeclaration {
          name: function_name,
          parameters: expanded_parameters,
          body: parsed_body,
        })
      }
      rule => unreachable!("Expected function declaration, found {:?}", rule),
    }
  }

  fn parse_event_handler(self: &Parser, input: Pair<Rule>) -> Result<EventHandler, anyhow::Error> {
    let position = Position::of(&input);
    let mut inner = input.into_inner();
    let event = self.parse_event(inner.next().expect("`on` should be followed by an event"))?;
    let body = self.parse_block(
      inner
        .next_back()
        .expect("`on` block should have a body")
        .into_inner(),
    );
    let parameters = inner
      .next()
      .and_then(|parameters| parameters.into_inner().next())
      .map(Self::parse_identifier_list)
      .unwrap_or_default();

    Ok(EventHandler {
      event,
      parameters,
      body,
      position,
    })
  }

  fn parse_event(self: &Parser, input: Pair<Rule>) -> Result<Event, anyhow::Error> {
    let position = Position::of(&input);
    let mut inner = input.into_inner();
    let first = inner
      .next()
      .expect("Event should start with a name")
      .as_str()
      .to_string();
    let mut key = None;
    let mut name = None;
    for pair in inner {
      match pair.as_rule() {
        Rule::KeyName => {
          let literal = pair
            .into_inner()
            .next()
            .expect("Key name should be a string");
          key = Some(EventTarget::Key {
            position: Position::of(&literal),
            name: Self::parse_string_literal(literal),
          });
        }
        Rule::Identifier => name = Some(pair.as_str().to_string()),
        rule => unreachable!("Unexpected rule in event: {:?}", rule),
      }
    }

    if first != "key" {
      if key.is_some() {
        anyhow::bail!(
          "`{}` can't be followed by a string at {}, only `key` can",
          first,
          position
        );
      }
      return Ok(match name {
        Some(name) => Event {
          target: Some(EventTarget::UIObject(first)),
          name,
        },
        None => Event {
          target: None,
          name: first,
        },
      });
    }
    let name = name.ok_or_else(|| {
      anyhow::anyhow!(
        "`key` needs an event at {}, use `key(\"E\").pressed` for one key or `key.pressed` for any key",
        position
      )
    })?;
    Ok(Event {
      target: Some(key.unwrap_or(EventTarget::AnyKey)),
      name,
    })
  }

  fn parse_block(self: &Parser, input: Pairs<Rule>) -> Vec<Statement> {
    input.map(|pair| self.parse_statement(pair)).collect()
  }

  fn parse_statement(self: &Parser, input: Pair<Rule>) -> Statement {
    let statement = input;
    match statement.as_rule() {
      Rule::ExpressionStatement => Statement::Expression {
        expr: self.parse_expression(statement.into_inner().next().unwrap()),
      },

      Rule::AssignmentStatement => {
        let inner_statement = statement.into_inner().next().unwrap();
        match inner_statement.as_rule() {
          Rule::LetStatement | Rule::ReassignmentStatement => {
            let mut inner_statement_iter = inner_statement.into_inner();
            let lhs_expr = inner_statement_iter
              .next()
              .expect("LHS of assignment should not be empty");
            let rhs_expr = inner_statement_iter
              .next()
              .expect("RHS of assignment should not be empty");
            Statement::Assignment {
              lhs: self.parse_singlet(lhs_expr),
              rhs: self.parse_expression(rhs_expr),
            }
          }
          rule => unreachable!("Expected assignment statement, found {:?}", rule),
        }
      }
      rule => unreachable!("Expected statement, found {:?}", rule),
    }
  }

  fn parse_singlet(self: &Parser, input: Pair<Rule>) -> Expression {
    match input.as_rule() {
      Rule::Expression => self.parse_expression(input),
      Rule::CWScriptBlockID => Expression::CWScriptBlockID(
        input
          .as_str()
          .strip_prefix("#")
          .expect("Expected # prefix before numerals for raw ID calls")
          .to_string(),
      ),
      Rule::Identifier => Expression::Identifier(input.as_str().to_string()),
      Rule::raw_string_literal => Expression::Literal(Literal::RawString(
        input
          .as_str()
          .strip_prefix("#")
          .expect("Expected # prefix before raw string literal")
          .strip_prefix('"')
          .expect("Expected quotation around raw string literal")
          .strip_suffix('"')
          .expect("Expected quotation around raw string literal")
          .to_string(),
      )),
      Rule::string_literal => Expression::Literal(Literal::String(
        input
          .as_str()
          .strip_prefix('"')
          .expect("Expected quotation around string literal")
          .strip_suffix('"')
          .expect("Expected quotation around string literal")
          .to_string(),
      )),
      Rule::float_literal => Expression::Literal(Literal::Float(input.as_str().to_string())),
      Rule::number_literal => Expression::Literal(Literal::Integer(input.as_str().to_string())),
      Rule::boolean_literal => {
        Expression::Literal(Literal::Bool(self.parse_boolean_literal(input).unwrap()))
      }
      rule => unreachable!("Expected singlet expression, found {:?}", rule),
    }
  }

  fn parse_expression(self: &Parser, input: Pair<Rule>) -> Expression {
    PRATT_PARSER
      .map_primary(|primary| self.parse_singlet(primary))
      .map_infix(|lhs, op, rhs| {
        let op = match op.as_rule() {
          Rule::Addition => BinOperator::Addition,
          Rule::Subtraction => BinOperator::Subtraction,
          Rule::Multiplication => BinOperator::Multiplication,
          Rule::Division => BinOperator::Division,
          Rule::Power => BinOperator::Power,
          Rule::Dot => BinOperator::Dot,
          Rule::Comma => BinOperator::Comma,
          rule => unreachable!("Expr::parse expected infix operation, found {:?}", rule),
        };
        Expression::BinOperation {
          lhs: Box::new(lhs),
          op,
          rhs: Box::new(rhs),
        }
      })
      .map_prefix(|prefix, expr| {
        let op = match prefix.as_rule() {
          Rule::NumeralNegation => UnaryOperator::NumeralNegation,
          Rule::LogicalNegation => UnaryOperator::LogicalNegation,
          rule => unreachable!("Expr::parse expected prefix operation, found {:?}", rule),
        };
        Expression::UnaryOperation {
          op,
          expr: Box::new(expr),
        }
      })
      .map_postfix(|expr, postfix| match postfix.as_rule() {
        Rule::CallExpression => {
          let postfix_inner_iter = postfix.clone().into_inner();
          Expression::Call {
            function: Box::new(expr),
            arguments: if postfix_inner_iter.len() > 0 {
              postfix_inner_iter
                .flat_map(|arg_pair| {
                  self
                    .expand_comma_expression(self.parse_expression(arg_pair))
                    .unwrap()
                })
                .collect::<Vec<Expression>>()
            } else {
              vec![]
            },
          }
        }
        rule => unreachable!("Expr::parse expected postfix operation, found {:?}", rule),
      })
      .parse(input.into_inner())
  }

  pub fn parse_boolean_literal(self: &Parser, input: Pair<Rule>) -> Result<bool, anyhow::Error> {
    let pair = input.into_inner().next().unwrap();
    match pair.as_rule() {
      Rule::true_literal => Ok(true),
      Rule::false_literal => Ok(false),
      _ => Err(anyhow::anyhow!(
        "Expected boolean literal, found {:?}",
        pair.as_rule()
      )),
    }
  }

  fn expand_comma_expression(
    self: &Parser,
    input: Expression,
  ) -> Result<Vec<Expression>, anyhow::Error> {
    match input {
      Expression::BinOperation {
        lhs,
        op: BinOperator::Comma,
        rhs,
      } => {
        let mut result = self.expand_comma_expression(*lhs)?;
        result.push(*rhs);
        Ok(result)
      }
      expr => Ok(vec![expr]),
    }
  }

  fn parse_import_statement(
    self: &Parser,
    input: Pair<Rule>,
  ) -> Result<ImportStatement, anyhow::Error> {
    let mut identifiers = Vec::new();
    let mut is_site = false;
    let mut path: Option<String> = None;

    for pair in input.into_inner() {
      match pair.as_rule() {
        Rule::IdentifierList => {
          identifiers = Self::parse_identifier_list(pair);
        }
        Rule::SiteKeyword => {
          is_site = true;
        }
        Rule::string_literal => {
          path = Some(Self::parse_string_literal(pair));
        }
        rule => unreachable!("Unexpected rule in import statement: {:?}", rule),
      }
    }

    Ok(ImportStatement {
      identifiers,
      path: path.ok_or_else(|| anyhow::anyhow!("Import statement missing path"))?,
      is_site,
    })
  }

  fn parse_identifier_list(input: Pair<Rule>) -> Vec<String> {
    input
      .into_inner()
      .map(|identifier| identifier.as_str().to_string())
      .collect()
  }

  fn parse_string_literal(input: Pair<Rule>) -> String {
    input
      .as_str()
      .strip_prefix('"')
      .expect("Expected quotation around string literal")
      .strip_suffix('"')
      .expect("Expected quotation around string literal")
      .to_string()
  }
}
