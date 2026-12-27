use std::cell::Cell;
use std::vec;

pub mod json;
pub mod schema;
pub mod structures;

pub use structures::*;

#[derive(Debug, PartialEq, Clone)]
pub struct CWBlockScriptGenerator {
  /// Number of global IDs handed out so far
  global_id_count: Cell<usize>,
}

impl CWBlockScriptGenerator {
  pub fn new() -> Self {
    Self {
      global_id_count: Cell::new(0),
    }
  }

  pub fn generate(&self, program: Program) -> String {
    let json_program = json::Wrapper::Script(vec![self.generate_program(program)]);
    serde_json::to_string(&json_program).unwrap()
  }

  /// Return a `globalid` that is unique within the generated output.
  fn next_global_id(&self) -> String {
    let count = self.global_id_count.get();
    self.global_id_count.set(count + 1);
    format!("lx{}", count)
  }

  pub fn generate_program(&self, program: Program) -> json::Script {
    json::Script {
      class: String::from("script"),
      alias: String::from(""),
      globalid: self.next_global_id(),
      content: program
        .main_block
        .into_iter()
        .enumerate()
        .map(|(index, item)| self.generate_item(item, index))
        .collect(),
    }
  }

  /// Generate a code card. `index` is its position among the cards, used to lay them out in a row.
  pub fn generate_item(&self, item: Item, index: usize) -> json::CodeCard {
    // Cards are 350 wide, so this leaves a gap of 50 between them
    let x = (5000 + index * 400).to_string();
    let y = "5000".to_string();
    let width = "350".to_string();

    match item {
      Item::FunctionDeclaration {
        name,
        parameters,
        body,
      } => {
        json::CodeCard::FunctionDeclaration(json::FunctionDeclaration {
          // ID: Function declaration
          id: "6".to_string(),
          text: vec![
            json::TextFieldValue::PlainText("Define function".to_string()),
            json::TextFieldValue::Parameter(json::Parameter {
              // Function name
              value: Some(name),
              t: "string".to_string(),
              l: Some("function".to_string()),
              ..Default::default()
            }),
          ],
          variable_overrides: parameters
            .into_iter()
            .map(|param| json::FunctionParameter { value: param.name })
            .collect(),
          actions: self.generate_body(body),
          globalid: self.next_global_id(),
          x,
          y,
          width,
        })
      }
      Item::Handler { id, target, body } => json::CodeCard::Event(json::Event {
        text: self.generate_event_text(&id, target),
        id,
        actions: self.generate_body(body),
        globalid: self.next_global_id(),
        x,
        y,
        width,
      }),
    }
  }

  /// Generate the text of an event's card, with `target` in its input slot.
  fn generate_event_text(&self, id: &str, target: Option<Argument>) -> Vec<json::TextFieldValue> {
    let mut target = target;
    schema::event_text(id)
      .expect("Every event should be in the bundled block schema")
      .iter()
      .filter_map(|slot| match slot {
        schema::Slot::Text(text) => Some(json::TextFieldValue::PlainText(text.clone())),
        schema::Slot::Input(input) => target
          .take()
          .map(|target| self.generate_block_argument(target, Some(input))),
      })
      .collect()
  }

  fn generate_body(&self, body: Vec<Statement>) -> Vec<json::Action> {
    body
      .into_iter()
      .flat_map(|statement| {
        // Put dependency calls before content, since dependencies should execute first
        statement.dependencies.into_iter().chain(statement.content)
      })
      .map(|call| self.generate_script_block(call))
      .collect()
  }

  pub fn generate_script_block(&self, call: Call) -> json::Action {
    match call {
      Call::CWScriptBlockCall {
        block_id,
        arguments,
        return_var,
        dependencies: _,
      } => {
        json::Action {
          text: arguments
            .into_iter()
            .enumerate()
            .map(|(index, arg)| {
              self.generate_block_argument(arg, schema::input_at(&block_id.id, index))
            })
            .chain(
              // Return variable are provided to CatWeb as the last parameter of the script block
              // So we append it to the end of the arguments list if it's Some
              //
              // Chain return_var as the last element if it's Some
              if let Some(return_var) = return_var {
                // Return a vector with the return_var as the only element if return_var is Some
                vec![json::TextFieldValue::Parameter(json::Parameter {
                  value: Some(return_var.name),
                  t: "string".to_string(), // TODO: Check if "string" is the correct value for key "t"
                  ..Default::default()     // TODO: Check if key "l" are crucial for import
                })]
              } else {
                // Else return_var is None, return empty vec
                vec![]
              },
            )
            .collect(),
          id: block_id.id,
          globalid: self.next_global_id(),
        }
      }
      Call::FunctionCall {
        dependencies: _,
        function_name,
        arguments,
        return_var,
      } => {
        // TODO: Replace with in-language implementation of call with inlining and export-as and to be put in symbol table for compiler to find, instead of hardcoding the implementation

        // Layout follows FUNC_RUN in src/lib/gen/schema.json
        json::Action {
          id: "132".to_string(),
          text: vec![
            json::TextFieldValue::PlainText("Run function".to_string()),
            json::TextFieldValue::Parameter(json::Parameter {
              value: Some(function_name.name),
              t: "string".to_string(),
              l: Some("function".to_string()),
              ..Default::default()
            }),
            json::TextFieldValue::Tuple(json::Tuple {
              value: arguments
                .into_iter()
                .map(|arg| self.generate_argument(arg, Some("any")))
                .collect(),
              t: "tuple".to_string(),
            }),
            json::TextFieldValue::PlainText("→".to_string()),
            json::TextFieldValue::Parameter(json::Parameter {
              value: return_var.map(|var| var.name),
              t: "string".to_string(),
              l: Some("variable?".to_string()),
              ..Default::default()
            }),
          ],
          globalid: self.next_global_id(),
        }
      }
    }
  }

  /// Generate an argument of a raw block call, using the type and label of the slot it fills.
  fn generate_block_argument(
    &self,
    argument: Argument,
    input: Option<&schema::Input>,
  ) -> json::TextFieldValue {
    let mut parameter = match self.generate_argument(argument, None) {
      json::TextFieldValue::Parameter(parameter) => parameter,
      text => return text,
    };
    let Some(input) = input else {
      return json::TextFieldValue::Parameter(parameter);
    };

    // A lone value in an argument list slot becomes a list of one
    if input.t == "tuple" {
      parameter.l = Some("any".to_string());
      return json::TextFieldValue::Tuple(json::Tuple {
        value: vec![json::TextFieldValue::Parameter(parameter)],
        ..Default::default()
      });
    }

    // A UI object is always an object, whatever the slot expects
    if parameter.t != "object" {
      parameter.t = input.t.clone();
    }
    parameter.l = input.l.clone();
    parameter.href = input.href.clone();
    parameter.assetbrowser = input.assetbrowser.clone();
    json::TextFieldValue::Parameter(parameter)
  }

  /// Generate an argument, using `label` as the slot label (key "l").
  fn generate_argument(&self, argument: Argument, label: Option<&str>) -> json::TextFieldValue {
    // TODO: Check if "string" is the correct value for key "t"
    let (value, t) = match argument {
      Argument::Literal(lit) => (lit.value, "string"),
      // FIXME: Referencing global variables not implemented
      Argument::Identifier(var) => (format!("{{l!{}}}", var.name), "string"),
      Argument::Object { globalid } => (globalid, "object"),
      Argument::RawString(rstr) => return json::TextFieldValue::PlainText(rstr),
    };
    json::TextFieldValue::Parameter(json::Parameter {
      value: Some(value),
      t: t.to_string(),
      l: label.map(str::to_string),
      ..Default::default()
    })
  }
}
