use serde::{Deserialize, Serialize};

/// Data structures of CatWeb JSONs, used for code generation.
#[derive(Debug, PartialEq, Clone, Serialize, Deserialize)]
pub struct Script {
  pub globalid: String,
  pub alias: String,
  pub class: String,
  pub content: Vec<CodeCard>,
}

#[derive(Debug, PartialEq, Clone, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Wrapper {
  Script(Vec<Script>),
}

/// In CatWeb, a "code card" is a rectangle block that you can write code in.
///
/// Which are either function declarations or event handlers.
#[derive(Debug, PartialEq, Clone, Serialize, Deserialize)]
#[serde(untagged)]
pub enum CodeCard {
  FunctionDeclaration(FunctionDeclaration),
  Event(Event),
}

#[derive(Debug, PartialEq, Clone, Serialize, Deserialize, Default)]
pub struct FunctionDeclaration {
  pub globalid: String,
  /// Position and width of the card in the CatWeb editor
  pub x: String,
  pub y: String,
  pub width: String,
  pub variable_overrides: Vec<FunctionParameter>,
  pub id: String,
  pub text: Vec<TextFieldValue>,
  pub actions: Vec<Action>,
}

#[derive(Debug, PartialEq, Clone, Serialize, Deserialize, Default)]
pub struct Event {
  pub globalid: String,
  /// Position and width of the card in the CatWeb editor
  pub x: String,
  pub y: String,
  pub width: String,
  pub id: String,
  pub text: Vec<TextFieldValue>,
  pub actions: Vec<Action>,
}

#[derive(Debug, PartialEq, Clone, Serialize, Deserialize)]
pub struct FunctionParameter {
  pub value: String,
}

#[derive(Debug, PartialEq, Clone, Serialize, Deserialize, Default)]
pub struct Action {
  pub globalid: String,
  pub id: String,
  pub text: Vec<TextFieldValue>,
}

#[derive(Debug, PartialEq, Clone, Serialize, Deserialize)]
#[serde(untagged)]
pub enum TextFieldValue {
  PlainText(String),
  Parameter(Parameter),
  Tuple(Tuple),
}

#[derive(Debug, PartialEq, Clone, Serialize, Deserialize)]
pub struct Tuple {
  pub value: Vec<TextFieldValue>,
  pub t: String, // "tuple"
}

impl Default for Tuple {
  fn default() -> Self {
    Self {
      value: vec![],
      t: "tuple".to_string(),
    }
  }
}

#[derive(Debug, PartialEq, Clone, Serialize, Deserialize, Default)]
pub struct Parameter {
  /// Left out of the JSON when an optional slot isn't filled in
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub value: Option<String>,
  /// Slot label, left out when the slot has none
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub l: Option<String>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub href: Option<String>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub assetbrowser: Option<String>,
  pub t: String,
}
