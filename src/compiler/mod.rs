use std::collections::HashMap;
use std::path::{Component, Path, PathBuf};
use std::vec;

use crate::codegen;
use crate::events;
use crate::keys;
use crate::parser;
use crate::parser::{BinOperator, ExpressionKind, Span, Spanned};

use anyhow::{self, Context};

use self::errors::{At, Located};
use self::symbol_table::{SymbolTable, SymbolType};

pub use self::errors::{Error, Location, Warning};

mod errors;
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
  /// Index of the module that declares the function.
  module: usize,
  declaration: parser::FunctionDeclaration,
}

/// `on` block from the compiled file or from one of the modules it imports.
#[derive(Debug, PartialEq, Clone)]
struct EventHandler {
  /// Index of the module that has the block.
  module: usize,
  declaration: parser::EventHandler,
}

/// A source file. Each one only sees its own functions and what it imports itself.
#[derive(Debug, PartialEq, Clone)]
struct Module {
  /// `None` if the program being compiled didn't come from a file.
  path: Option<PathBuf>,
  scope: symbol_table::ScopeId,
  /// Indices into `Compiler::functions`.
  functions: Vec<usize>,
  imports: Vec<ModuleImport>,
  /// The path in the compiled file's import that led to this module, unless it's that file.
  imported_at: Option<Span>,
  /// Whether something went wrong that would have given the module more names.
  is_missing_names: bool,
}

#[derive(Debug, PartialEq, Clone)]
struct ModuleImport {
  /// Index of the imported module.
  module: usize,
  /// Imports every function if empty.
  identifiers: Vec<parser::Identifier>,
  path_span: Span,
}

/// A module that is in `Compiler::modules`, but whose imports aren't yet.
struct LoadingModule {
  index: usize,
  /// Directory that the imports are relative to.
  base_dir: PathBuf,
  /// Imports that are left to load.
  imports: vec::IntoIter<parser::ImportStatement>,
  handlers: Vec<EventHandler>,
}

/// Index of the compiled file in `Compiler::modules`.
const ROOT_MODULE: usize = 0;

/// Compiler module:
///
/// Transforms the parsed syntax tree into an intermediate representation (IR) suitable for code generation.
///
/// This includes tasks such as:
/// - Expanding expressions and statements into CatWeb equivalent structures (calls/ control flow structures)
/// - Inlining functions marked with the `inline` attribute
#[derive(Debug, Clone)]
pub struct Compiler {
  syntax_tree: parser::Program,
  symbol_table: SymbolTable,
  scope_stack: Vec<symbol_table::ScopeId>,
  base_dir: PathBuf,
  source_path: Option<PathBuf>,
  /// Contents of files that differ from what is on the disk, by their canonical path.
  open_files: HashMap<PathBuf, String>,
  /// Whether the compiled file has syntax errors, so that some of its names are unknown.
  is_partial: bool,
  /// The compiled file, followed by everything it imports.
  modules: Vec<Module>,
  /// Index of the module that has the code being compiled.
  current_module: usize,
  /// Functions of all loaded modules, including unused ones.
  functions: Vec<Function>,
  /// Indices of the functions to compile, which grows as calls to other functions are found.
  used_functions: Vec<usize>,
  /// Handlers of all loaded modules, in the order of their cards.
  event_handlers: Vec<EventHandler>,
  warnings: Vec<Warning>,
  errors: Vec<Error>,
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
      open_files: HashMap::new(),
      is_partial: false,
      modules: Vec::new(),
      current_module: ROOT_MODULE,
      functions: Vec::new(),
      used_functions: Vec::new(),
      event_handlers: Vec::new(),
      warnings: Vec::new(),
      errors: Vec::new(),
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

  /// Use these contents instead of what is on the disk, by canonical path.
  pub fn set_open_files(&mut self, files: HashMap<PathBuf, String>) {
    self.open_files = files;
  }

  /// Compile a program that has syntax errors, to find other errors in the rest of it. Names that
  /// aren't defined are fine then, as they may be in a part that's missing.
  pub fn allow_missing_names(&mut self) {
    self.is_partial = true;
  }

  /// Warnings found by `compile`, also if it returned errors.
  pub fn warnings(&self) -> &[Warning] {
    &self.warnings
  }

  /// The file being compiled, if there is one.
  pub fn source_path(&self) -> Option<&Path> {
    self.source_path.as_deref()
  }

  // TODO: See if the implementation is correct
  /// Compile the program, or return everything that is wrong with it.
  pub fn compile(self: &mut Compiler) -> Result<codegen::Program, Vec<Error>> {
    self.resolve_imports();

    // Compiled first, as this finds the functions that they use
    let mut handlers = Vec::new();
    for handler in self.event_handlers.clone() {
      handlers.extend(self.compile_event_handler(&handler));
    }

    // Compiling a function may add the functions it calls to the end of the list
    let mut imported = Vec::new();
    let mut own = Vec::new();
    let mut next = 0;
    while let Some(&index) = self.used_functions.get(next) {
      let name = self.use_function(index);
      let function = self.functions[index].clone();
      let item = self.compile_function(name, &function);
      if function.module == ROOT_MODULE {
        own.push(item);
      } else {
        imported.push(item);
      }
      next += 1;
    }

    if !self.errors.is_empty() {
      return Err(std::mem::take(&mut self.errors));
    }
    imported.append(&mut own);
    imported.append(&mut handlers);
    Ok(codegen::Program::new(imported))
  }

  /// Remember an error in the current module. `context` says what it is in, like a function.
  fn report(&mut self, context: Option<&str>, error: Located) {
    let message = error.to_string();
    let module = &self.modules[self.current_module];
    self.errors.push(Error {
      full_message: match context {
        Some(context) => format!("{context}: {message}"),
        None => message.clone(),
      },
      message,
      location: Location {
        path: module.path.clone(),
        span: error.span,
      },
      imported_at: module.imported_at,
    });
  }

  /// Whether the current module may have names that the compiler doesn't know about.
  fn is_missing_names(&self) -> bool {
    self.modules[self.current_module].is_missing_names
  }

  // FIXME: Implement function inlining
  fn compile_function(&mut self, name: String, function: &Function) -> codegen::Item {
    let func = &function.declaration;
    let context = format!("In function `{}`", func.name.value);
    self.current_module = function.module;
    let scope = self
      .symbol_table
      .enter_scope(self.modules[function.module].scope);

    let mut parameters = Vec::with_capacity(func.parameters.len());
    for param in &func.parameters {
      let parameter = match &param.value {
        ExpressionKind::Identifier(name) => {
          self
            .symbol_table
            .add_symbol(scope, name, SymbolType::Variable)
        }
        _ => Err(anyhow::anyhow!("Function parameters must be names")),
      };
      match parameter.at(param.span) {
        Ok(symbol) => parameters.push(codegen::Variable {
          name: symbol.unique_name,
        }),
        Err(error) => self.report(Some(&context), error),
      }
    }

    codegen::Item::FunctionDeclaration {
      name,
      body: self.compile_body(scope, &func.body, &context),
      parameters,
    }
  }

  fn compile_body(
    &mut self,
    scope: symbol_table::ScopeId,
    body: &[parser::Statement],
    context: &str,
  ) -> Vec<codegen::Statement> {
    self.scope_stack.push(scope);
    let mut compiled = Vec::with_capacity(body.len());
    for statement in body {
      match self.compile_statement(statement).at(statement.span()) {
        Ok(statement) => compiled.push(statement),
        Err(error) => self.report(Some(context), error),
      }
    }
    self
      .scope_stack
      .pop()
      .expect("Scope of the body should be on stack");
    compiled
  }

  /// Compile an `on` block. Returns None if there is an error in what comes before its body.
  fn compile_event_handler(&mut self, handler: &EventHandler) -> Option<codegen::Item> {
    let parser::EventHandler {
      event: declared,
      parameters,
      body,
      position,
    } = &handler.declaration;
    self.current_module = handler.module;
    let Module { path, scope, .. } = &self.modules[handler.module];
    let (path, module_scope) = (path.clone(), *scope);
    let context = format!(
      "In `on {}` at {}",
      declared,
      Location {
        path: path.clone(),
        span: Span {
          start: *position,
          end: *position
        }
      }
    );

    let event = events::find_or_explain(&declared.name.value, declared.target_kind())
      .at(declared.name.span)
      .map_err(|error| self.report(Some(&context), error))
      .ok();
    let target = match &declared.target {
      Some(parser::EventTarget::UIObject(name)) => self
        .resolve_event_target(module_scope, &name.value)
        .at(name.span)
        .map(Some),
      Some(parser::EventTarget::Key(name)) => {
        self.check_key_name(name, path);
        Ok(Some(codegen::Argument::Literal(codegen::Literal {
          value: name.value.clone(),
        })))
      }
      Some(parser::EventTarget::AnyKey) | None => Ok(None),
    };
    let target = target
      .map_err(|error| self.report(Some(&context), error))
      .ok();

    let scope = self.symbol_table.enter_scope(module_scope);
    self.declare_event_parameters(scope, event, parameters, &context);
    let body = self.compile_body(scope, body, &context);

    Some(codegen::Item::Handler {
      id: event?.id.to_string(),
      target: target?,
      body,
    })
  }

  /// Find the UI object that an event belongs to.
  fn resolve_event_target(
    &self,
    scope: symbol_table::ScopeId,
    name: &str,
  ) -> Result<codegen::Argument, anyhow::Error> {
    let Some(symbol) = self.symbol_table.resolve(scope, name) else {
      if self.is_missing_names() {
        return Ok(codegen::Argument::RawString(name.to_string()));
      }
      anyhow::bail!("Undefined UI object `{name}`, import it from a site JSON first");
    };
    match &symbol.symbol_type {
      SymbolType::UIObject { globalid } => Ok(codegen::Argument::Object {
        globalid: globalid.clone(),
      }),
      _ => anyhow::bail!("`{name}` is not a UI object, so it has no events"),
    }
  }

  /// Warn about a key that CatWeb doesn't know.
  fn check_key_name(&mut self, key: &Spanned<String>, path: Option<PathBuf>) {
    let name = &key.value;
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
        path,
        span: key.span,
      },
      message,
    });
  }

  /// Make the author's names refer to the variables in which CatWeb provides the event's values.
  /// `event` is `None` if it's unknown.
  fn declare_event_parameters(
    &mut self,
    scope: symbol_table::ScopeId,
    event: Option<&events::Event>,
    names: &[parser::Identifier],
    context: &str,
  ) {
    if let Some(event) = event
      && let [first, .., last] | [first @ last] = &names[event.parameters.len().min(names.len())..]
    {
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
      let error = anyhow::anyhow!(
        "Too many event parameters: found {}, but the event {}",
        names.len(),
        provided
      );
      let span = first.span.to(last.span);
      self.report(Some(context), Located::new(span, error));
    }

    // Declared even if the event doesn't provide it, so that using it isn't another error. Its own
    // name is as good as any then, as the script won't be compiled.
    let provided = event.map_or(&[][..], |event| event.parameters);
    for (index, name) in names.iter().enumerate() {
      if name.value == "_" {
        continue;
      }
      let variable = provided
        .get(index)
        .map_or(name.value.as_str(), |value| value.variable);
      let result = self
        .symbol_table
        .add_named_variable(scope, &name.value, variable)
        .map_err(|_| anyhow::anyhow!("Duplicate event parameter `{}`", name.value));
      if let Err(error) = result.at(name.span) {
        self.report(Some(context), error);
      }
    }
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
  fn resolve_imports(&mut self) {
    let program = self.syntax_tree.clone();
    let root = Module {
      path: self.source_path.clone(),
      scope: self.symbol_table.root_scope(),
      functions: Vec::new(),
      imports: Vec::new(),
      imported_at: None,
      is_missing_names: self.is_partial,
    };
    self.load_modules(root, program);

    let mut imported = Vec::new();
    for index in 0..self.modules.len() {
      self.current_module = index;
      let Module {
        scope,
        functions,
        imports,
        ..
      } = self.modules[index].clone();
      for function in functions {
        let span = self.functions[function].declaration.name.span;
        if let Err(error) = self
          .symbol_table
          .declare(
            scope,
            &self.functions[function].name,
            SymbolType::Function { index: function },
          )
          .at(span)
        {
          self.report(None, error);
        }
      }
      for import in imports {
        for (function, span) in self.select_functions(&import) {
          let name = &self.functions[function].name;
          let result = self
            .symbol_table
            .declare(scope, name, SymbolType::Function { index: function })
            .with_context(|| format!("Failed to import `{name}`"));
          if let Err(error) = result.at(span) {
            self.report(None, error);
          }
          if index == ROOT_MODULE {
            imported.push(function);
          }
        }
      }
    }

    // Used first, so that they get to keep their names
    imported.extend(self.modules[ROOT_MODULE].functions.iter());
    for index in imported {
      self.use_function(index);
    }
  }

  /// Include a function in the compiled script and return its name there.
  fn use_function(&mut self, index: usize) -> String {
    if let Some(unique_name) = &self.functions[index].unique_name {
      return unique_name.clone();
    }

    let Function { name, module, .. } = &self.functions[index];
    let module_scope = self.modules[*module].scope;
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

  /// The path that identifies a file, whether it exists or not.
  pub fn canonical_path(path: &Path) -> PathBuf {
    if let Ok(canonical) = std::fs::canonicalize(path) {
      return canonical;
    }
    // Editors can have files open that aren't saved or were deleted
    if let (Some(directory), Some(name)) = (path.parent(), path.file_name())
      && let Ok(directory) = std::fs::canonicalize(directory)
    {
      return directory.join(name);
    }
    let mut normalized = PathBuf::new();
    for component in path.components() {
      match component {
        Component::CurDir => {}
        Component::ParentDir if normalized.file_name().is_some() => {
          normalized.pop();
        }
        _ => normalized.push(component),
      }
    }
    normalized
  }

  fn read_file(&self, path: &Path) -> Result<String, anyhow::Error> {
    if let Some(contents) = self.open_files.get(&Self::canonical_path(path)) {
      return Ok(contents.clone());
    }
    // Reading something like `/dev/zero` would never end
    anyhow::ensure!(std::fs::metadata(path)?.is_file(), "This is not a file");
    Ok(std::fs::read_to_string(path)?)
  }

  /// Load the compiled file and everything that it imports.
  fn load_modules(&mut self, root: Module, program: parser::Program) {
    // The importers of the module at the end, from the outside in. Not on the call stack, which
    // long chains of imports would fill up.
    let mut loading = vec![self.add_module(root, program, self.base_dir.clone())];
    while let Some(LoadingModule {
      index,
      base_dir,
      imports,
      handlers,
    }) = loading.last_mut()
    {
      let index = *index;
      self.current_module = index;
      let Some(import) = imports.next() else {
        // After the handlers of everything that it imports
        self.event_handlers.append(handlers);
        loading.pop();
        continue;
      };

      let path = self.resolve_import_path(base_dir, &import.path.value);
      let result = if import.is_site {
        self.import_site_objects(self.modules[index].scope, &path, &import)
      } else {
        self
          .load_module(index, &path, import.path.span)
          .map(|(module, started)| {
            loading.extend(started);
            self.modules[index].imports.push(ModuleImport {
              module,
              identifiers: import.identifiers,
              path_span: import.path.span,
            });
          })
      };
      if let Err(error) = result.at(import.path.span) {
        self.modules[index].is_missing_names = true;
        self.report(None, error);
      }
    }
  }

  /// Load a module that `importer` imports, unless that was done already. Returns the module's
  /// index, and the rest of the work if it wasn't loaded yet.
  fn load_module(
    &mut self,
    importer: usize,
    path: &Path,
    path_span: Span,
  ) -> Result<(usize, Option<LoadingModule>), anyhow::Error> {
    let canonical = Self::canonical_path(path);
    if let Some(index) = self
      .modules
      .iter()
      .position(|module| module.path.as_ref() == Some(&canonical))
    {
      return Ok((index, None));
    }

    let input = self
      .read_file(path)
      .with_context(|| format!("Failed to read module {}", path.display()))?;
    let program = parser::Parser::new()
      .parse_program_from_str(&input)
      .with_context(|| format!("Failed to parse module {}", path.display()))?;

    let base_dir = path
      .parent()
      .map(Path::to_path_buf)
      .unwrap_or_else(|| self.base_dir.clone());
    let module = Module {
      path: Some(canonical),
      scope: self.symbol_table.enter_module_scope(),
      functions: Vec::new(),
      imports: Vec::new(),
      imported_at: self.modules[importer].imported_at.or(Some(path_span)),
      is_missing_names: false,
    };
    let loading = self.add_module(module, program, base_dir);
    Ok((loading.index, Some(loading)))
  }

  /// Add a module with the contents of `program`, but without what it imports.
  fn add_module(
    &mut self,
    module: Module,
    program: parser::Program,
    base_dir: PathBuf,
  ) -> LoadingModule {
    let index = self.modules.len();
    // Added before its imports are loaded, so that modules can import each other
    self.modules.push(module);

    let mut handlers = Vec::new();
    let mut export_as = None;
    for item in program.main_block {
      match item {
        parser::Item::Attribute(attribute) => match attribute.value {
          parser::Attribute::ExportAs(name) => {
            export_as.get_or_insert(name);
          }
          parser::Attribute::Inline => {}
        },
        parser::Item::FunctionDeclaration(declaration) => {
          let name = export_as
            .take()
            .unwrap_or_else(|| declaration.name.value.clone());
          self.modules[index].functions.push(self.functions.len());
          self.functions.push(Function {
            unique_name: None,
            name,
            module: index,
            declaration,
          });
        }
        parser::Item::EventHandler(declaration) => handlers.push(EventHandler {
          module: index,
          declaration,
        }),
      }
    }

    LoadingModule {
      index,
      base_dir,
      imports: program.import_statements.into_iter(),
      handlers,
    }
  }

  /// Find the functions an import asks for, in the order the module declares them, with the part
  /// of the import that asks for them. Reports the ones that don't exist.
  fn select_functions(&mut self, import: &ModuleImport) -> Vec<(usize, Span)> {
    let functions = self.modules[import.module].functions.clone();
    // In a file with syntax errors, a function may be in a part that's missing
    let may_be_missing = import.module == ROOT_MODULE && self.is_partial;
    if import.identifiers.is_empty() {
      self.modules[self.current_module].is_missing_names |= may_be_missing;
      return functions
        .into_iter()
        .map(|function| (function, import.path_span))
        .collect();
    }

    let selected: Vec<(usize, Span)> = functions
      .into_iter()
      .filter_map(|function| {
        let name = &self.functions[function].name;
        let identifier = import
          .identifiers
          .iter()
          .find(|identifier| identifier.value == *name)?;
        Some((function, identifier.span))
      })
      .collect();
    for identifier in &import.identifiers {
      let is_selected = selected
        .iter()
        .any(|&(function, _)| self.functions[function].name == identifier.value);
      if is_selected {
        continue;
      }
      self.modules[self.current_module].is_missing_names = true;
      if !may_be_missing {
        let error = anyhow::anyhow!("Missing imports: {}", identifier.value);
        self.report(None, Located::new(identifier.span, error));
      }
    }
    selected
  }

  fn import_site_objects(
    &mut self,
    scope: symbol_table::ScopeId,
    path: &Path,
    import: &parser::ImportStatement,
  ) -> Result<(), anyhow::Error> {
    if import.identifiers.is_empty() {
      return Err(anyhow::anyhow!(
        "Site import from {} must name at least one UI object",
        path.display()
      ));
    }

    let input = self
      .read_file(path)
      .with_context(|| format!("Failed to read site {}", path.display()))?;
    let site = site::Site::from_json(&input)
      .with_context(|| format!("Failed to load site {}", path.display()))?;

    for identifier in &import.identifiers {
      let name = &identifier.value;
      let result = self.import_site_object(scope, path, &site, name);
      if let Err(error) = result.at(identifier.span) {
        self.modules[self.current_module].is_missing_names = true;
        self.report(None, error);
      }
    }
    Ok(())
  }

  fn import_site_object(
    &mut self,
    scope: symbol_table::ScopeId,
    path: &Path,
    site: &site::Site,
    name: &str,
  ) -> Result<(), anyhow::Error> {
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

    self.symbol_table.declare(scope, name, symbol_type)
  }

  /// Compile an expression. The error is about the smallest expression that causes it.
  fn compile_expression(
    self: &mut Compiler,
    expr: &parser::Expression,
  ) -> Result<codegen::Expression, anyhow::Error> {
    Ok(self.compile_expression_kind(&expr.value).at(expr.span)?)
  }

  fn compile_expression_kind(
    &mut self,
    expr: &ExpressionKind,
  ) -> Result<codegen::Expression, anyhow::Error> {
    // Compile the expression based on it's type
    match expr {
      ExpressionKind::Literal(literal) => {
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
      ExpressionKind::Identifier(name) => {
        // TODO: Lookup identifier in symbol table
        let Some(symbol) = self.symbol_table.resolve(self.current_scope(), name) else {
          if self.is_missing_names() {
            return Ok(codegen::Expression {
              dependencies: Vec::new(),
              content: Some(codegen::Argument::Identifier(codegen::Variable {
                name: name.clone(),
              })),
            });
          }
          anyhow::bail!("Undefined identifier `{}`", name);
        };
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
      ExpressionKind::CWScriptBlockID(block_id) => {
        anyhow::bail!(
          "Block ID `#{}` can only be called, not used as a value",
          block_id
        )
        // codegen::Expression {
        //   dependencies: Vec::new(),
        //   content: Some(codegen::CWScriptBlockID{ id: block_id.clone() }),
        // }
      }
      ExpressionKind::Call {
        function,
        arguments,
      } => self.compile_call(function, arguments),
      ExpressionKind::BinOperation { lhs, op, rhs } => {
        // FIXME: Wrong implementation: Binary operations are not compiled with primitive calls
        // TODO: Operator overloading?
        let lhs_compiled = self.compile_expression(lhs)?;
        let rhs_compiled = self.compile_expression(rhs)?;

        let lhs_as_arg = lhs_compiled
          .content
          .ok_or_else(Self::no_value_error)
          .at(lhs.span)?;
        let rhs_as_arg = rhs_compiled
          .content
          .ok_or_else(Self::no_value_error)
          .at(rhs.span)?;
        Self::check_function_argument(&lhs_as_arg).at(lhs.span)?;
        Self::check_function_argument(&rhs_as_arg).at(rhs.span)?;
        let arguments = vec![
          // FIXME: Wrong implementation: Calculation of expressions should be standalone dependencies as well
          lhs_as_arg, rhs_as_arg,
        ];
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
      ExpressionKind::UnaryOperation { .. } => {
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
    let mut dependencies = Vec::new();
    let mut compiled = Vec::with_capacity(arguments.len());
    for (index, argument) in arguments.iter().enumerate() {
      if let Some(name) = self.compile_function_slot(&function.value, index, &argument.value) {
        compiled.push(name);
        continue;
      }
      let expression = self.compile_expression(argument)?;
      let value = expression
        .content
        .ok_or_else(Self::no_value_error)
        .at(argument.span)?;
      dependencies.extend(expression.dependencies);
      compiled.push(value);
    }

    // Match cases based on type of the function call
    match &function.value {
      // Normal function calls
      // FIXME: Handle function inlining
      ExpressionKind::Identifier(iden) => {
        let function_name = self.use_function_named(iden).at(function.span)?;
        for (value, argument) in compiled.iter().zip(arguments) {
          Self::check_function_argument(value).at(argument.span)?;
        }
        Ok(codegen::Expression {
          dependencies: vec![codegen::Call::FunctionCall {
            dependencies,
            function_name,
            arguments: compiled,
            // FIXME: Return variable handling
            return_var: None,
          }],
          // FIXME: Return values from function calls is not implemented yet
          content: None,
        })
      }

      // Function call by block id (raw calls)
      ExpressionKind::CWScriptBlockID(action_id) => {
        Ok(codegen::Expression {
          dependencies: vec![codegen::Call::CWScriptBlockCall {
            dependencies,
            block_id: codegen::CWScriptBlockID {
              id: action_id.to_owned(),
            },
            arguments: compiled,
            return_var: None,
          }],
          // FIXME: Return values from raw calls not implemented yet
          content: None,
        })
      }
      ExpressionKind::Call { .. } => {
        anyhow::bail!("Calling the result of a call is not supported yet")
      }
      _ => {
        let error = anyhow::anyhow!("Only functions and block IDs can be called");
        Err(Located::new(function.span, error).into())
      }
    }
  }

  /// Include the function a call or operator refers to, and return its name in the compiled script.
  fn use_function_named(&mut self, name: &str) -> Result<codegen::Variable, anyhow::Error> {
    let Some(symbol) = self.symbol_table.resolve(self.current_scope(), name) else {
      if self.is_missing_names() {
        return Ok(codegen::Variable {
          name: name.to_string(),
        });
      }
      anyhow::bail!("Undefined function `{}`", name);
    };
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
    block: &ExpressionKind,
    index: usize,
    argument: &ExpressionKind,
  ) -> Option<codegen::Argument> {
    let ExpressionKind::CWScriptBlockID(block_id) = block else {
      return None;
    };
    if !codegen::schema::input_at(block_id, index)?.is_function_name() {
      return None;
    }
    let ExpressionKind::Literal(literal) = argument else {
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

  /// Reject an argument that can only be passed to raw block calls.
  fn check_function_argument(argument: &codegen::Argument) -> Result<(), anyhow::Error> {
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
      codegen::Argument::Literal(_) | codegen::Argument::Identifier(_) => Ok(()),
    }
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
