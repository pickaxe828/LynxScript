use anyhow::{Result, anyhow};

/// Stable identifier for a scope within the symbol table.
#[derive(Debug, PartialEq, Eq, Clone, Copy, Hash)]
pub struct ScopeId(pub usize);

/// Arena of scopes with explicit scope IDs for symbol insertion and lookup.
#[derive(Debug, PartialEq, Clone)]
pub struct SymbolTable {
  pub scopes: Vec<Scope>,
}

/// Single lexical scope with a parent link and owned symbols.
#[derive(Debug, PartialEq, Clone)]
pub struct Scope {
  pub parent: Option<ScopeId>,
  pub symbols: Vec<SymbolRecord>,
}

/// Represents a symbol in the symbol table, including its original name, unique name (for mangling), type, and scope.
#[derive(Debug, PartialEq, Eq, Clone)]
pub struct SymbolRecord {
  pub original_name: String,
  pub unique_name: String,
  pub symbol_type: SymbolType,
  pub scope_id: ScopeId,
}

/// Kind of symbol used for namespace and semantic checks.
#[derive(Debug, PartialEq, Eq, Clone)]
pub enum SymbolType {
  Variable,
  /// Function, referenced by its index in `Compiler::functions`. Its name in the compiled script
  /// is decided there, not by the symbol's `unique_name`.
  Function {
    index: usize,
  },
  #[allow(dead_code)] // Not implemented yet
  Event,
  /// UI object imported from a site JSON, referenced by its CatWeb `globalid`.
  UIObject {
    globalid: String,
  },
}

impl SymbolTable {
  pub fn new() -> Self {
    let root_scope = Scope {
      parent: None,
      symbols: Vec::new(),
    };
    Self {
      scopes: vec![root_scope],
    }
  }

  /// Return the root (global) scope ID.
  pub fn root_scope(&self) -> ScopeId {
    ScopeId(0)
  }

  /// Create a new scope under the given parent and return its ID.
  pub fn enter_scope(&mut self, parent: ScopeId) -> ScopeId {
    self.push_scope(Some(parent))
  }

  /// Create a scope for an imported module, which doesn't see any other scope.
  pub fn enter_module_scope(&mut self) -> ScopeId {
    self.push_scope(None)
  }

  fn push_scope(&mut self, parent: Option<ScopeId>) -> ScopeId {
    self.scopes.push(Scope {
      parent,
      symbols: Vec::new(),
    });
    ScopeId(self.scopes.len() - 1)
  }

  /// Return the scope around the given one.
  pub fn parent(&self, scope_id: ScopeId) -> Option<ScopeId> {
    self.scopes.get(scope_id.0).and_then(|scope| scope.parent)
  }

  /// Insert a symbol into the given scope, error on same-scope duplicates.
  pub fn add_symbol(
    &mut self,
    scope_id: ScopeId,
    name: &str,
    symbol_type: SymbolType,
  ) -> Result<SymbolRecord> {
    let is_shadowing = self.is_shadowing_name(scope_id, name);
    let unique_name = if is_shadowing {
      format!("{}__s{}", name, scope_id.0)
    } else {
      name.to_string()
    };

    if self.find_in_scope(scope_id, name).is_some() {
      return Err(anyhow!("`{}` is already defined", name));
    }

    let scope = self
      .scopes
      .get_mut(scope_id.0)
      .ok_or_else(|| anyhow!("Invalid scope id: {:?}", scope_id))?;

    let record = SymbolRecord {
      original_name: name.to_string(),
      unique_name,
      symbol_type,
      scope_id,
    };
    scope.symbols.push(record.clone());
    Ok(record)
  }

  /// Make a name refer to something, like when importing it. Doing that again does nothing, but
  /// it's an error if the name refers to something else in the same scope.
  pub fn declare(&mut self, scope_id: ScopeId, name: &str, symbol_type: SymbolType) -> Result<()> {
    let is_declared = self
      .find_in_scope(scope_id, name)
      .is_some_and(|symbol| symbol.symbol_type == symbol_type);
    if !is_declared {
      self.add_symbol(scope_id, name, symbol_type)?;
    }
    Ok(())
  }

  /// Insert a variable whose name in the compiled script is fixed, error on same-scope duplicates.
  pub fn add_named_variable(
    &mut self,
    scope_id: ScopeId,
    name: &str,
    unique_name: &str,
  ) -> Result<()> {
    self.add_symbol(scope_id, name, SymbolType::Variable)?;
    let symbol = self.scopes[scope_id.0]
      .symbols
      .last_mut()
      .expect("Symbol was just added");
    symbol.unique_name = unique_name.to_string();
    Ok(())
  }

  /// Find a symbol by name within a single scope only.
  pub fn find_in_scope(&self, scope_id: ScopeId, name: &str) -> Option<&SymbolRecord> {
    self.scopes.get(scope_id.0).and_then(|scope| {
      scope
        .symbols
        .iter()
        .find(|symbol| symbol.original_name == name)
    })
  }

  /// Resolve a name by walking parent scopes outward from the given scope.
  pub fn resolve(&self, scope_id: ScopeId, name: &str) -> Option<&SymbolRecord> {
    let mut scope_id = Some(scope_id);
    while let Some(current) = scope_id {
      if let Some(symbol) = self.find_in_scope(current, name) {
        return Some(symbol);
      }
      scope_id = self.scopes.get(current.0).and_then(|scope| scope.parent);
    }
    None
  }

  /// Check if a name exists in any ancestor scope.
  fn is_shadowing_name(&self, scope_id: ScopeId, name: &str) -> bool {
    let mut current = self.scopes.get(scope_id.0).and_then(|scope| scope.parent);
    while let Some(parent_id) = current {
      if self.find_in_scope(parent_id, name).is_some() {
        return true;
      }
      current = self.scopes.get(parent_id.0).and_then(|scope| scope.parent);
    }
    false
  }
}
