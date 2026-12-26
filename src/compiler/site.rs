//! Reads exported CatWeb site JSON, so scripts can refer to its UI objects by alias.

use anyhow::{Context, Result, anyhow};
use serde::Deserialize;

/// An exported CatWeb site. Only the fields needed to look up UI objects are read.
#[derive(Debug, Deserialize)]
pub struct Site {
  webcontent: Vec<Element>,
}

#[derive(Debug, Deserialize)]
struct Element {
  class: String,
  alias: Option<String>,
  globalid: Option<String>,
  #[serde(default)]
  children: Vec<Element>,
}

impl Site {
  pub fn from_json(input: &str) -> Result<Self> {
    serde_json::from_str(input).context("Invalid CatWeb site JSON")
  }

  /// Return the `globalid` of the only UI object with the given alias.
  ///
  /// Errors if no object or more than one object has that alias.
  pub fn find_globalid(&self, alias: &str) -> Result<&str> {
    let mut matches = Vec::new();
    collect_by_alias(&self.webcontent, alias, &mut matches);

    match matches.as_slice() {
      [] => Err(anyhow!("No UI object with alias \"{}\"", alias)),
      [element] => element
        .globalid
        .as_deref()
        .ok_or_else(|| anyhow!("UI object with alias \"{}\" has no globalid", alias)),
      _ => Err(anyhow!(
        "Alias \"{}\" is used by {} UI objects, but it must be unique",
        alias,
        matches.len()
      )),
    }
  }
}

fn collect_by_alias<'a>(elements: &'a [Element], alias: &str, matches: &mut Vec<&'a Element>) {
  for element in elements {
    // Scripts sit next to UI objects and can have aliases too, but they aren't UI objects
    if element.class != "script" && element.alias.as_deref() == Some(alias) {
      matches.push(element);
    }
    collect_by_alias(&element.children, alias, matches);
  }
}
