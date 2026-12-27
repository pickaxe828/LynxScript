#[cfg(test)]
mod parser_tests {
  use crate::parser::{Expression, Item, Literal, Parser, Statement};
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
    for keyword in ["import", "function", "let", "on", "true", "false"] {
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
      "one",
      "on_",
      "key",
      "loaded",
      "pressed",
      "message",
    ] {
      let input = format!("function {name}({name}) {{ #0({name}); }}");
      assert!(Parser.parse_program_from_str(&input).is_ok(), "{input}");
    }
  }

  #[test]
  fn test_statement_can_start_with_a_name_containing_let() {
    let program = Parser
      .parse_program_from_str("function f() { letter = 1; }")
      .unwrap();
    let Item::FunctionDeclaration(function) = &program.main_block[0] else {
      panic!("Expected a function declaration");
    };
    assert_eq!(
      function.body,
      [Statement::Assignment {
        lhs: Expression::Identifier("letter".to_string()),
        rhs: Expression::Literal(Literal::Integer("1".to_string())),
      }]
    );
  }

  #[test]
  fn test_keywords_must_end_before_the_next_word() {
    for input in [
      "functionfoo() { }",
      "function1() { }",
      "function_() { }",
      "importa { a } from \"./a.lxs\";",
      "import { a } sitefrom \"./site.json\";",
      "import { a } site_ from \"./site.json\";",
      "import { a } froms \"./a.lxs\";",
      "onloaded { }",
    ] {
      assert!(Parser.parse_program_from_str(input).is_err(), "{input}");
    }
  }

  #[test]
  fn test_keywords_can_be_followed_by_symbols_or_whitespace() {
    for (input, is_site) in [
      ("import {a}from\"./a.lxs\";", false),
      ("import{a}from\"./a.lxs\";", false),
      ("import { a }site from\"./a.lxs\";", true),
      ("import { site, from } site\nfrom \"./a.lxs\";", true),
    ] {
      let program = Parser.parse_program_from_str(input).unwrap();
      assert_eq!(program.import_statements[0].path, "./a.lxs", "{input}");
      assert_eq!(program.import_statements[0].is_site, is_site, "{input}");
    }
    for input in [
      "function\tf() { let\n  x = 1; }",
      "on\nloaded{}on// comment\nkey ( \"E\" ) . pressed{}",
      "on loaded.pressed { } on message(key, loaded,) { }",
      "function// comment\nf() { let// comment\nx = 1; }",
    ] {
      assert!(Parser.parse_program_from_str(input).is_ok(), "{input}");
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

  #[test]
  fn test_invalid_on_blocks_are_errors() {
    for (input, expected) in [
      (
        "\n#[export_as(\"x\")]\non loaded { }",
        "Attributes can't be used on `on` blocks, found one at 2:1",
      ),
      ("#[inline] on loaded { }", "found one at 1:1"),
      ("on key { }", "`key` needs an event at 1:4"),
      ("on key(\"E\") { }", "`key` needs an event at 1:4"),
      (
        "on title(\"E\").pressed { }",
        "`title` can't be followed by a string at 1:4",
      ),
    ] {
      let error = Parser
        .parse_program_from_str(input)
        .unwrap_err()
        .to_string();
      assert!(error.contains(expected), "{input}: {error}");
    }
    for input in [
      "on { }",
      "on loaded;",
      "on message(\"a\") { }",
      "on message(a.b) { }",
      "on message(let) { }",
      "function f() { on loaded { } }",
      "function f() { title.pressed += f; }",
    ] {
      assert!(Parser.parse_program_from_str(input).is_err(), "{input}");
    }
  }
}
