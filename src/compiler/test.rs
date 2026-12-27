#[cfg(test)]
mod compiler_tests {
  use crate::{compiler::Compiler, compiler::symbol_table, parser::Parser};
  use insta::assert_debug_snapshot;

  #[test]
  fn test_simple_function_compiling() {
    let input = r#"
    #[export_as("c")]
    function add(a, b) {
      #0(#"", "Hello, World!");
    }"#;

    let syntax_tree = Parser.parse_program_from_str(input).unwrap();

    let mut compiler = Compiler::new(syntax_tree);
    let structure_res = compiler.compile().unwrap();

    assert_debug_snapshot!(structure_res);
  }

  #[test]
  fn test_symbol_table_shadowing_mangles() {
    use symbol_table::{SymbolTable, SymbolType};

    let mut table = SymbolTable::new();
    let root_scope = table.root_scope();
    let outer = table
      .add_symbol(root_scope, "x", SymbolType::Variable)
      .expect("Outer symbol should be added");

    let child_scope = table.enter_scope(root_scope);
    let inner = table
      .add_symbol(child_scope, "x", SymbolType::Variable)
      .expect("Inner symbol should be added");

    assert_eq!(outer.original_name, "x");
    assert_eq!(outer.unique_name, "x");
    assert_ne!(inner.unique_name, "x");

    let resolved = table
      .resolve(child_scope, "x")
      .expect("Inner shadowed symbol should resolve");
    assert_eq!(resolved.unique_name, inner.unique_name);
  }

  #[test]
  fn test_symbol_table_duplicate_in_scope_errors() {
    use symbol_table::{SymbolTable, SymbolType};

    let mut table = SymbolTable::new();
    let root_scope = table.root_scope();
    table
      .add_symbol(root_scope, "x", SymbolType::Variable)
      .expect("First symbol should be added");

    let duplicate = table.add_symbol(root_scope, "x", SymbolType::Variable);
    assert!(duplicate.is_err());
  }

  /// Compile source next to the fixtures directory, returning the generated JSON.
  fn compile_with_fixtures(input: &str) -> serde_json::Value {
    let mut compiler = compiler_with_fixtures(input);
    let output =
      crate::codegen::CWBlockScriptGenerator::new().generate(compiler.compile().unwrap());
    serde_json::from_str(&output).unwrap()
  }

  fn compiler_with_fixtures(input: &str) -> Compiler {
    let base_dir = concat!(env!("CARGO_MANIFEST_DIR"), "/src/compiler/fixtures").into();
    Compiler::new_with_base_dir(Parser.parse_program_from_str(input).unwrap(), base_dir)
  }

  fn import_error(input: &str) -> String {
    format!(
      "{:#}",
      compiler_with_fixtures(input).resolve_imports().unwrap_err()
    )
  }

  #[test]
  fn test_site_import_compiles_to_object_references() {
    let output = compile_with_fixtures(
      r#"
    import { title, docs_link, nested } site from "./site.json";
    function hide() {
      #8(#"Make", title, #"invisible");
      #8(#"Make", docs_link, #"invisible");
      #8(#"Make", nested, #"invisible");
    }"#,
    );

    let actions = &output[0]["content"][0]["actions"];
    for (index, globalid) in ["o\u{7}", "\u{e}W", "nE"].iter().enumerate() {
      assert_eq!(
        actions[index]["text"],
        serde_json::json!(["Make", { "value": globalid, "t": "object" }, "invisible"])
      );
    }
  }

  #[test]
  fn test_parameter_shadows_site_import() {
    let output = compile_with_fixtures(
      r#"
    import { title } site from "./site.json";
    function log(title) { #0(#"Log", title); }"#,
    );

    let argument = &output[0]["content"][0]["actions"][0]["text"][1];
    assert_eq!(argument["t"], "any");
    assert_eq!(argument["value"], "{l!title__s1}");
  }

  #[test]
  fn test_same_site_object_can_be_imported_twice() {
    let mut compiler = compiler_with_fixtures(
      r#"
    import { title } site from "./site.json";
    import { title } site from "./site.json";"#,
    );
    assert!(compiler.resolve_imports().is_ok());
  }

  #[test]
  fn test_site_import_errors() {
    let missing = import_error(r#"import { button } site from "./site.json";"#);
    assert!(
      missing.contains("No UI object with alias \"button\""),
      "{missing}"
    );

    let duplicate = import_error(r#"import { row } site from "./site.json";"#);
    assert!(
      duplicate.contains("Alias \"row\" is used by 2 UI objects"),
      "{duplicate}"
    );

    let empty = import_error(r#"import { } site from "./site.json";"#);
    assert!(
      empty.contains("must name at least one UI object"),
      "{empty}"
    );

    let no_file = import_error(r#"import { title } site from "./nope.json";"#);
    assert!(no_file.contains("Failed to read site"), "{no_file}");
  }

  #[test]
  fn test_undefined_names_are_reported() {
    let error = |input| format!("{:#}", compiler_with_fixtures(input).compile().unwrap_err());
    assert_eq!(
      error(r#"function f() { #0(#"Log", oops); }"#),
      "In function `f`: Undefined identifier `oops`"
    );
    assert_eq!(
      error("function f() { oops(); }"),
      "In function `f`: Undefined function `oops`"
    );
  }

  #[test]
  fn test_unsupported_syntax_is_an_error_not_a_panic() {
    for body in [
      "let x = a;",
      "f(-a);",
      "f(!a);",
      "f(f(a));",
      "f(a + a);",
      "f(#0);",
      "f(a)(a);",
      "a, a;",
    ] {
      let input = format!("function f(a) {{ {body} }}");
      assert!(compiler_with_fixtures(&input).compile().is_err(), "{body}");
    }
    assert!(
      compiler_with_fixtures("function f(a, a) { }")
        .compile()
        .is_err()
    );
    assert!(
      compiler_with_fixtures("function f(\"a\") { }")
        .compile()
        .is_err()
    );
  }

  #[test]
  fn test_named_call_passes_name_and_arguments() {
    let output = compile_with_fixtures(
      r#"
    #[export_as("LOG")]
    function log(a, b) { }
    function main(a) { LOG(a, "hi"); LOG(); }"#,
    );

    let actions = &output[0]["content"][1]["actions"];
    let call_with = |arguments: serde_json::Value| {
      serde_json::json!([
        "Run function",
        { "value": "LOG", "t": "string", "l": "function" },
        { "value": arguments, "t": "tuple" },
        "→",
        { "t": "string", "l": "variable?" }
      ])
    };
    assert_eq!(actions[0]["id"], "132");
    assert_eq!(
      actions[0]["text"],
      call_with(serde_json::json!([
        { "value": "{l!a}", "t": "string", "l": "any" },
        { "value": "hi", "t": "string", "l": "any" }
      ]))
    );
    assert_eq!(actions[1]["text"], call_with(serde_json::json!([])));
  }

  #[test]
  fn test_invalid_named_calls_are_errors() {
    for (call, expected) in [
      (
        "f(title);",
        "Passing UI objects to functions is not supported yet",
      ),
      (
        "a + title;",
        "Passing UI objects to functions is not supported yet",
      ),
      ("f(#\"text\");", "can only be used in block calls"),
      ("a();", "`a` is not a function"),
      ("title();", "`title` is not a function"),
    ] {
      let input =
        format!("import {{ title }} site from \"./site.json\"; function f(a) {{ {call} }}");
      let error = format!(
        "{:#}",
        compiler_with_fixtures(&input).compile().unwrap_err()
      );
      assert!(error.contains(expected), "{call}: {error}");
    }
  }

  #[test]
  fn test_bundled_libraries_compile() {
    for library in ["math", "primitive", "stdlib"] {
      let input = format!("import {{ }} from \"../../lib/{library}.lxs\";");
      compile_with_fixtures(&input);
    }
  }

  #[test]
  fn test_functions_have_the_fields_catweb_needs() {
    let output = compile_with_fixtures(
      r#"
    function f(a) { #0(#"Log", a); }
    function main() { f("hi"); }"#,
    );

    let cards = output[0]["content"].as_array().unwrap();
    assert_eq!(
      cards[0]["text"],
      serde_json::json!([
        "Define function",
        { "value": "f", "t": "string", "l": "function" }
      ])
    );
    assert_ne!(cards[0]["x"], cards[1]["x"]);
    for key in ["x", "y", "width"] {
      assert!(cards[0][key].is_string(), "{key}");
    }

    let mut ids = vec![&output[0]["globalid"]];
    for card in cards {
      ids.push(&card["globalid"]);
      ids.extend(
        card["actions"]
          .as_array()
          .unwrap()
          .iter()
          .map(|action| &action["globalid"]),
      );
    }
    let unique: std::collections::HashSet<_> = ids.iter().map(|id| id.as_str().unwrap()).collect();
    assert_eq!(unique.len(), 5);
    assert!(!unique.contains(""));
  }

  #[test]
  fn test_raw_block_slots_follow_the_schema() {
    let output = compile_with_fixtures(
      r#"
    function f(a) {
      #0(#"Log", a);
      #4(#"Redirect to", a);
      #8(#"Make", a, #"invisible");
      #12(#"Increase", "l!n", #"by", 1);
      #132(#"Run function", "f", a, #"→", "l!n");
      #99999(#"Unknown", a);
    }"#,
    );

    let actions = &output[0]["content"][0]["actions"];
    assert_eq!(
      actions[0]["text"][1],
      serde_json::json!({ "value": "{l!a}", "t": "any" })
    );
    assert_eq!(
      actions[1]["text"][1],
      serde_json::json!({ "value": "{l!a}", "t": "string", "href": "true" })
    );
    assert_eq!(
      actions[2]["text"][1],
      serde_json::json!({ "value": "{l!a}", "t": "object" })
    );
    assert_eq!(
      actions[3]["text"][1],
      serde_json::json!({ "value": "l!n", "t": "string", "l": "variable" })
    );
    assert_eq!(
      actions[3]["text"][3],
      serde_json::json!({ "value": "1", "t": "number" })
    );
    assert_eq!(
      actions[4]["text"][2],
      serde_json::json!({
        "value": [{ "value": "{l!a}", "t": "string", "l": "any" }], "t": "tuple"
      })
    );
    assert_eq!(
      actions[5]["text"][1],
      serde_json::json!({ "value": "{l!a}", "t": "string" })
    );
  }

  /// Names of the compiled functions, each with the names of the functions it calls.
  fn call_graph(input: &str) -> Vec<(String, Vec<String>)> {
    let name = |block: &serde_json::Value| block["text"][1]["value"].as_str().unwrap().to_string();
    compile_with_fixtures(input)[0]["content"]
      .as_array()
      .unwrap()
      .iter()
      .map(|card| {
        let calls = card["actions"]
          .as_array()
          .unwrap()
          .iter()
          .filter(|action| action["id"] == "132");
        (name(card), calls.map(name).collect())
      })
      .collect()
  }

  fn graph(expected: &[(&str, &[&str])]) -> Vec<(String, Vec<String>)> {
    expected
      .iter()
      .map(|(name, calls)| {
        (
          name.to_string(),
          calls.iter().map(|call| call.to_string()).collect(),
        )
      })
      .collect()
  }

  #[test]
  fn test_same_module_can_be_imported_twice() {
    assert_eq!(
      call_graph(
        r#"
      import { one } from "./modules/a.lxs";
      import { two } from "./modules/a.lxs";
      import { one } from "./modules/a.lxs";
      function main() { two(); }"#
      ),
      graph(&[("one", &[]), ("two", &[]), ("main", &["two"])])
    );
  }

  #[test]
  fn test_imported_functions_bring_their_helpers() {
    // `unused` in a.lxs is left out
    assert_eq!(
      call_graph(
        r#"
      import { with_helper } from "./modules/a.lxs";
      function main() { with_helper("hi"); }"#
      ),
      graph(&[
        ("with_helper", &["helper"]),
        ("helper", &["one"]),
        ("one", &[]),
        ("main", &["with_helper"])
      ])
    );
  }

  #[test]
  fn test_helpers_with_the_same_name_stay_apart() {
    let functions = call_graph(
      r#"
    import { with_helper } from "./modules/a.lxs";
    import { other } from "./modules/b.lxs";
    function helper(x) { }
    function main() { helper("hi"); }"#,
    );

    let calls = |name: &str| {
      functions
        .iter()
        .find(|function| function.0 == name)
        .unwrap()
        .1
        .clone()
    };
    let from_a = calls("with_helper").remove(0);
    let from_b = calls("other").remove(0);
    assert_eq!(calls("main"), ["helper"]);
    assert_eq!(calls("helper"), [""; 0]);
    assert_eq!(calls(&from_a), ["one"]);
    assert_eq!(calls(&from_b), ["ADD"]);

    let names: std::collections::HashSet<_> =
      functions.iter().map(|function| &function.0).collect();
    assert_eq!(names.len(), functions.len());
  }

  #[test]
  fn test_helpers_are_private_to_their_module() {
    for input in [
      "import { with_helper } from \"./modules/a.lxs\"; function main() { helper(\"hi\"); }",
      "import { sees_main } from \"./modules/b.lxs\"; function main() { }",
    ] {
      let error = format!("{:#}", compiler_with_fixtures(input).compile().unwrap_err());
      assert!(error.contains("Undefined function"), "{error}");
    }
  }

  #[test]
  fn test_modules_can_import_each_other() {
    assert_eq!(
      call_graph(r#"import { ping } from "./modules/ping.lxs";"#),
      graph(&[("ping", &["pong"]), ("pong", &["ping"])])
    );
  }

  #[test]
  fn test_operators_use_the_imported_function() {
    let functions = call_graph(
      r#"
    import { other } from "./modules/b.lxs";
    function ADD(a, b) { }
    function main(a) { a + a; }"#,
    );
    let calls = |name: &str| {
      functions
        .iter()
        .find(|function| function.0 == name)
        .unwrap()
        .1
        .clone()
    };
    assert_eq!(calls("main"), ["ADD"]);
    let renamed = calls("helper").remove(0);
    assert_ne!(renamed, "ADD");
    calls(&renamed);
  }

  #[test]
  fn test_module_import_errors() {
    let missing = import_error(r#"import { one, nope } from "./modules/a.lxs";"#);
    assert_eq!(missing, "Missing imports: nope");

    let conflict = import_error(r#"import { one } from "./modules/a.lxs"; function one() { }"#);
    assert!(conflict.contains("Failed to import `one`"), "{conflict}");
  }

  #[test]
  fn test_functions_run_by_name_are_kept() {
    assert_eq!(
      call_graph(
        r#"
      import { passes_name } from "./modules/runs.lxs";
      import { shadowed } from "./modules/runs.lxs";"#
      ),
      graph(&[
        ("passes_name", &["run"]),
        ("shadowed", &["two"]),
        ("two", &[]),
        ("run", &["{l!name}"])
      ])
    );
  }

  #[test]
  fn test_functions_run_by_name_follow_renames() {
    let output = compile_with_fixtures(
      r#"
    import { runs, sets_entry } from "./modules/runs.lxs";
    function one() { }"#,
    );
    let cards = output[0]["content"].as_array().unwrap();
    let named = |name: &str| {
      cards
        .iter()
        .find(|card| card["text"][1]["value"] == name)
        .unwrap()
    };

    let renamed = named("runs")["actions"][0]["text"][1]["value"]
      .as_str()
      .unwrap();
    assert_ne!(renamed, "one");
    named(renamed);
    assert_eq!(
      named("sets_entry")["actions"][0]["text"][5]["value"],
      renamed
    );
  }

  #[test]
  fn test_renamed_function_in_other_text_is_an_error() {
    let error = |input| format!("{:#}", compiler_with_fixtures(input).compile().unwrap_err());
    let passed = error(r#"import { passes_name } from "./modules/runs.lxs"; function two() { }"#);
    assert!(
      passed.contains("\"two\" may refer to the function `two`"),
      "{passed}"
    );
  }

  #[test]
  fn test_unused_functions_do_not_take_names() {
    // runs.lxs uses `two` of a.lxs, spare.lxs has an unused one
    let functions = call_graph(
      r#"
    import { spare } from "./modules/spare.lxs";
    import { passes_name } from "./modules/runs.lxs";"#,
    );
    let names: Vec<_> = functions
      .iter()
      .map(|function| function.0.as_str())
      .collect();
    assert_eq!(names, ["spare", "passes_name", "two", "run"]);
  }

  #[test]
  fn test_site_objects_are_private_to_their_module() {
    let input = r#"
    import { hides_title } from "./modules/uses_site.lxs";
    function main() { #8(#"Make", title, #"invisible"); }"#;
    let error = format!("{:#}", compiler_with_fixtures(input).compile().unwrap_err());
    assert!(error.contains("Undefined identifier `title`"), "{error}");
  }

  #[test]
  fn test_module_can_import_the_compiled_file() {
    let path = concat!(
      env!("CARGO_MANIFEST_DIR"),
      "/src/compiler/fixtures/modules/ping.lxs"
    );
    let program = Parser
      .parse_program_from_str(&std::fs::read_to_string(path).unwrap())
      .unwrap();
    let compiled = Compiler::new_for_file(program, path.as_ref())
      .compile()
      .unwrap();
    let output = crate::codegen::CWBlockScriptGenerator::new().generate(compiled);
    let output: serde_json::Value = serde_json::from_str(&output).unwrap();
    assert_eq!(output[0]["content"].as_array().unwrap().len(), 2);
  }

  #[test]
  fn test_invalid_function_references_are_errors() {
    for (body, expected) in [
      ("a + a;", "needs `ADD` from math.lxs"),
      ("#0(#\"Log\", f);", "Function `f` can't be used as a value"),
    ] {
      let input = format!("function f(a) {{ {body} }}");
      let error = format!(
        "{:#}",
        compiler_with_fixtures(&input).compile().unwrap_err()
      );
      assert!(error.contains(expected), "{body}: {error}");
    }
  }

  #[test]
  fn test_on_block_compiles_to_an_event_card() {
    let output = compile_with_fixtures(
      r#"
    on loaded { main(); }
    function main() { }
    on loaded { #0(#"Log", "hi"); }"#,
    );

    let cards = output[0]["content"].as_array().unwrap();
    assert_eq!(cards.len(), 3);
    assert_eq!(cards[1]["id"], "0");
    assert_eq!(
      cards[1]["text"],
      serde_json::json!(["When website loaded..."])
    );
    assert_eq!(cards[1]["actions"][0]["text"][1]["value"], "main");
    assert_eq!(cards[2]["id"], "0");
    assert_eq!(cards[2]["actions"][0]["text"][1]["value"], "hi");
    for key in ["globalid", "x", "y", "width"] {
      assert!(cards[1][key].is_string(), "{key}");
      assert!(cards[1].get("variable_overrides").is_none());
    }
    assert_ne!(cards[1]["x"], cards[2]["x"]);
  }

  /// Compile `on` blocks, returning the event cards.
  fn event_cards(input: &str) -> Vec<serde_json::Value> {
    let input = format!("import {{ title }} site from \"./site.json\"; {input}");
    compile_with_fixtures(&input)[0]["content"]
      .as_array()
      .unwrap()
      .iter()
      .filter(|card| card["id"] != "6")
      .cloned()
      .collect()
  }

  #[test]
  fn test_events_with_targets_refer_to_the_ui_object() {
    let button = serde_json::json!({ "value": "o\u{7}", "t": "object", "l": "button" });
    let object = serde_json::json!({ "value": "o\u{7}", "t": "object" });
    for (event, id, text) in [
      (
        "pressed",
        "1",
        serde_json::json!(["When", button, "pressed..."]),
      ),
      (
        "rightClicked",
        "13",
        serde_json::json!(["When", button, "right clicked..."]),
      ),
      (
        "mouseEntered",
        "3",
        serde_json::json!(["When mouse enters", object, "..."]),
      ),
      (
        "mouseLeft",
        "5",
        serde_json::json!(["When mouse leaves", object, "..."]),
      ),
      (
        "mouseDown",
        "11",
        serde_json::json!(["When mouse down on", button, "..."]),
      ),
      (
        "mouseUp",
        "12",
        serde_json::json!(["When mouse up on", button, "..."]),
      ),
      (
        "changed",
        "10",
        serde_json::json!(["When", object, "changed..."]),
      ),
      (
        "submitted",
        "8",
        serde_json::json!(["When", { "value": "o\u{7}", "t": "object", "l": "input" }, "submitted..."]),
      ),
      (
        "bought",
        "7",
        serde_json::json!(["When", { "value": "o\u{7}", "t": "object", "l": "avataritem" }, "bought..."]),
      ),
    ] {
      let cards = event_cards(&format!("on title.{event} {{ }}"));
      assert_eq!(cards[0]["id"], id, "{event}");
      assert_eq!(cards[0]["text"], text, "{event}");
    }
  }

  #[test]
  fn test_key_events() {
    let cards = event_cards("on key(\"E\").pressed { } on key.pressed { }");
    assert_eq!(cards[0]["id"], "2");
    assert_eq!(
      cards[0]["text"],
      serde_json::json!(["When", { "value": "E", "t": "key" }, "pressed..."])
    );
    assert_eq!(cards[1]["id"], "16");
    assert_eq!(
      cards[1]["text"],
      serde_json::json!(["When any key pressed..."])
    );
  }

  #[test]
  fn test_event_parameters_map_to_the_names_catweb_uses() {
    for (event, parameters, id, expected) in [
      (
        "message",
        "a, b, c",
        "9",
        "messageContent messageSenderId messageSenderName",
      ),
      (
        "crossSiteMessage",
        "a, b, c, d",
        "14",
        "sourceDomain messageContent messageSenderId messageSenderName",
      ),
      (
        "donation",
        "a, b, c",
        "15",
        "identifier robuxAmount purchasedNow",
      ),
      ("key.pressed", "a", "16", "key"),
    ] {
      let cards = event_cards(&format!("on {event}({parameters}) {{ #0({parameters}); }}"));
      assert_eq!(cards[0]["id"], id);
      let values: Vec<_> = cards[0]["actions"][0]["text"]
        .as_array()
        .unwrap()
        .iter()
        .map(|argument| argument["value"].as_str().unwrap().to_string())
        .collect();
      let expected: Vec<_> = expected
        .split(' ')
        .map(|name| format!("{{l!{name}}}"))
        .collect();
      assert_eq!(values, expected, "{event}");
    }
  }

  #[test]
  fn test_event_parameters_can_be_skipped_or_left_out() {
    let cards = event_cards(
      r#"
    function show(text) { }
    on message(_, _, name) { show(name); }
    on message(_, title) { show(title); }
    on message() { }"#,
    );
    let argument = |card: usize| &cards[card]["actions"][0]["text"][2]["value"][0]["value"];
    assert_eq!(argument(0), "{l!messageSenderName}");
    assert_eq!(argument(1), "{l!messageSenderId}");
  }

  /// Compile code that should fail, returning the error.
  fn event_error(input: &str) -> String {
    let input = format!("import {{ title }} site from \"./site.json\";\n{input}");
    format!(
      "{:#}",
      compiler_with_fixtures(&input).compile().unwrap_err()
    )
  }

  #[test]
  fn test_event_parameters_stay_in_their_block() {
    for input in [
      "on message(content) { } on loaded { #0(content); }",
      "on message(content) { } function f() { #0(content); }",
      "on message(content) { f(); } function f() { #0(content); }",
      "on message(content) { #0(messageContent); }",
    ] {
      let error = event_error(input);
      assert!(error.contains("Undefined identifier"), "{input}: {error}");
    }
    assert!(event_error("on message(_) { #0(_); }").contains("Undefined identifier `_`"));
  }

  #[test]
  fn test_invalid_event_parameters_are_errors() {
    for (input, expected) in [
      (
        "on message(a, b, c, d) { }",
        "In `on message` at 2:1: Too many event parameters: found 4, but the event only provides `content`, `senderId`, `senderName`",
      ),
      (
        "on key(\"E\").pressed(name) { }",
        "In `on key(\"E\").pressed` at 2:1: Too many event parameters: found 1, but the event doesn't provide any values",
      ),
      ("on loaded(_) { }", "the event doesn't provide any values"),
      (
        "on message(a, _, a) { }",
        "In `on message` at 2:1: Duplicate event parameter `a`",
      ),
    ] {
      let error = event_error(input);
      assert!(error.contains(expected), "{input}: {error}");
    }
  }

  #[test]
  fn test_invalid_events_are_errors() {
    for (input, expected) in [
      (
        "on started { }",
        "In `on started` at 2:1: Unknown event `started`, expected `loaded`, `message`, `crossSiteMessage` or `donation`",
      ),
      (
        "on title.clicked { }",
        "Unknown event `clicked`, expected `pressed`, `rightClicked`",
      ),
      (
        "on key.changed { }",
        "Unknown event `changed`, expected `pressed`",
      ),
      (
        "on key(\"E\").released { }",
        "Unknown event `released`, expected `pressed`",
      ),
      (
        "on pressed { }",
        "`pressed` needs a target, like `on TestButton.pressed`",
      ),
      (
        "on title.loaded { }",
        "`loaded` doesn't have a target, use `on loaded`",
      ),
      ("on key.message { }", "`message` doesn't have a target"),
      ("on button.pressed { }", "Undefined UI object `button`"),
      (
        "function f() { } on f.pressed { }",
        "`f` is not a UI object",
      ),
    ] {
      let error = event_error(input);
      assert!(error.contains(expected), "{input}: {error}");
    }
  }

  #[test]
  fn test_ui_object_cannot_be_called_key() {
    let error = import_error("import { key } site from \"./site.json\";");
    assert!(error.contains("Rename the UI object in CatWeb"), "{error}");
  }

  #[test]
  fn test_handlers_from_imported_files_come_first_and_once() {
    let path = concat!(
      env!("CARGO_MANIFEST_DIR"),
      "/src/compiler/fixtures/handlers/main.lxs"
    );
    let program = Parser
      .parse_program_from_str(&std::fs::read_to_string(path).unwrap())
      .unwrap();
    let compiled = Compiler::new_for_file(program, path.as_ref())
      .compile()
      .unwrap();
    let output = crate::codegen::CWBlockScriptGenerator::new().generate(compiled);
    let output: serde_json::Value = serde_json::from_str(&output).unwrap();
    let cards = output[0]["content"].as_array().unwrap();

    let texts: Vec<_> = cards
      .iter()
      .filter(|card| card["id"] != "6")
      .map(|card| {
        let action = &card["actions"][0];
        // Either a "Log" block or a call to `log`
        action["text"][2]["value"][0]["value"]
          .as_str()
          .or(action["text"][1]["value"].as_str())
          .unwrap()
      })
      .collect();
    assert_eq!(
      texts,
      ["second", "first 1", "first 2", "imports_main", "main"]
    );

    // Each file's handlers call its own private `log`
    let functions: Vec<_> = cards
      .iter()
      .filter(|card| card["id"] == "6")
      .map(|card| &card["text"][1]["value"])
      .collect();
    let called: std::collections::HashSet<_> = cards
      .iter()
      .filter(|card| card["id"] != "6")
      .map(|card| &card["actions"][0])
      .filter(|action| action["id"] == "132")
      .map(|action| &action["text"][1]["value"])
      .collect();
    assert_eq!(called.len(), 3);
    assert!(called.iter().all(|name| functions.contains(name)));
  }

  /// Compile code, returning its warnings.
  fn warnings(input: &str) -> Vec<String> {
    let mut compiler = compiler_with_fixtures(input);
    compiler.compile().unwrap();
    compiler
      .warnings()
      .iter()
      .map(ToString::to_string)
      .collect()
  }

  #[test]
  fn test_unknown_key_names_give_warnings() {
    for (key, suggestion) in [
      ("1", Some("One")),
      ("0", Some("Zero")),
      ("e", Some("E")),
      ("leftshift", Some("LeftShift")),
      (" ", Some("Space")),
      ("Enter", Some("Return")),
      ("esc", Some("Escape")),
      ("/", Some("Slash")),
      ("Foo", None),
      ("ButtonA", None),
      ("World96", None),
      ("", None),
    ] {
      let expected = match suggestion {
        Some(name) => format!("1:8: Unknown key name \"{key}\", did you mean \"{name}\"?"),
        None => {
          format!("1:8: Unknown key name \"{key}\". Keys are named like in Roblox's `KeyCode`")
        }
      };
      assert_eq!(
        warnings(&format!("on key(\"{key}\").pressed {{ }}")),
        [expected]
      );
    }
  }

  #[test]
  fn test_known_key_names_give_no_warnings() {
    for key in [
      "A",
      "Z",
      "Zero",
      "Nine",
      "Space",
      "Return",
      "LeftShift",
      "F1",
      "F15",
      "KeypadEnter",
      "Up",
      "PageDown",
      "BackSlash",
      "World0",
      "World95",
      "Undo",
    ] {
      let input = format!("on key(\"{key}\").pressed {{ }}");
      assert_eq!(warnings(&input), [""; 0], "{key}");
    }
  }

  #[test]
  fn test_warnings_say_which_file_they_are_about() {
    let warnings = warnings("import { } from \"./handlers/typo.lxs\";");
    assert_eq!(warnings.len(), 1);
    assert!(
      warnings[0].contains("handlers/typo.lxs:1:8: Unknown key name \"Foo\""),
      "{warnings:?}"
    );
  }
}
