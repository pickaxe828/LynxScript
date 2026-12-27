use std::path::{Path, PathBuf};
use std::vec;

use crate::codegen;
use crate::events;
use crate::keys;
use crate::parser;
use crate::parser::BinOperator;

use anyhow::{self, Context};

use self::symbol_table::{SymbolTable, SymbolType};

pub mod site;
pub mod symbol_table;

mod test;

/// Function from the compiled file or from one of the modules it imports.
#[derive(Debug, PartialEq, Clone)]
struct Function {
  /// Name that LynxScript code uses: the `export_as` name if there is one.
  name: String,
  /// Name in the compiled script, where the functions of all modules live side by side.
  /// `None` until the function is used, so that unused functions don't take up names.
  unique_name: Option<String>,
  /// Scope of the module that declares the function.
  module_scope: symbol_table::ScopeId,
  declaration: parser::FunctionDeclaration,
}

/// Place in a source file.
#[derive(Debug, PartialEq, Clone)]
pub struct Location {
  /// `None` if the program being compiled didn't come from a file.
  pub path: Option<PathBuf>,
  pub position: parser::Position,
}

impl std::fmt::Display for Location {
  fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
    if let Some(path) = &self.path {
      write!(f, "{}:", path.display())?;
    }
    write!(f, "{}", self.position)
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

/// `on` block from the compiled file or from one of the modules it imports.
#[derive(Debug, PartialEq, Clone)]
struct EventHandler {
  /// File that has the block, if it came from one.
  path: Option<PathBuf>,
  /// Scope of the module that has the block.
  module_scope: symbol_table::ScopeId,
  declaration: parser::EventHandler,
}

/// A source file. Each one only sees its own functions and what it imports itself.
struct Module {
  /// `None` if the program being compiled didn't come from a file.
  path: Option<PathBuf>,
  scope: symbol_table::ScopeId,
  /// Indices into `Compiler::functions`.
  functions: Vec<usize>,
  imports: Vec<ModuleImport>,
}

struct ModuleImport {
  /// Index of the imported module.
  module: usize,
  /// Imports every function if empty.
  identifiers: Vec<String>,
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
  symbol_table: SymbolTable,
  scope_stack: Vec<symbol_table::ScopeId>,
  base_dir: PathBuf,
  source_path: Option<PathBuf>,
  /// Functions of all loaded modules, including unused ones.
  functions: Vec<Function>,
  /// Indices of the functions to compile, which grows as calls to other functions are found.
  used_functions: Vec<usize>,
  /// Handlers of all loaded modules, in the order of their cards.
  event_handlers: Vec<EventHandler>,
  warnings: Vec<Warning>,
}

impl Compiler {
  #[allow(dead_code)] // Only used by tests
  pub fn new(syntax_tree: parser::Program) -> Self {
    let base_dir = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    Self::new_with_base_dir(syntax_tree, base_dir)
  }

  pub fn new_with_base_dir(syntax_tree: parser::Program, base_dir: PathBuf) -> Self {
    let mut temp = Self {
      syntax_tree,
      symbol_table: SymbolTable::new(),
      scope_stack: Vec::new(),
      base_dir,
      source_path: None,
      functions: Vec::new(),
      used_functions: Vec::new(),
      event_handlers: Vec::new(),
      warnings: Vec::new(),
    };
    let root_scope = temp.symbol_table.root_scope();
    temp.scope_stack.push(root_scope);
    // FIXME: Hoisting is unnecessary in CatWeb
    // temp.hoist_items();
    temp
  }

  /// Compile a program read from a file, which its imports are relative to.
  pub fn new_for_file(syntax_tree: parser::Program, path: &Path) -> Self {
    let base_dir = path
      .parent()
      .unwrap_or_else(|| Path::new("."))
      .to_path_buf();
    let mut compiler = Self::new_with_base_dir(syntax_tree, base_dir);
    compiler.source_path = Some(Self::canonical_path(path));
    compiler
  }

  /// Warnings found by `compile`, also if it returned an error.
  pub fn warnings(&self) -> &[Warning] {
    &self.warnings
  }

  // TODO: See if the implementation is correct
  pub fn compile(self: &mut Compiler) -> Result<codegen::Program, anyhow::Error> {
    self.resolve_imports()?;

    // Compiled first, as this finds the functions that they use
    let mut handlers = Vec::new();
    for handler in self.event_handlers.clone() {
      handlers.push(self.compile_event_handler(&handler).with_context(|| {
        let location = Location {
          path: handler.path.clone(),
          position: handler.declaration.position,
        };
        format!("In `on {}` at {}", handler.declaration.event, location)
      })?);
    }

    // Compiling a function may add the functions it calls to the end of the list
    let mut imported = Vec::new();
    let mut own = Vec::new();
    let mut next = 0;
    while let Some(&index) = self.used_functions.get(next) {
      let name = self.use_function(index);
      let function = self.functions[index].clone();
      let item = self.compile_function(name, &function)?;
      if function.module_scope == self.symbol_table.root_scope() {
        own.push(item);
      } else {
        imported.push(item);
      }
      next += 1;
    }

    imported.append(&mut own);
    imported.append(&mut handlers);
    Ok(codegen::Program::new(imported))
  }

  // FIXME: Implement function inlining
  fn compile_function(
    &mut self,
    name: String,
    function: &Function,
  ) -> Result<codegen::Item, anyhow::Error> {
    let func = &function.declaration;
    let function_scope = self.symbol_table.enter_scope(function.module_scope);
    self.scope_stack.push(function_scope);

    let mut parameters = Vec::with_capacity(func.parameters.len());
    for param in &func.parameters {
      match param {
        parser::Expression::Identifier(iden) => {
          let symbol = self
            .symbol_table
            .add_symbol(self.current_scope(), iden, SymbolType::Variable)
            .with_context(|| format!("In function `{}`", func.name))?;
          parameters.push(codegen::Variable {
            name: symbol.unique_name,
          });
        }
        _ => anyhow::bail!(
          "Parameters of function `{}` must be names, found {:?}",
          func.name,
          param
        ),
      }
    }

    let mut body = Vec::with_capacity(func.body.len());
    for stmt in &func.body {
      body.push(
        self
          .compile_statement(stmt)
          .with_context(|| format!("In function `{}`", func.name))?,
      );
    }

    self
      .scope_stack
      .pop()
      .expect("Function scope should be on stack");

    Ok(codegen::Item::FunctionDeclaration {
      name,
      body,
      parameters,
    })
  }

  fn compile_event_handler(
    &mut self,
    handler: &EventHandler,
  ) -> Result<codegen::Item, anyhow::Error> {
    let parser::EventHandler {
      event: parser::Event { target, name },
      parameters,
      body,
      ..
    } = &handler.declaration;
    let target_kind = match target {
      None => events::Target::None,
      Some(parser::EventTarget::UIObject(_)) => events::Target::UIObject,
      Some(parser::EventTarget::Key { .. }) => events::Target::Key,
      Some(parser::EventTarget::AnyKey) => events::Target::AnyKey,
    };
    let event = events::find_or_explain(name, target_kind)?;
    let target = match target {
      Some(parser::EventTarget::UIObject(name)) => {
        Some(self.resolve_event_target(handler.module_scope, name)?)
      }
      Some(parser::EventTarget::Key { name, position }) => {
        self.check_key_name(name, handler, *position);
        Some(codegen::Argument::Literal(codegen::Literal {
          value: name.clone(),
        }))
      }
      Some(parser::EventTarget::AnyKey) | None => None,
    };

    let scope = self.symbol_table.enter_scope(handler.module_scope);
    self.declare_event_parameters(scope, event, parameters)?;
    self.scope_stack.push(scope);
    let body = body
      .iter()
      .map(|statement| self.compile_statement(statement))
      .collect::<Result<_, _>>()?;
    self
      .scope_stack
      .pop()
      .expect("Handler scope should be on stack");

    Ok(codegen::Item::Event {
      id: event.id.to_string(),
      target,
      body,
    })
  }

  /// Find the UI object that an event belongs to.
  fn resolve_event_target(
    &self,
    scope: symbol_table::ScopeId,
    name: &str,
  ) -> Result<codegen::Argument, anyhow::Error> {
    let symbol = self.symbol_table.resolve(scope, name).ok_or_else(|| {
      anyhow::anyhow!("Undefined UI object `{name}`, import it from a site JSON first")
    })?;
    match &symbol.symbol_type {
      SymbolType::UIObject { globalid } => Ok(codegen::Argument::Object {
        globalid: globalid.clone(),
      }),
      _ => anyhow::bail!("`{name}` is not a UI object, so it has no events"),
    }
  }

  /// Warn about a key that CatWeb doesn't know.
  fn check_key_name(&mut self, name: &str, handler: &EventHandler, position: parser::Position) {
    if keys::is_known(name) {
      return;
    }
    let message = match keys::suggest(name) {
      Some(suggestion) => {
        format!("Unknown key name \"{name}\", did you mean \"{suggestion}\"?")
      }
      None => {
        format!("Unknown key name \"{name}\". Keys are named like in Roblox's `KeyCode`")
      }
    };
    self.warnings.push(Warning {
      location: Location {
        path: handler.path.clone(),
        position,
      },
      message,
    });
  }

  /// Make the author's names refer to the variables in which CatWeb provides the event's values.
  fn declare_event_parameters(
    &mut self,
    scope: symbol_table::ScopeId,
    event: &events::Event,
    names: &[String],
  ) -> Result<(), anyhow::Error> {
    if names.len() > event.parameters.len() {
      let provided: Vec<_> = event
        .parameters
        .iter()
        .map(|parameter| format!("`{}`", parameter.name))
        .collect();
      let provided = if provided.is_empty() {
        "doesn't provide any values".to_string()
      } else {
        format!("only provides {}", provided.join(", "))
      };
      anyhow::bail!(
        "Too many event parameters: found {}, but the event {}",
        names.len(),
        provided
      );
    }

    for (name, parameter) in names.iter().zip(event.parameters) {
      if name == "_" {
        continue;
      }
      self
        .symbol_table
        .add_named_variable(scope, name, parameter.variable)
        .map_err(|_| anyhow::anyhow!("Duplicate event parameter `{name}`"))?;
    }
    Ok(())
  }

  fn compile_statement(
    self: &mut Compiler,
    stmt: &parser::Statement,
  ) -> Result<codegen::Statement, anyhow::Error> {
    match stmt {
      parser::Statement::Expression { expr } => Ok(codegen::Statement {
        dependencies: self.compile_expression(expr)?.dependencies,
        content: Vec::new(),
      }),
      // TODO: Implement assignment statement compilation
      parser::Statement::Assignment { .. } => anyhow::bail!("Assignments are not supported yet"),
    }
  }

  /// Load every imported module and make its functions available to the modules that import them.
  fn resolve_imports(&mut self) -> Result<(), anyhow::Error> {
    let mut modules = Vec::new();
    let program = self.syntax_tree.clone();
    let root_scope = self.symbol_table.root_scope();
    self.add_module(
      &mut modules,
      self.source_path.clone(),
      program,
      &self.base_dir.clone(),
      root_scope,
    )?;

    let mut imported = Vec::new();
    for import in &modules[0].imports {
      imported.extend(self.select_functions(&modules[import.module], &import.identifiers)?);
    }

    for module in &modules {
      for &index in &module.functions {
        self.declare_function(module.scope, index)?;
      }
      for import in &module.imports {
        for index in self.select_functions(&modules[import.module], &import.identifiers)? {
          self
            .declare_function(module.scope, index)
            .with_context(|| format!("Failed to import `{}`", self.functions[index].name))?;
        }
      }
    }

    // Used first, so that they get to keep their names
    for index in imported
      .into_iter()
      .chain(modules[0].functions.iter().copied())
    {
      self.use_function(index);
    }
    Ok(())
  }

  /// Make a function callable from a module. Declaring the same function again does nothing.
  fn declare_function(
    &mut self,
    scope: symbol_table::ScopeId,
    index: usize,
  ) -> Result<(), anyhow::Error> {
    let name = &self.functions[index].name;
    let symbol_type = SymbolType::Function { index };
    let already_declared = self
      .symbol_table
      .find_in_scope(scope, name)
      .is_some_and(|symbol| symbol.symbol_type == symbol_type);
    if !already_declared {
      self.symbol_table.add_symbol(scope, name, symbol_type)?;
    }
    Ok(())
  }

  /// Include a function in the compiled script and return its name there.
  fn use_function(&mut self, index: usize) -> String {
    if let Some(unique_name) = &self.functions[index].unique_name {
      return unique_name.clone();
    }

    let Function {
      name, module_scope, ..
    } = &self.functions[index];
    let mut unique_name = name.clone();
    while self
      .functions
      .iter()
      .any(|function| function.unique_name.as_ref() == Some(&unique_name))
    {
      unique_name = format!("{}__m{}", unique_name, module_scope.0);
    }
    self.functions[index].unique_name = Some(unique_name.clone());
    self.used_functions.push(index);
    unique_name
  }

  fn resolve_import_path(&self, base_dir: &Path, import_path: &str) -> PathBuf {
    let path = PathBuf::from(import_path);
    if path.is_absolute() {
      path
    } else {
      base_dir.join(path)
    }
  }

  fn canonical_path(path: &Path) -> PathBuf {
    std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
  }

  /// Load a module and everything it imports, unless that was done already. Returns the module's index.
  fn load_module(
    &mut self,
    modules: &mut Vec<Module>,
    path: &Path,
  ) -> Result<usize, anyhow::Error> {
    let canonical = Self::canonical_path(path);
    if let Some(index) = modules
      .iter()
      .position(|module| module.path.as_ref() == Some(&canonical))
    {
      return Ok(index);
    }

    let input = std::fs::read_to_string(path)
      .with_context(|| format!("Failed to read module {}", path.display()))?;
    let program = parser::Parser::new()
      .parse_program_from_str(&input)
      .with_context(|| format!("Failed to parse module {}", path.display()))?;

    let base_dir = path
      .parent()
      .map(Path::to_path_buf)
      .unwrap_or_else(|| self.base_dir.clone());
    let scope = self.symbol_table.enter_module_scope();
    self.add_module(modules, Some(canonical), program, &base_dir, scope)
  }

  fn add_module(
    &mut self,
    modules: &mut Vec<Module>,
    path: Option<PathBuf>,
    program: parser::Program,
    base_dir: &Path,
    scope: symbol_table::ScopeId,
  ) -> Result<usize, anyhow::Error> {
    let mut functions = Vec::new();
    let mut handlers = Vec::new();
    let mut export_as = None;
    for item in program.main_block {
      match item {
        parser::Item::Attribute(parser::Attribute::ExportAs(name)) => {
          export_as.get_or_insert(name);
        }
        parser::Item::Attribute(parser::Attribute::Inline) => {}
        parser::Item::FunctionDeclaration(declaration) => {
          let name = export_as.take().unwrap_or_else(|| declaration.name.clone());
          functions.push(self.functions.len());
          self.functions.push(Function {
            unique_name: None,
            name,
            module_scope: scope,
            declaration,
          });
        }
        parser::Item::EventHandler(declaration) => handlers.push(EventHandler {
          path: path.clone(),
          module_scope: scope,
          declaration,
        }),
      }
    }

    // Added before its imports are loaded, so that modules can import each other
    let index = modules.len();
    modules.push(Module {
      path,
      scope,
      functions,
      imports: Vec::new(),
    });

    for import_stmt in program.import_statements {
      let import_path = self.resolve_import_path(base_dir, &import_stmt.path);
      if import_stmt.is_site {
        self.import_site_objects(scope, &import_path, &import_stmt.identifiers)?;
      } else {
        let module = self.load_module(modules, &import_path)?;
        modules[index].imports.push(ModuleImport {
          module,
          identifiers: import_stmt.identifiers,
        });
      }
    }

    self.event_handlers.append(&mut handlers);
    Ok(index)
  }

  /// Find the functions an import asks for, in the order the module declares them.
  fn select_functions(
    &self,
    module: &Module,
    identifiers: &[String],
  ) -> Result<Vec<usize>, anyhow::Error> {
    if identifiers.is_empty() {
      return Ok(module.functions.clone());
    }

    let selected: Vec<usize> = module
      .functions
      .iter()
      .copied()
      .filter(|&index| identifiers.contains(&self.functions[index].name))
      .collect();
    let missing: Vec<&str> = identifiers
      .iter()
      .filter(|name| {
        !selected
          .iter()
          .any(|&index| self.functions[index].name == **name)
      })
      .map(String::as_str)
      .collect();
    if !missing.is_empty() {
      anyhow::bail!("Missing imports: {}", missing.join(", "));
    }

    Ok(selected)
  }

  fn import_site_objects(
    &mut self,
    scope: symbol_table::ScopeId,
    path: &Path,
    identifiers: &[String],
  ) -> Result<(), anyhow::Error> {
    if identifiers.is_empty() {
      return Err(anyhow::anyhow!(
        "Site import from {} must name at least one UI object",
        path.display()
      ));
    }

    let input = std::fs::read_to_string(path)
      .with_context(|| format!("Failed to read site {}", path.display()))?;
    let site = site::Site::from_json(&input)
      .with_context(|| format!("Failed to load site {}", path.display()))?;

    for name in identifiers {
      if name == "key" {
        anyhow::bail!(
          "`key` always means the keyboard, so a UI object can't be called that. Rename the UI object in CatWeb"
        );
      }
      let globalid = site
        .find_globalid(name)
        .with_context(|| format!("Failed to import from site {}", path.display()))?;
      let symbol_type = SymbolType::UIObject {
        globalid: globalid.to_string(),
      };

      // The same UI object may be imported twice
      let already_imported = self
        .symbol_table
        .find_in_scope(scope, name)
        .is_some_and(|symbol| symbol.symbol_type == symbol_type);
      if !already_imported {
        self.symbol_table.add_symbol(scope, name, symbol_type)?;
      }
    }

    Ok(())
  }

  fn compile_expression(
    self: &mut Compiler,
    expr: &parser::Expression,
  ) -> Result<codegen::Expression, anyhow::Error> {
    // Compile the expression based on it's type
    match expr {
      parser::Expression::Literal(literal) => {
        if let parser::Literal::String(text) = literal {
          self.check_function_name_in_text(text)?;
        }

        let content = match literal {
          parser::Literal::Bool(bool) => codegen::Argument::Literal(codegen::Literal {
            value: bool.to_string(),
          }),
          parser::Literal::Float(inner_string)
          | parser::Literal::Integer(inner_string)
          | parser::Literal::String(inner_string) => codegen::Argument::Literal(codegen::Literal {
            value: inner_string.to_owned(),
          }),
          parser::Literal::RawString(inner_string) => {
            codegen::Argument::RawString(inner_string.to_owned())
          }
        };
        Ok(codegen::Expression {
          dependencies: Vec::new(),
          content: Some(content),
        })
      }
      parser::Expression::Identifier(name) => {
        // TODO: Lookup identifier in symbol table
        let symbol = self
          .symbol_table
          .resolve(self.current_scope(), name)
          .ok_or_else(|| anyhow::anyhow!("Undefined identifier `{}`", name))?;
        let content = match &symbol.symbol_type {
          SymbolType::UIObject { globalid } => codegen::Argument::Object {
            globalid: globalid.clone(),
          },
          SymbolType::Function { .. } => anyhow::bail!(
            "Function `{}` can't be used as a value, write its name as a string instead",
            name
          ),
          _ => codegen::Argument::Identifier(codegen::Variable {
            name: symbol.unique_name.clone(),
          }),
        };
        Ok(codegen::Expression {
          dependencies: Vec::new(),
          content: Some(content),
        })
      }
      parser::Expression::CWScriptBlockID(block_id) => {
        anyhow::bail!(
          "Block ID `#{}` can only be called, not used as a value",
          block_id
        )
        // codegen::Expression {
        //   dependencies: Vec::new(),
        //   content: Some(codegen::CWScriptBlockID{ id: block_id.clone() }),
        // }
      }
      parser::Expression::Call {
        function,
        arguments,
      } => self.compile_call(function, arguments),
      parser::Expression::BinOperation { lhs, op, rhs } => {
        // FIXME: Wrong implementation: Binary operations are not compiled with primitive calls
        // TODO: Operator overloading?
        let lhs_compiled = self.compile_expression(lhs)?;
        let rhs_compiled = self.compile_expression(rhs)?;

        let lhs_as_arg = lhs_compiled.content.ok_or_else(Self::no_value_error)?;
        let rhs_as_arg = rhs_compiled.content.ok_or_else(Self::no_value_error)?;
        let arguments = vec![
          // FIXME: Wrong implementation: Calculation of expressions should be standalone dependencies as well
          lhs_as_arg, rhs_as_arg,
        ];
        Self::check_function_arguments(&arguments)?;
        let function_name = Self::map_bin_op(op)?;
        let function_name = self.use_function_named(&function_name).with_context(|| {
          format!(
            "The {:?} operator needs `{}` from math.lxs",
            op, function_name
          )
        })?;
        // Generate the call
        let call = codegen::Call::FunctionCall {
          dependencies: vec![lhs_compiled.dependencies, rhs_compiled.dependencies]
            .into_iter()
            .flatten()
            .collect(),
          function_name,
          arguments,
          return_var: None, // FIXME: Match return variable
        };

        // Wrap it in an expression
        Ok(codegen::Expression {
          dependencies: vec![call],
          // FIXME: Binary operations compilation unimplemented, calculated contents are not passed as variable
          content: None, // FIXME: Match return variable
        })
      }

      // TODO: Implement unary operation compilation
      parser::Expression::UnaryOperation { .. } => {
        anyhow::bail!("Unary operators are not supported yet")
      }
    }
  }

  pub fn compile_call(
    &mut self,
    function: &parser::Expression,
    arguments: &[parser::Expression],
  ) -> Result<codegen::Expression, anyhow::Error> {
    // Compile arguments of the call first
    let (dependencies, arguments): (Vec<Vec<codegen::Call>>, Vec<codegen::Argument>) = arguments
      .iter()
      .enumerate()
      .map(|(index, arg)| {
        if let Some(name) = self.compile_function_slot(function, index, arg) {
          return Ok((Vec::new(), name));
        }
        let dep_expr = self.compile_expression(arg)?;
        let dep_var = dep_expr.content.ok_or_else(Self::no_value_error)?;
        Ok((dep_expr.dependencies, dep_var))
      })
      .collect::<Result<Vec<_>, anyhow::Error>>()?
      .into_iter()
      .unzip();

    // Match cases based on type of the function call
    match function {
      // Normal function calls
      // FIXME: Handle function inlining
      parser::Expression::Identifier(iden) => {
        let function_name = self.use_function_named(iden)?;
        Self::check_function_arguments(&arguments)?;
        Ok(codegen::Expression {
          dependencies: vec![codegen::Call::FunctionCall {
            dependencies: dependencies.into_iter().flatten().collect(),
            function_name,
            arguments,
            // FIXME: Return variable handling
            return_var: None,
          }],
          // FIXME: Return values from function calls is not implemented yet
          content: None,
        })
      }

      // Function call by block id (raw calls)
      parser::Expression::CWScriptBlockID(action_id) => {
        Ok(codegen::Expression {
          dependencies: vec![codegen::Call::CWScriptBlockCall {
            dependencies: dependencies.into_iter().flatten().collect(),
            block_id: codegen::CWScriptBlockID {
              id: action_id.to_owned(),
            },
            arguments,
            return_var: None,
          }],
          // FIXME: Return values from raw calls not implemented yet
          content: None,
        })
      }
      parser::Expression::Call { .. } => {
        anyhow::bail!("Calling the result of a call is not supported yet")
      }
      others => anyhow::bail!(
        "Only functions and block IDs can be called, found {:?}",
        others
      ),
    }
  }

  /// Include the function a call or operator refers to, and return its name in the compiled script.
  fn use_function_named(&mut self, name: &str) -> Result<codegen::Variable, anyhow::Error> {
    let symbol = self
      .symbol_table
      .resolve(self.current_scope(), name)
      .ok_or_else(|| anyhow::anyhow!("Undefined function `{}`", name))?;
    let SymbolType::Function { index } = symbol.symbol_type else {
      anyhow::bail!("`{}` is not a function", name);
    };
    Ok(codegen::Variable {
      name: self.use_function(index),
    })
  }

  /// Compile a string in a slot where a block expects a function's name, like in
  /// `#132(#"Run function", "f")`. Returns None for anything else.
  fn compile_function_slot(
    &mut self,
    block: &parser::Expression,
    index: usize,
    argument: &parser::Expression,
  ) -> Option<codegen::Argument> {
    let parser::Expression::CWScriptBlockID(block_id) = block else {
      return None;
    };
    if !codegen::schema::input_at(block_id, index)?.is_function_name() {
      return None;
    }
    let parser::Expression::Literal(literal) = argument else {
      return None;
    };
    match literal {
      parser::Literal::String(name) => {
        let function = self.find_function_by_text(name)?;
        Some(codegen::Argument::Literal(codegen::Literal {
          value: self.use_function(function),
        }))
      }
      parser::Literal::RawString(name) => {
        let function = self.find_function_by_text(name)?;
        Some(codegen::Argument::RawString(self.use_function(function)))
      }
      _ => None,
    }
  }

  /// Strings elsewhere may end up in such a slot too, for example through a parameter. Include the
  /// function they name, and make sure that it wasn't renamed as the string would be wrong then.
  fn check_function_name_in_text(&mut self, text: &str) -> Result<(), anyhow::Error> {
    if let Some(index) = self.find_function_by_text(text) {
      let unique_name = self.use_function(index);
      if unique_name != text {
        anyhow::bail!(
          "\"{}\" may refer to the function `{}`, but another file has a function with that name too. Rename one of them",
          text,
          text
        );
      }
    }
    Ok(())
  }

  /// Find a function of the current module by a name in a string, which parameters can't shadow.
  fn find_function_by_text(&self, text: &str) -> Option<usize> {
    let scope = self.current_scope();
    let module_scope = self.symbol_table.parent(scope).unwrap_or(scope);
    match self
      .symbol_table
      .find_in_scope(module_scope, text)?
      .symbol_type
    {
      SymbolType::Function { index } => Some(index),
      _ => None,
    }
  }

  fn current_scope(&self) -> symbol_table::ScopeId {
    *self
      .scope_stack
      .last()
      .expect("Scope stack should not be empty")
  }

  /// Reject arguments that can only be passed to raw block calls.
  fn check_function_arguments(arguments: &[codegen::Argument]) -> Result<(), anyhow::Error> {
    for argument in arguments {
      match argument {
        // FIXME: Find out how CatWeb encodes UI objects inside argument tuples
        codegen::Argument::Object { .. } => anyhow::bail!(
          "Passing UI objects to functions is not supported yet, use them in a block call like `#8(...)` instead"
        ),
        codegen::Argument::RawString(text) => anyhow::bail!(
          "Raw string `#\"{}\"` can only be used in block calls, use \"{}\" instead",
          text,
          text
        ),
        codegen::Argument::Literal(_) | codegen::Argument::Identifier(_) => {}
      }
    }
    Ok(())
  }

  // FIXME: Remove once calls and binary operations have return values
  fn no_value_error() -> anyhow::Error {
    anyhow::anyhow!(
      "Using the result of a call or binary operation as a value is not supported yet"
    )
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
  #[allow(dead_code)]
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
  #[allow(dead_code, unused_variables)]
  pub fn generate_catweb_sync_call(
    name: codegen::Variable,
    argument: Vec<codegen::Argument>,
  ) -> codegen::Call {
    codegen::Call::CWScriptBlockCall {
      dependencies: Vec::new(),
      block_id: codegen::CWScriptBlockID { id: "".to_string() }, // FIXME: Change ActionBlockID to the correct block ID
      arguments: argument,
      return_var: None, // FIXME: Handle return variable for sync calls
    }
  }
}
