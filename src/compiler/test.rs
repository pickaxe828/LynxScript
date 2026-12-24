#[cfg(test)]

mod compiler_tests {
  use insta::assert_debug_snapshot;
  use crate::{parser::Parser, compiler::Compiler, compiler::symbol_table};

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
    let output = crate::codegen::CWBlockScriptGenerator::new().generate(compiler.compile().unwrap());
    serde_json::from_str(&output).unwrap()
  }

  fn compiler_with_fixtures(input: &str) -> Compiler {
    let base_dir = concat!(env!("CARGO_MANIFEST_DIR"), "/src/compiler/fixtures").into();
    Compiler::new_with_base_dir(Parser.parse_program_from_str(input).unwrap(), base_dir)
  }

  fn import_error(input: &str) -> String {
    format!("{:#}", compiler_with_fixtures(input).resolve_imports().unwrap_err())
  }

  #[test]
  fn test_site_import_compiles_to_object_references() {
    let output = compile_with_fixtures(r#"
    import { title, docs_link, nested } site from "./site.json";
    function hide() {
      #8(#"Make", title, #"invisible");
      #8(#"Make", docs_link, #"invisible");
      #8(#"Make", nested, #"invisible");
    }"#);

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
    let output = compile_with_fixtures(r#"
    import { title } site from "./site.json";
    function log(title) { #0(#"Log", title); }"#);

    let argument = &output[0]["content"][0]["actions"][0]["text"][1];
    assert_eq!(argument["t"], "any");
    assert_eq!(argument["value"], "{l!title__s1}");
  }

  #[test]
  fn test_same_site_object_can_be_imported_twice() {
    let mut compiler = compiler_with_fixtures(r#"
    import { title } site from "./site.json";
    import { title } site from "./site.json";"#);
    assert!(compiler.resolve_imports().is_ok());
  }

  #[test]
  fn test_site_import_errors() {
    let missing = import_error(r#"import { button } site from "./site.json";"#);
    assert!(missing.contains("No UI object with alias \"button\""), "{missing}");

    let duplicate = import_error(r#"import { row } site from "./site.json";"#);
    assert!(duplicate.contains("Alias \"row\" is used by 2 UI objects"), "{duplicate}");

    let empty = import_error(r#"import { } site from "./site.json";"#);
    assert!(empty.contains("must name at least one UI object"), "{empty}");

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
    assert_eq!(error("function f() { oops(); }"), "In function `f`: Undefined function `oops`");
  }

  #[test]
  fn test_unsupported_syntax_is_an_error_not_a_panic() {
    for body in ["let x = a;", "f(-a);", "f(!a);", "f(f(a));", "f(a + a);", "f(#0);", "f(a)(a);", "a, a;"] {
      let input = format!("function f(a) {{ {body} }}");
      assert!(compiler_with_fixtures(&input).compile().is_err(), "{body}");
    }
    assert!(compiler_with_fixtures("function f(a, a) { }").compile().is_err());
    assert!(compiler_with_fixtures("function f(\"a\") { }").compile().is_err());
  }

  #[test]
  fn test_named_call_passes_name_and_arguments() {
    let output = compile_with_fixtures(r#"
    #[export_as("LOG")]
    function log(a, b) { }
    function main(a) { LOG(a, "hi"); LOG(); }"#);

    let actions = &output[0]["content"][1]["actions"];
    let call_with = |arguments: serde_json::Value| serde_json::json!([
      "Run function",
      { "value": "LOG", "t": "string", "l": "function" },
      { "value": arguments, "t": "tuple" },
      "→",
      { "t": "string", "l": "variable?" }
    ]);
    assert_eq!(actions[0]["id"], "132");
    assert_eq!(actions[0]["text"], call_with(serde_json::json!([
      { "value": "{l!a}", "t": "string", "l": "any" },
      { "value": "hi", "t": "string", "l": "any" }
    ])));
    assert_eq!(actions[1]["text"], call_with(serde_json::json!([])));
  }

  #[test]
  fn test_invalid_named_calls_are_errors() {
    for (call, expected) in [
      ("f(title);", "Passing UI objects to functions is not supported yet"),
      ("a + title;", "Passing UI objects to functions is not supported yet"),
      ("f(#\"text\");", "can only be used in block calls"),
      ("a();", "`a` is not a function"),
      ("title();", "`title` is not a function"),
    ] {
      let input = format!("import {{ title }} site from \"./site.json\"; function f(a) {{ {call} }}");
      let error = format!("{:#}", compiler_with_fixtures(&input).compile().unwrap_err());
      assert!(error.contains(expected), "{call}: {error}");
    }
  }

  #[test]
  fn test_math_and_primitive_libraries_compile() {
    for library in ["math", "primitive"] {
      let input = format!("import {{ }} from \"../../lib/{library}.lxs\";");
      compile_with_fixtures(&input);
    }
  }

  #[test]
  fn test_functions_have_the_fields_catweb_needs() {
    let output = compile_with_fixtures(r#"
    function f(a) { #0(#"Log", a); }
    function main() { f("hi"); }"#);

    let cards = output[0]["content"].as_array().unwrap();
    assert_eq!(cards[0]["text"], serde_json::json!([
      "Define function",
      { "value": "f", "t": "string", "l": "function" }
    ]));
    assert_ne!(cards[0]["x"], cards[1]["x"]);
    for key in ["x", "y", "width"] {
      assert!(cards[0][key].is_string(), "{key}");
    }

    let mut ids = vec![&output[0]["globalid"]];
    for card in cards {
      ids.push(&card["globalid"]);
      ids.extend(card["actions"].as_array().unwrap().iter().map(|action| &action["globalid"]));
    }
    let unique: std::collections::HashSet<_> = ids.iter().map(|id| id.as_str().unwrap()).collect();
    assert_eq!(unique.len(), 5);
    assert!(!unique.contains(""));
  }

  #[test]
  fn test_raw_block_slots_follow_the_schema() {
    let output = compile_with_fixtures(r#"
    function f(a) {
      #0(#"Log", a);
      #4(#"Redirect to", a);
      #8(#"Make", a, #"invisible");
      #12(#"Increase", "l!n", #"by", 1);
      #132(#"Run function", "f", a, #"→", "l!n");
      #99999(#"Unknown", a);
    }"#);

    let actions = &output[0]["content"][0]["actions"];
    assert_eq!(actions[0]["text"][1], serde_json::json!({ "value": "{l!a}", "t": "any" }));
    assert_eq!(actions[1]["text"][1], serde_json::json!({ "value": "{l!a}", "t": "string", "href": "true" }));
    assert_eq!(actions[2]["text"][1], serde_json::json!({ "value": "{l!a}", "t": "object" }));
    assert_eq!(actions[3]["text"][1], serde_json::json!({ "value": "l!n", "t": "string", "l": "variable" }));
    assert_eq!(actions[3]["text"][3], serde_json::json!({ "value": "1", "t": "number" }));
    assert_eq!(actions[4]["text"][2], serde_json::json!({
      "value": [{ "value": "{l!a}", "t": "string", "l": "any" }], "t": "tuple"
    }));
    assert_eq!(actions[5]["text"][1], serde_json::json!({ "value": "{l!a}", "t": "string" }));
  }
}
