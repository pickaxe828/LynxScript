use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::vec;

use crate::codegen;
use crate::parser;
use crate::parser::BinOperator;

use anyhow::{self, Context};

use self::symbol_table::{SymbolTable, SymbolType};

pub mod site;
pub mod symbol_table;

mod test;

#[derive(Debug, PartialEq, Clone)]
pub enum Attribute {
  Inline,
  ExportAs(String),
}

#[derive(Debug, PartialEq, Clone)]
pub struct CompilerState {
  attributes: Vec<Attribute>,
}

impl CompilerState {
  pub fn new() -> Self {
    Self {
      attributes: Vec::new(),
    }
  }

  pub fn add_attribute(&mut self, attribute: &parser::Attribute) -> Result<(), anyhow::Error> {
    match attribute {
      parser::Attribute::Inline => {
        self.attributes.push(Attribute::Inline);
        return Ok(())
      },
      parser::Attribute::ExportAs(content_str) => {
        self.attributes.push(Attribute::ExportAs(content_str.clone()));
        return Ok(())
      }
    }
  }

  pub fn pop_all_attributes(&mut self) -> Vec<Attribute> {
    std::mem::take(&mut self.attributes)
  }
}

/// Compiler module: 
/// 
/// Transforms the parsed syntax tree into an intermediate representation (IR) suitable for code generation. 
/// 
/// This includes tasks such as:
/// - Expanding expressions and statements into CatWeb equivalent structures (calls/ control flow structures)
/// - Inlining functions marked with the `inline` attribute
#[derive(Debug, PartialEq, Clone)]
pub struct Compiler {
  syntax_tree: parser::Program,
  state: CompilerState,
  symbol_table: SymbolTable,
  scope_stack: Vec<symbol_table::ScopeId>,
  base_dir: PathBuf,
}

impl Compiler {
  pub fn new(syntax_tree: parser::Program) -> Self {
    let base_dir = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    Self::new_with_base_dir(syntax_tree, base_dir)
  }

  pub fn new_with_base_dir(syntax_tree: parser::Program, base_dir: PathBuf) -> Self {
    let mut temp = Self {
      syntax_tree,
      state: CompilerState::new(),
      symbol_table: SymbolTable::new(),
      scope_stack: Vec::new(),
      base_dir,
    };
    let root_scope = temp.symbol_table.root_scope();
    temp.scope_stack.push(root_scope);
    // FIXME: Hoisting is unnecessary in CatWeb
    // temp.hoist_items();
    temp
  }

  // TODO: See if the implementation is correct
  pub fn compile(self: &mut Compiler) -> Result<codegen::Program, anyhow::Error> {
    self.resolve_imports()?;

    // Temporarily take the main_block out of self to avoid borrow conflict
    // This leaves an empty Vec inside self.syntax_tree.main_block temporarily
    let main_block = std::mem::take(&mut self.syntax_tree.main_block);

    self.register_function_symbols(&main_block)?;

    // Compilation logic goes here
    let compiled_items: Result<Vec<codegen::Item>, anyhow::Error> = main_block.iter().filter_map(|item| {
      self.compile_item(item).transpose()
    }).collect();

    // Restore the main block
    self.syntax_tree.main_block = main_block;

    Ok(codegen::Program::new(compiled_items?))
  }

  fn compile_item(self: &mut Compiler, item: &parser::Item) -> Result<Option<codegen::Item>, anyhow::Error> {
    match item {
      parser::Item::Attribute(attr) => {
        self.state.add_attribute(attr)?;
        Ok(None)
      },
      parser::Item::FunctionDeclaration(func) => {
        // Compile function declaration

        let attributes = self.state.pop_all_attributes();

        // FIXME: Implement function inlining
        let inlining: bool = attributes.iter().any(|attr| matches!(attr, Attribute::Inline));

        // FIXME: Implement function renaming on symbol table

        let export_as: Option<String> = attributes.iter().find_map(|attr| match attr {
          Attribute::ExportAs(name) => {
            Some(name.clone())
          },
          _ => None,
        });

        let function_name = export_as.unwrap_or_else(|| func.name.clone());
        let current_scope = self.current_scope();
        let function_unique_name = self
          .symbol_table
          .find_in_scope(current_scope, &function_name)
          .expect("Function should be registered before compilation")
          .unique_name
          .clone();

        let function_scope = self.symbol_table.enter_scope(current_scope);
        self.scope_stack.push(function_scope);

        let mut parameters = Vec::with_capacity(func.parameters.len());
        for param in &func.parameters {
          match param {
            parser::Expression::Identifier(iden) => {
              let symbol = self
                .symbol_table
                .add_symbol(self.current_scope(), iden, SymbolType::Variable)
                .with_context(|| format!("In function `{}`", func.name))?;
              parameters.push(codegen::Variable { name: symbol.unique_name });
            }
            _ => anyhow::bail!("Parameters of function `{}` must be names, found {:?}", func.name, param),
          }
        }

        let mut body = Vec::with_capacity(func.body.len());
        for stmt in &func.body {
          body.push(
            self.compile_statement(stmt)
              .with_context(|| format!("In function `{}`", func.name))?
          );
        }

        let function_scope = self.scope_stack.pop().expect("Function scope should be on stack");
        self.symbol_table
          .exit_scope(function_scope)
          .expect("Exiting function scope should succeed");

        Ok(Some(codegen::Item::FunctionDeclaration {
          name: function_unique_name,
          body,
          parameters,
        }))
      }
    }
  }

  fn compile_statement(self: &mut Compiler, stmt: &parser::Statement) -> Result<codegen::Statement, anyhow::Error> {
    match stmt {
      parser::Statement::Expression { expr } => {
        Ok(codegen::Statement {
          dependencies: self.compile_expression(expr)?.dependencies,
          content: Vec::new(),
        })
      },
      // TODO: Implement assignment statement compilation
      parser::Statement::Assignment { .. } => anyhow::bail!("Assignments are not supported yet"),
    }
  }

  fn resolve_imports(&mut self) -> Result<(), anyhow::Error> {
    if self.syntax_tree.import_statements.is_empty() {
      return Ok(());
    }

    let mut imported_items = Vec::new();
    let mut visited = HashSet::new();

    let import_statements = self.syntax_tree.import_statements.clone();
    for import_stmt in import_statements {
      let import_path = self.resolve_import_path(&self.base_dir, &import_stmt.path);
      if import_stmt.is_site {
        self.import_site_objects(&import_path, &import_stmt.identifiers)?;
      } else {
        let mut items = self.load_module_items(&import_path, &import_stmt.identifiers, &mut visited)?;
        imported_items.append(&mut items);
      }
    }

    if !imported_items.is_empty() {
      let mut merged = Vec::with_capacity(imported_items.len() + self.syntax_tree.main_block.len());
      merged.append(&mut imported_items);
      merged.append(&mut self.syntax_tree.main_block);
      self.syntax_tree.main_block = merged;
    }

    Ok(())
  }

  fn resolve_import_path(&self, base_dir: &Path, import_path: &str) -> PathBuf {
    let path = PathBuf::from(import_path);
    if path.is_absolute() {
      path
    } else {
      base_dir.join(path)
    }
  }

  fn load_module_items(
    &mut self,
    path: &Path,
    identifiers: &[String],
    visited: &mut HashSet<PathBuf>,
  ) -> Result<Vec<parser::Item>, anyhow::Error> {
    let canonical = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    if !visited.insert(canonical) {
      return Ok(Vec::new());
    }

    let input = std::fs::read_to_string(path)
      .with_context(|| format!("Failed to read module {}", path.display()))?;
    let mut parser = parser::Parser::new();
    let program = parser.parse_program_from_str(&input)
      .with_context(|| format!("Failed to parse module {}", path.display()))?;

    let module_base_dir = path
      .parent()
      .map(Path::to_path_buf)
      .unwrap_or_else(|| self.base_dir.clone());
    let mut imported_items = self.resolve_imports_for_module(&program.import_statements, &module_base_dir, visited)?;
    let mut selected_items = self.select_imported_items(&program.main_block, identifiers)?;
    imported_items.append(&mut selected_items);

    Ok(imported_items)
  }

  fn resolve_imports_for_module(
    &mut self,
    import_statements: &[parser::ImportStatement],
    base_dir: &Path,
    visited: &mut HashSet<PathBuf>,
  ) -> Result<Vec<parser::Item>, anyhow::Error> {
    let mut imported_items = Vec::new();

    for import_stmt in import_statements {
      let import_path = self.resolve_import_path(base_dir, &import_stmt.path);
      if import_stmt.is_site {
        self.import_site_objects(&import_path, &import_stmt.identifiers)?;
      } else {
        let mut items = self.load_module_items(&import_path, &import_stmt.identifiers, visited)?;
        imported_items.append(&mut items);
      }
    }

    Ok(imported_items)
  }

  fn select_imported_items(
    &self,
    items: &[parser::Item],
    identifiers: &[String],
  ) -> Result<Vec<parser::Item>, anyhow::Error> {
    if identifiers.is_empty() {
      return Ok(items.to_vec());
    }

    let requested: HashSet<String> = identifiers.iter().cloned().collect();
    let mut selected = Vec::new();
    let mut pending_attributes = Vec::new();
    let mut found = HashSet::new();

    for item in items {
      match item {
        parser::Item::Attribute(_) => pending_attributes.push(item.clone()),
        parser::Item::FunctionDeclaration(func) => {
          let exported_name = Self::exported_name(func, &pending_attributes);
          if requested.contains(&exported_name) {
            found.insert(exported_name);
            selected.extend(pending_attributes.drain(..));
            selected.push(item.clone());
          } else {
            pending_attributes.clear();
          }
        }
      }
    }

    let missing: Vec<String> = requested
      .difference(&found)
      .cloned()
      .collect();
    if !missing.is_empty() {
      return Err(anyhow::anyhow!("Missing imports: {}", missing.join(", ")));
    }

    Ok(selected)
  }

  fn exported_name(func: &parser::FunctionDeclaration, attributes: &[parser::Item]) -> String {
    let export_as = attributes.iter().find_map(|item| match item {
      parser::Item::Attribute(parser::Attribute::ExportAs(name)) => Some(name.clone()),
      _ => None,
    });
    export_as.unwrap_or_else(|| func.name.clone())
  }

  fn import_site_objects(&mut self, path: &Path, identifiers: &[String]) -> Result<(), anyhow::Error> {
    if identifiers.is_empty() {
      return Err(anyhow::anyhow!("Site import from {} must name at least one UI object", path.display()));
    }

    let input = std::fs::read_to_string(path)
      .with_context(|| format!("Failed to read site {}", path.display()))?;
    let site = site::Site::from_json(&input)
      .with_context(|| format!("Failed to load site {}", path.display()))?;

    let root_scope = self.symbol_table.root_scope();
    for name in identifiers {
      let globalid = site
        .find_globalid(name)
        .with_context(|| format!("Failed to import from site {}", path.display()))?;
      let symbol_type = SymbolType::UIObject { globalid: globalid.to_string() };

      // Several modules may import the same UI object
      let already_imported = self
        .symbol_table
        .find_in_scope(root_scope, name)
        .is_some_and(|symbol| symbol.symbol_type == symbol_type);
      if !already_imported {
        self.symbol_table.add_symbol(root_scope, name, symbol_type)?;
      }
    }

    Ok(())
  }

  fn compile_expression(self: &mut Compiler, expr: &parser::Expression) -> Result<codegen::Expression, anyhow::Error> {
    // Compile the expression based on it's type
    match expr {
      parser::Expression::Literal (literal) => {

        let content = match literal {
          parser::Literal::Bool(bool) 
          => codegen::Argument::Literal(
            codegen::Literal { value: bool.to_string() }
          ),
          parser::Literal::Float(inner_string)
          | parser::Literal::Integer(inner_string)
          | parser::Literal::String(inner_string)
          => codegen::Argument::Literal(
            codegen::Literal { value: inner_string.to_owned() }
          ),
          parser::Literal::RawString(inner_string) => codegen::Argument::RawString(inner_string.to_owned()),
        };
        Ok(codegen::Expression {
          dependencies: Vec::new(),
          content: Some(content),
        })
      },
      parser::Expression::Identifier (name) => {
        // TODO: Lookup identifier in symbol table
        let symbol = self
          .symbol_table
          .resolve(self.current_scope(), name)
          .ok_or_else(|| anyhow::anyhow!("Undefined identifier `{}`", name))?;
        let content = match &symbol.symbol_type {
          SymbolType::UIObject { globalid } => codegen::Argument::Object { globalid: globalid.clone() },
          _ => codegen::Argument::Identifier(codegen::Variable { name: symbol.unique_name.clone() }),
        };
        Ok(codegen::Expression { 
          dependencies: Vec::new(),
          content: Some(content),
        })
      },
      parser::Expression::CWScriptBlockID (block_id) => {
        anyhow::bail!("Block ID `#{}` can only be called, not used as a value", block_id)
        // codegen::Expression {
        //   dependencies: Vec::new(),
        //   content: Some(codegen::CWScriptBlockID{ id: block_id.clone() }),
        // }
      },
      parser::Expression::Call { function, arguments } => self.compile_call(function, arguments),
      parser::Expression::BinOperation { lhs, op, rhs } => {
        // FIXME: Wrong implementation: Binary operations are not compiled with primitive calls
        // TODO: Operator overloading?
        let lhs_compiled = self.compile_expression(lhs)?;
        let rhs_compiled = self.compile_expression(rhs)?;

        let lhs_as_arg = lhs_compiled.content.ok_or_else(Self::no_value_error)?;
        let rhs_as_arg = rhs_compiled.content.ok_or_else(Self::no_value_error)?;
        let arguments = vec![
          // FIXME: Wrong implementation: Calculation of expressions should be standalone dependencies as well
          lhs_as_arg,
          rhs_as_arg,
        ];
        Self::check_function_arguments(&arguments)?;
        // Generate the call
        let call = codegen::Call::FunctionCall {
          dependencies: vec![
            lhs_compiled.dependencies,
            rhs_compiled.dependencies,
          ].into_iter().flatten().collect(),
          function_name: codegen::Variable { name: Compiler::map_bin_op(op)? },
          arguments,
          return_var: None, // FIXME: Match return variable
        };

        // Wrap it in an expression
        Ok(codegen::Expression {
          dependencies: vec![call],
          // FIXME: Binary operations compilation unimplemented, calculated contents are not passed as variable
          content: None, // FIXME: Match return variable
        })
      },
      
      // TODO: Implement unary operation compilation
      parser::Expression::UnaryOperation { .. } => anyhow::bail!("Unary operators are not supported yet"),
    }
  }

  pub fn compile_call(&mut self, function: &parser::Expression, arguments: &Vec<parser::Expression>) -> Result<codegen::Expression, anyhow::Error> {
    // Compile arguments of the call first
    let (dependencies, arguments): (Vec<Vec<codegen::Call>>, Vec<codegen::Argument>) = arguments.iter()
      .map(|arg| {
        let dep_expr = self.compile_expression(arg)?;
        let dep_var = dep_expr.content.ok_or_else(Self::no_value_error)?;
        Ok((
          dep_expr.dependencies, 
          dep_var
        ))
      })
      .collect::<Result<Vec<_>, anyhow::Error>>()?
      .into_iter()
      .unzip();
    
    // Match cases based on type of the function call
    match &*function {
      // Normal function calls
    // FIXME: Handle function inlining
      parser::Expression::Identifier(iden) => {
        let symbol = self
          .symbol_table
          .resolve(self.current_scope(), iden)
          .ok_or_else(|| anyhow::anyhow!("Undefined function `{}`", iden))?;
        if symbol.symbol_type != SymbolType::Function {
          anyhow::bail!("`{}` is not a function", iden);
        }
        Self::check_function_arguments(&arguments)?;
        Ok(codegen::Expression {
          dependencies: vec![
            codegen::Call::FunctionCall {
              dependencies: dependencies.into_iter().flatten().collect(),
              function_name: codegen::Variable { name: symbol.unique_name.clone() },
              arguments: arguments,
              // FIXME: Return variable handling
              return_var: None,
            }
          ],
          // FIXME: Return values from function calls is not implemented yet
          content: None
        })
      },

      // Function call by block id (raw calls)
      parser::Expression::CWScriptBlockID(action_id) => {
        Ok(codegen::Expression {
          dependencies: vec![
            codegen::Call::CWScriptBlockCall {
              dependencies: dependencies.into_iter().flatten().collect(),
              block_id: codegen::CWScriptBlockID { id: action_id.to_owned() },
              arguments: arguments,
              return_var: None,
            }
          ], 
          // FIXME: Return values from raw calls not implemented yet
          content: None
        })
      },
      parser::Expression::Call { .. } => anyhow::bail!("Calling the result of a call is not supported yet"),
      others => anyhow::bail!("Only functions and block IDs can be called, found {:?}", others),
    }
  }

  fn register_function_symbols(&mut self, items: &[parser::Item]) -> Result<(), anyhow::Error> {
    let mut prepass_state = CompilerState::new();
    let root_scope = self.current_scope();
    for item in items {
      match item {
        parser::Item::Attribute(attr) => {
          prepass_state.add_attribute(attr)?;
        }
        parser::Item::FunctionDeclaration(func) => {
          let attributes = prepass_state.pop_all_attributes();
          let export_as = attributes.iter().find_map(|attr| match attr {
            Attribute::ExportAs(name) => Some(name.clone()),
            _ => None,
          });
          let function_name = export_as.unwrap_or_else(|| func.name.clone());
          self.symbol_table
            .add_symbol(root_scope, &function_name, SymbolType::Function)?;
        }
      }
    }
    Ok(())
  }

  fn current_scope(&self) -> symbol_table::ScopeId {
    *self.scope_stack.last().expect("Scope stack should not be empty")
  }

  /// Reject arguments that can only be passed to raw block calls.
  fn check_function_arguments(arguments: &[codegen::Argument]) -> Result<(), anyhow::Error> {
    for argument in arguments {
      match argument {
        // FIXME: Find out how CatWeb encodes UI objects inside argument tuples
        codegen::Argument::Object { .. } => anyhow::bail!("Passing UI objects to functions is not supported yet, use them in a block call like `#8(...)` instead"),
        codegen::Argument::RawString(text) => anyhow::bail!("Raw string `#\"{}\"` can only be used in block calls, use \"{}\" instead", text, text),
        codegen::Argument::Literal(_) | codegen::Argument::Identifier(_) => {},
      }
    }
    Ok(())
  }

  // FIXME: Remove once calls and binary operations have return values
  fn no_value_error() -> anyhow::Error {
    anyhow::anyhow!("Using the result of a call or binary operation as a value is not supported yet")
  }

  /// Returns call signature string for given binary operator
  pub fn map_bin_op(op: &BinOperator) -> Result<String, anyhow::Error> {
    Ok(match op {
      &BinOperator::Addition => "ADD".to_string(),
      &BinOperator::Subtraction => "SUB".to_string(),
      &BinOperator::Multiplication => "MUL".to_string(),
      &BinOperator::Division => "DIV".to_string(),
      &BinOperator::Power => "POW".to_string(),
      // &BinOperator::Dot => panic!("Dot cannot be mapped to call signature"),
      // &BinOperator::Comma => panic!("Comma cannot be mapped to call signature"),
      op_rest => anyhow::bail!("Operator {:?} is not supported here", op_rest),
    })
  }
  
  /// Moves all the function declarations to the top of the main block
  pub fn hoist_items(&mut self) {
    let mut hoisted_items: Vec<parser::Item> = Vec::new();
    let mut other_items: Vec<parser::Item> = Vec::new();

    for item in self.syntax_tree.main_block.drain(..) {
      match item {
        parser::Item::FunctionDeclaration { .. } => hoisted_items.push(item),
        _ => other_items.push(item),
      }
    }

    // Reconstruct the main block with hoisted items first
    self.syntax_tree.main_block = hoisted_items;
    self.syntax_tree.main_block.extend(other_items);
  }
  
  /// Generate CatWeb calls
  pub fn generate_catweb_sync_call(name: codegen::Variable, argument: Vec<codegen::Argument>) -> codegen::Call {
    codegen::Call::CWScriptBlockCall { 
      dependencies: Vec::new(),
      block_id: codegen::CWScriptBlockID { id: "".to_string() }, // FIXME: Change ActionBlockID to the correct block ID
      arguments: argument,
      return_var: None, // FIXME: Handle return variable for sync calls
    }
  }
}