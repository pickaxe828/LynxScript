#[cfg(test)]
mod parser_tests {
  use crate::parser::{EventTarget, ExpressionKind, Item, Literal, Parser, Statement};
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
    assert_eq!(error.to_string(), "2:1: Unknown attribute `exprt_as`");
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
    let [Statement::Assignment { lhs, rhs }] = function.body.as_slice() else {
      panic!("Expected an assignment");
    };
    assert_eq!(lhs.value, ExpressionKind::Identifier("letter".to_string()));
    assert_eq!(
      rhs.value,
      ExpressionKind::Literal(Literal::Integer("1".to_string()))
    );
  }

  #[test]
  fn test_assignments_keep_their_sides_apart() {
    for (input, expected) in [
      ("let a = b;", ["a", "b"]),
      ("a = b;", ["a", "b"]),
      ("a.b = c(d, 1);", ["a.b", "c(d, 1)"]),
      ("let a = b + c;", ["a", "b + c"]),
    ] {
      let input = format!("function f() {{ {input} }}");
      let program = Parser.parse_program_from_str(&input).unwrap();
      let Item::FunctionDeclaration(function) = &program.main_block[0] else {
        panic!("Expected a function declaration");
      };
      let [Statement::Assignment { lhs, rhs }] = function.body.as_slice() else {
        panic!("Expected an assignment");
      };
      let sides = [lhs, rhs].map(|side| &input[side.span.start.offset..side.span.end.offset]);
      assert_eq!(sides, expected, "{input}");
    }
  }

  #[test]
  fn test_events_keep_their_target_and_name_apart() {
    for (event, expected_target, expected_name) in [
      ("loaded", None, "loaded"),
      ("button.pressed", Some("object button"), "pressed"),
      ("key(\"E\").pressed", Some("key E"), "pressed"),
      ("key.pressed", Some("any key"), "pressed"),
    ] {
      let input = format!("on {event} {{ }}");
      let program = Parser.parse_program_from_str(&input).unwrap();
      let Item::EventHandler(handler) = &program.main_block[0] else {
        panic!("Expected an `on` block");
      };
      let target = handler.event.target.as_ref().map(|target| match target {
        EventTarget::UIObject(name) => format!("object {}", name.value),
        EventTarget::Key(name) => format!("key {}", name.value),
        EventTarget::AnyKey => "any key".to_string(),
      });
      assert_eq!(target.as_deref(), expected_target, "{input}");
      let name = &handler.event.name;
      assert_eq!(name.value, expected_name, "{input}");
      assert_eq!(
        &input[name.span.start.offset..name.span.end.offset],
        expected_name,
        "{input}"
      );
    }
  }

  #[test]
  fn test_keywords_must_end_before_the_next_word() {
    for input in [
      "functionfoo() { }",
      "function1() { }",
      "function_() { }",
      "importa { a } from \"./a.lxs\";",
      "importsite { a } from \"./site.json\";",
      "import site_ { a } from \"./site.json\";",
      "import { a } site from \"./site.json\";",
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
      ("import site{a}from\"./a.lxs\";", true),
      ("import site\n{ site, from } from \"./a.lxs\";", true),
    ] {
      let program = Parser.parse_program_from_str(input).unwrap();
      assert_eq!(
        program.import_statements[0].path.value, "./a.lxs",
        "{input}"
      );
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
        "2:1: Attributes can't be used on `on` blocks",
      ),
      ("#[inline] on loaded { }", "1:1: Attributes can't"),
      ("on key { }", "1:4: `key` needs an event"),
      ("on key(\"E\") { }", "1:4: `key` needs an event"),
      (
        "on title(\"E\").pressed { }",
        "1:4: `title` can't be followed by a string",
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

  /// The place, the marked text and the message of every syntax error.
  fn errors(input: &str) -> Vec<String> {
    let parsed = Parser.parse_with_recovery(input);
    parsed
      .errors
      .iter()
      .map(|error| {
        let marked = &input[error.span.start.offset..error.span.end.offset];
        format!("{} [{marked}] {}", error.span.start, error.message)
      })
      .collect()
  }

  /// Names of the functions and events that are in the syntax tree, with the number of statements.
  fn outline(input: &str) -> Vec<String> {
    let parsed = Parser.parse_with_recovery(input);
    parsed
      .program
      .main_block
      .iter()
      .map(|item| match item {
        Item::Attribute(_) => "attribute".to_string(),
        Item::FunctionDeclaration(function) => {
          format!("{} {}", function.name.value, function.body.len())
        }
        Item::EventHandler(handler) => format!("on {} {}", handler.event, handler.body.len()),
      })
      .collect()
  }

  #[test]
  fn test_several_syntax_errors_are_reported() {
    let input = r#"import { a } from "./a.lxs"
function f(x) {
  a();
  a(;
  a("ä" "b");
  a()
  a();
}

on message(one, two) {
  let = 1;
  a(two);
}
"#;
    assert_eq!(
      errors(input),
      [
        "1:19 [\"./a.lxs\"] Expected `;` after this",
        "4:5 [;] Unexpected `;`, expected an expression",
        "5:9 [\"b\"] Unexpected string, expected `)`",
        "6:5 [)] Expected `;` after this",
        "11:7 [=] Unexpected `=`, expected a name",
      ]
    );
    assert_eq!(outline(input), ["f 3", "on message 1"]);
  }

  #[test]
  fn test_an_error_does_not_cause_others() {
    for (input, expected, items) in [
      // Unclosed strings
      (
        "function f() {\n  a(\"b);\n  a(\"c\", \"d\");\n}\non loaded { a(\"}\"); }",
        "2:5 [\"b);] This string is never closed",
        ["f 1", "on loaded 1"],
      ),
      // Braces, semicolons and keywords that are in strings or comments
      (
        "function f() {\n  a(\"}; function\";\n  a(\"\nfunction g() {\n\");\n // } \"\n}\non loaded { a(#\"{\"); }",
        "2:18 [;] Unexpected `;`, expected `)`",
        ["f 1", "on loaded 1"],
      ),
      // Missing and extra braces
      (
        "function f() {\n  a();\n\non loaded { a(); }",
        "1:14 [{] This `{` is never closed",
        ["f 1", "on loaded 1"],
      ),
      (
        "function f() { a(); }\n  a(); }\n}\non loaded { a(); }",
        "2:3 [a] Unexpected `a`, expected a function or an `on` block",
        ["f 1", "on loaded 1"],
      ),
      // Nested blocks
      (
        "function f() {\n  if (a) {\n    a();\n  } else {\n    a();\n  }\n  a();\n}\non loaded { a(); }",
        "2:10 [{] Unexpected `{`, only functions and `on` blocks can have a block",
        ["f 1", "on loaded 1"],
      ),
      (
        "function f() {\n  function g() {\n    a();\n  }\n  a();\n}\non loaded { a(); }",
        "2:3 [function] Unexpected `function`, it can't be inside a block",
        ["f 1", "on loaded 1"],
      ),
      (
        "function f() { a(); title.pressed += function() { a(); }; }\non loaded { a(); }",
        "1:36 [=] Unexpected `=`, expected an expression",
        ["f 1", "on loaded 1"],
      ),
      // Broken headers
      (
        "functoin g() {\n  a();\n}\nfunction f() { a(); }\non loaded { a(); }",
        "1:1 [functoin] Unexpected `functoin`, expected a function or an `on` block",
        ["f 1", "on loaded 1"],
      ),
      (
        "#[inline]\nfunction g(a,, b) {\n  a();\n}\nfunction f() { a(); }\non loaded { a(); }",
        "2:14 [,] Unexpected `,`, expected an expression",
        ["f 1", "on loaded 1"],
      ),
      (
        "function f() { a(); }\non loaded\n",
        "2:4 [loaded] Expected `{` after this",
        ["f 1", "on loaded 0"],
      ),
      (
        "function f() { a(); }\non loaded;\n",
        "2:4 [loaded] Expected `{` after this",
        ["f 1", "on loaded 0"],
      ),
      (
        "function f() { a(); }\nimport { b } from \"./b.lxs\";\non loaded { }",
        "2:1 [import] Imports must come before functions and `on` blocks",
        ["f 1", "on loaded 0"],
      ),
      (
        "#[inline] #[inlin]\n#[inline\nfunction f() { }",
        "",
        ["attribute", "f 0"],
      ),
    ] {
      let errors = errors(input);
      if expected.is_empty() {
        assert_eq!(errors.len(), 2, "{input}: {errors:?}");
      } else {
        assert_eq!(errors, [expected], "{input}");
      }
      assert_eq!(outline(input), items, "{input}");
    }
  }

  #[test]
  fn test_reserved_words_as_names_are_explained() {
    let reserved = |place: &str, word: &str| {
      format!("{place} [{word}] `{word}` is a reserved word, so it can't be used as a name")
    };
    for (input, expected) in [
      ("function on() { }", reserved("1:10", "on")),
      ("function true() { }", reserved("1:10", "true")),
      ("function f(a, let) { }", reserved("1:15", "let")),
      ("on message(a, false) { }", reserved("1:15", "false")),
      ("on message(function, b) { }", reserved("1:12", "function")),
      ("on let.pressed { }", reserved("1:4", "let")),
      (
        "function f() { let import = 1; }",
        reserved("1:20", "import"),
      ),
      ("function f() { a(on); }", reserved("1:18", "on")),
      (
        "function f() { on(); }",
        "1:16 [on] Unexpected `on`, it can't be inside a block".to_string(),
      ),
      ("import { a, on } from \"./a.lxs\";", reserved("1:13", "on")),
      (
        "import {\n  on,\n  a\n} from \"./a.lxs\";",
        reserved("2:3", "on"),
      ),
      (
        "import site { on } from \"./site.json\";",
        reserved("1:15", "on") + ". Rename the UI object in CatWeb",
      ),
      // Reserved words where they belong
      (
        "function f() { a = true b; }",
        "1:25 [b] Unexpected `b`, expected `;`".to_string(),
      ),
      (
        "function f() { let = 1; }",
        "1:20 [=] Unexpected `=`, expected a name".to_string(),
      ),
      (
        "function f() { a(function() { a(); }); }",
        "1:26 [(] Unexpected `(`, expected a name".to_string(),
      ),
    ] {
      assert_eq!(errors(input), [expected], "{input}");
    }
  }

  #[test]
  fn test_unclosed_parentheses_of_headers_are_errors_once() {
    for (input, expected, items) in [
      (
        "on message(a, b",
        "1:15 [b] Expected `)` after this",
        "on message 0",
      ),
      (
        "on message(a { f(); }",
        "1:12 [a] Expected `)` after this",
        "on message 1",
      ),
      (
        "function f(a {\n  f();\n}",
        "1:12 [a] Expected `)` after this",
        "f 1",
      ),
    ] {
      assert_eq!(errors(input), [expected], "{input}");
      assert_eq!(outline(input), [items], "{input}");
    }
    assert_eq!(errors("on key(\"E\"").len(), 1);
  }

  #[test]
  fn test_strings_can_contain_comment_markers() {
    let program = Parser
      .parse_program_from_str("function f() { a(\"https://example.com\", #\" // \"); } // end")
      .unwrap();
    let Item::FunctionDeclaration(function) = &program.main_block[0] else {
      panic!("Expected a function declaration");
    };
    let Statement::Expression { expr } = &function.body[0] else {
      panic!("Expected an expression");
    };
    let ExpressionKind::Call { arguments, .. } = &expr.value else {
      panic!("Expected a call");
    };
    assert_eq!(
      arguments[0].value,
      ExpressionKind::Literal(Literal::String("https://example.com".to_string()))
    );
    assert_eq!(
      arguments[1].value,
      ExpressionKind::Literal(Literal::RawString(" // ".to_string()))
    );
  }

  #[test]
  fn test_half_finished_code_is_an_error_not_a_panic() {
    let file = r#"import site { a, b, } from "./ä.json"; // c
#[export_as("x")] function f(a, b) { #0(#"L", -a + (b * 1.5), true).c; let x = "😀"; }
on key("E").pressed(name) { f(name)(1); a = !b; } // d"#;
    for (end, _) in file.char_indices() {
      Parser.parse_with_recovery(&file[..end]);
      Parser.parse_with_recovery(&file[end..]);
      for insert in [
        "\"", "(", ")", "{", "}", ";", "#", "[", "//", "on ", "é", "\r",
      ] {
        Parser.parse_with_recovery(&format!("{}{insert}{}", &file[..end], &file[end..]));
      }
    }
  }

  #[test]
  fn test_code_that_is_too_deep_is_an_error() {
    std::thread::Builder::new()
      .stack_size(crate::parser::STACK_SIZE)
      .spawn(check_code_that_is_too_deep)
      .unwrap()
      .join()
      .unwrap();
  }

  fn check_code_that_is_too_deep() {
    let long = |text: &str| text.repeat(20_000);
    for body in [
      format!("{}a", long("(")),
      format!("{}a{};", long("("), long(")")),
      format!("{};", long("a(")),
      format!("{}a;", long("!")),
      format!("a{};", long("()")),
      format!("a{};", long(" + a")),
      format!("a{};", long(", a")),
      format!("a(a{});", long(" . a")),
    ] {
      let input = format!("function f() {{ {body} }}\nfunction g() {{ }}");
      assert_eq!(errors(&input).len(), 1, "{}", &body[..5]);
      assert_eq!(outline(&input).last().unwrap(), "g 0", "{}", &body[..5]);
    }
    let input = format!("function f() {{ a(1{}); }}", ", -1".repeat(20_000));
    assert_eq!(errors(&input), [""; 0]);
    let deepest = format!(
      "function f() {{ {}a{}; }}",
      "a(".repeat(1000),
      ")".repeat(1000)
    );
    assert_eq!(errors(&deepest), [""; 0]);
  }
}
