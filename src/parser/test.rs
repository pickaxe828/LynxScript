#[cfg(test)]

mod parser_tests {
  use crate::parser::Parser;
  use insta::assert_debug_snapshot;

  #[test]
  fn test_simple_function_parsing() {
    let input = r#"
    import { add } from "./src/lib/math.lxs";

    #[export_as("c")]
    function add(a, b) {
      #0(#"", "Hello, World!");
    }"#;

    let syntax_tree = Parser.parse_program_from_str(input).unwrap();

    assert_debug_snapshot!(syntax_tree);
  }

  #[test]
  fn test_unknown_attribute_is_an_error() {
    let error = Parser
      .parse_program_from_str("\n#[exprt_as(\"x\")]\nfunction f() { }")
      .unwrap_err();
    assert_eq!(error.to_string(), "Unknown attribute `exprt_as` at 2:1");
  }

  #[test]
  fn test_keywords_cannot_be_names() {
    for keyword in ["import", "function", "let", "true", "false"] {
      for input in [
        format!("function {keyword}() {{ }}"),
        format!("function f() {{ let {keyword} = 1; }}"),
        format!("import {{ {keyword} }} from \"./a.lxs\";"),
      ] {
        assert!(Parser.parse_program_from_str(&input).is_err(), "{input}");
      }
    }
  }

  #[test]
  fn test_names_can_contain_keywords() {
    for name in [
      "letter",
      "trueish",
      "false_",
      "functions",
      "important",
      "site",
      "from",
    ] {
      let input = format!("function {name}({name}) {{ #0({name}); }}");
      assert!(Parser.parse_program_from_str(&input).is_ok(), "{input}");
    }
  }

  #[test]
  fn test_empty_parentheses_are_an_error() {
    assert!(
      Parser
        .parse_program_from_str("function f() { f(()); }")
        .is_err()
    );
  }
}
