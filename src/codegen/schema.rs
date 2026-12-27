//! Slot types and labels of CatWeb's blocks, read from `src/lib/gen/schema.json`.

use std::collections::HashMap;
use std::sync::LazyLock;

use serde::Deserialize;

#[derive(Debug, Deserialize)]
struct Schema {
  actions: HashMap<String, Block>,
  events: HashMap<String, Block>,
}

#[derive(Debug, Deserialize)]
struct Block {
  id: String,
  text: Vec<Slot>,
}

#[derive(Debug, Deserialize)]
#[serde(untagged)]
pub enum Slot {
  Text(String),
  Input(Input),
}

/// An input slot of a block.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct Input {
  pub t: String,
  pub l: Option<String>,
  pub href: Option<String>,
  pub assetbrowser: Option<String>,
}

impl Input {
  /// Whether the slot takes the name of a function that is defined in a script.
  ///
  /// CatWeb tells labels apart with invisible characters: "function\u{200d}" is a script's function
  /// too (block 131), while "function\u{200b}" is a built-in math function (block 114).
  pub fn is_function_name(&self) -> bool {
    matches!(self.l.as_deref(), Some("function" | "function\u{200d}"))
  }
}

/// Texts of blocks by their ID.
type Texts = HashMap<String, Vec<Slot>>;

struct Blocks {
  actions: Texts,
  events: Texts,
}

static BLOCKS: LazyLock<Blocks> = LazyLock::new(|| {
  let schema: Schema = serde_json::from_str(include_str!("../lib/gen/schema.json"))
    .expect("The bundled block schema should be valid");
  let texts = |blocks: HashMap<String, Block>| {
    blocks
      .into_values()
      .map(|block| (block.id, block.text))
      .collect()
  };
  Blocks {
    actions: texts(schema.actions),
    events: texts(schema.events),
  }
});

/// Return the input slot at `index` in the text of an action block.
///
/// Returns None for unknown blocks and for positions that aren't inputs.
pub fn input_at(block_id: &str, index: usize) -> Option<&'static Input> {
  match BLOCKS.actions.get(block_id)?.get(index)? {
    Slot::Input(input) => Some(input),
    Slot::Text(_) => None,
  }
}

/// Return the text of an event's card, or None for unknown events.
pub fn event_text(event_id: &str) -> Option<&'static [Slot]> {
  BLOCKS.events.get(event_id).map(Vec::as_slice)
}
