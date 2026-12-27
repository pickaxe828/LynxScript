#[cfg(test)]
mod lsp_tests {
  use std::collections::HashMap;
  use std::path::{Path, PathBuf};

  use lsp_types::{DiagnosticSeverity, InlayHintLabel, Range};

  use crate::lsp::analysis;

  /// A file in the compiler's fixtures directory, which doesn't have to exist.
  fn fixture(name: &str) -> PathBuf {
    Path::new(concat!(
      env!("CARGO_MANIFEST_DIR"),
      "/src/compiler/fixtures"
    ))
    .join(name)
  }

  /// `line:character-line:character` like in the protocol.
  fn show(range: Range) -> String {
    let Range { start, end } = range;
    format!(
      "{}:{}-{}:{}",
      start.line, start.character, end.line, end.character
    )
  }

  fn check(text: &str, path: Option<&Path>, open_files: HashMap<PathBuf, String>) -> Vec<String> {
    analysis::diagnostics(text, path, open_files)
      .into_iter()
      .map(|diagnostic| {
        let severity = match diagnostic.severity.unwrap() {
          DiagnosticSeverity::ERROR => "error",
          DiagnosticSeverity::WARNING => "warning",
          _ => "info",
        };
        format!(
          "{} {severity}: {}",
          show(diagnostic.range),
          diagnostic.message
        )
      })
      .collect()
  }

  /// Diagnostics of an unsaved text next to the fixtures.
  fn diagnostics(text: &str) -> Vec<String> {
    check(text, Some(&fixture("edited.lxs")), HashMap::new())
  }

  fn hints(text: &str) -> Vec<String> {
    analysis::inlay_hints(text)
      .into_iter()
      .map(|hint| {
        let InlayHintLabel::String(label) = hint.label else {
          panic!("Expected a text label");
        };
        format!("{}:{} {label}", hint.position.line, hint.position.character)
      })
      .collect()
  }

  #[test]
  fn test_event_parameters_have_hints() {
    assert_eq!(
      hints(
        "on message(_, _, name) { }\non key.pressed(name) { }\non key(\"E\").pressed(x) { }\non loaded(x) { }\non crossSiteMessage(a) { }\non nothing(a) { }"
      ),
      [
        "0:11 content:",
        "0:14 senderId:",
        "0:17 senderName:",
        "1:15 name:",
        "4:20 domain:",
      ]
    );
    // More parameters than the event provides
    assert_eq!(hints("on key.pressed(a, b) { }"), ["0:15 name:"]);
  }

  #[test]
  fn test_hints_survive_syntax_errors_elsewhere() {
    for text in [
      "on message(a) { f(; }",
      "on message(a) { f(\"",
      "on message(a) {",
      "on message(a)",
      "on message(a",
      "on message(a\n",
      "on message(a {",
      "on message(a { f(a); }",
      "on message(a\n  f(a);\n}",
      "on message(a\n\nfunction f() { }",
      "on message(a) { }\nfunction f( {",
      "on message(a) { }\n)))",
    ] {
      assert_eq!(hints(text), ["0:11 content:"], "{text}");
    }
    assert_eq!(
      hints("function f() { let = \"; }\n\non message(a) { }"),
      ["2:11 content:"]
    );
  }

  #[test]
  fn test_positions_are_in_utf_16() {
    let text = "// 😀\r\non key(\"😀é\").pressed { } /**/";
    assert_eq!(
      diagnostics("on key(\"😀é\").pressed { } on message(a, a) { }"),
      [
        "0:7-0:12 warning: Unknown key name \"😀é\". Keys are named like in Roblox's `KeyCode`",
        "0:40-0:41 error: Duplicate event parameter `a`",
      ]
      .into_iter()
      .rev()
      .collect::<Vec<_>>()
    );
    assert_eq!(
      diagnostics(text)[0],
      "1:26-1:27 error: Unexpected `/`, expected a function or an `on` block"
    );
    assert_eq!(
      hints("function f() { #0(\"😀\"); } on message(é, a) { }\ron message(a) { }"),
      ["1:11 content:"]
    );
    assert_eq!(
      hints("function f() { #0(\"😀\"); } on message(a) { }"),
      ["0:38 content:"]
    );
  }

  #[test]
  fn test_compiler_errors_are_at_their_cause() {
    let text = r#"import site { title, nope } from "./site.json";
import { one, missing } from "./modules/a.lxs";

function f(a, a, 1) {
  #0(#"Log", a, oops);
  g();
  let x = 1;
  f(title);
  a + #"raw";
  one(1)(2);
  f(-a);
  (a, a);
}
function f() { }
on title.clicked(a) { #0(a); }
on f.pressed { }
on message(a, b, c, d, e) { #0(e); }
on key("1").pressed { }
"#;
    assert_eq!(
      diagnostics(text),
      [
        "0:21-0:25 error: Failed to import from site FIXTURES/./site.json: No UI object with alias \"nope\"",
        "13:9-13:10 error: `f` is already defined",
        "1:14-1:21 error: Missing imports: missing",
        "14:9-14:16 error: Unknown event `clicked`, expected `pressed`, `rightClicked`, `mouseEntered`, `mouseLeft`, `mouseDown`, `mouseUp`, `changed`, `submitted` or `bought`",
        "15:3-15:4 error: `f` is not a UI object, so it has no events",
        "16:20-16:24 error: Too many event parameters: found 5, but the event only provides `content`, `senderId`, `senderName`",
        "3:14-3:15 error: `a` is already defined",
        "3:17-3:18 error: Function parameters must be names",
        "6:6-6:11 error: Assignments are not supported yet",
        "7:4-7:9 error: Passing UI objects to functions is not supported yet, use them in a block call like `#8(...)` instead",
        "8:6-8:12 error: Raw string `#\"raw\"` can only be used in block calls, use \"raw\" instead",
        "9:2-9:11 error: Calling the result of a call is not supported yet",
        "10:4-10:6 error: Unary operators are not supported yet",
        "11:3-11:7 error: Operator Comma is not supported here",
        "17:7-17:10 warning: Unknown key name \"1\", did you mean \"One\"?",
      ]
      .map(|line| line.replace("FIXTURES", fixture("").to_str().unwrap().trim_end_matches('/')))
    );
  }

  #[test]
  fn test_undefined_names_are_only_errors_if_everything_is_known() {
    let undefined = "function f() { g(); }\non title.pressed { #0(a); }";
    assert_eq!(
      diagnostics(undefined),
      [
        "1:3-1:8 error: Undefined UI object `title`, import it from a site JSON first",
        "1:22-1:23 error: Undefined identifier `a`",
        "0:15-0:16 error: Undefined function `g`",
      ]
    );
    // They may be in the part with the error
    for broken in [
      "import { g } from \"./nope.lxs\";",
      "import site { title } from ;",
    ] {
      let errors = diagnostics(&format!("{broken}\n{undefined}"));
      assert_eq!(errors.len(), 1, "{errors:?}");
      assert!(errors[0].starts_with("0:"), "{errors:?}");
    }
    let errors = diagnostics(&format!("{undefined}\nfunction g( {{ }}"));
    assert_eq!(errors.len(), 1, "{errors:?}");
    // Other errors don't depend on them
    let errors = diagnostics("on message(a, a) { }\nfunction");
    assert_eq!(errors.len(), 2, "{errors:?}");
  }

  #[test]
  fn test_errors_in_imported_files_are_at_the_import() {
    let library = fixture("modules/a.lxs").canonicalize().unwrap();
    let open = |text: &str| HashMap::from([(library.clone(), text.to_string())]);
    let path = fixture("edited.lxs");
    let text = "\nimport { one } from \"./modules/a.lxs\";\non loaded { one(1); }";

    assert_eq!(check(text, Some(&path), HashMap::new()), [""; 0]);
    let unsaved = open("function one(x) { a(); b(); }");
    assert_eq!(
      check(text, Some(&path), unsaved),
      [format!(
        "1:20-1:37 error: Error in {}:1:19: Undefined function `a` (and 1 more)",
        library.display()
      )]
    );
    let errors = check(text, Some(&path), open("function one(x) {\n  a(;\n}"));
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert!(errors[0].starts_with("1:20-1:37 error: Failed to parse module"));
    assert!(errors[0].contains("2:5: Unexpected `;`"), "{errors:?}");
    // A warning in the library is only shown there
    let warns = "function one(x) { }\non key(\"1\").pressed { }";
    assert_eq!(check(text, Some(&path), open(warns)), [""; 0]);
    assert_eq!(check(warns, Some(&library), HashMap::new()).len(), 1);
  }

  #[test]
  fn test_the_edited_text_is_used_when_files_import_each_other() {
    let text =
      "import { pong } from \"./pong.lxs\";\nfunction ping() { pong(); }\nfunction extra() { }";
    assert_eq!(
      check(text, Some(&fixture("modules/ping.lxs")), HashMap::new()),
      [""; 0]
    );
    let without_ping = check(
      "function f(",
      Some(&fixture("modules/ping.lxs")),
      HashMap::new(),
    );
    assert_eq!(without_ping.len(), 1, "{without_ping:?}");
  }

  #[test]
  fn test_names_from_a_broken_file_are_fine_in_files_that_import_each_other() {
    let library = fixture("cycle_library.lxs");
    for import in ["{ root_function }", "{ }"] {
      let open_files = HashMap::from([(
        library.clone(),
        format!("import {import} from \"./cycle.lxs\"; function helper() {{ root_function(); }}"),
      )]);
      let text = "import { } from \"./cycle_library.lxs\";\non loaded { helper(); }\nfunction root_function { }";
      let errors = check(text, Some(&fixture("cycle.lxs")), open_files);
      assert_eq!(
        errors,
        ["2:9-2:22 error: Expected `(` after this"],
        "{import}"
      );
    }
  }

  #[test]
  fn test_long_chains_of_imports() {
    let name = |index: usize| fixture(&format!("chain_{index}.lxs"));
    let last = 3_000;
    let open_files = (0..=last)
      .map(|index| {
        let text = match index {
          _ if index == last => "function f() { nope(); }\non loaded { nope(); }".to_string(),
          _ => format!("import {{ f }} from \"./chain_{}.lxs\";", index + 1),
        };
        (name(index), text)
      })
      .collect();
    let text = "import { } from \"./chain_0.lxs\";";
    let errors = check(text, Some(&fixture("chain.lxs")), open_files);
    assert_eq!(errors.len(), 1);
    assert!(errors[0].starts_with("0:16-0:31 error: "), "{errors:?}");
  }

  #[test]
  fn test_libraries_and_empty_files_have_no_errors() {
    for text in [
      "",
      "// nothing",
      "function helper(x) { #0(#\"Log\", x); }",
      "#[inline]",
    ] {
      assert_eq!(diagnostics(text), [""; 0], "{text}");
    }
  }

  #[test]
  fn test_untitled_files_do_not_look_for_relative_imports() {
    let text = "import { a } from \"./a.lxs\";\non loaded { a(); #0(a b); }\non nothing { }";
    assert_eq!(
      check(text, None, HashMap::new()),
      [
        "1:22-1:23 error: Unexpected `b`, expected `)`",
        "0:18-0:27 info: Save this file to check its imports",
        "2:3-2:10 error: Unknown event `nothing`, expected `loaded`, `message`, `crossSiteMessage` or `donation`",
      ]
    );
  }

  #[test]
  fn test_files_that_are_not_files_are_errors() {
    for path in ["/dev/zero", "", ".", "\\0", "./nope"] {
      for import in ["site { a }", "{ a }"] {
        let errors = diagnostics(&format!("import {import} from \"{path}\";"));
        assert_eq!(errors.len(), 1, "{errors:?}");
      }
    }
  }

  #[test]
  fn test_half_finished_code_does_not_panic() {
    let text = r#"import site { title, } from "./site.json"; // c
import { one } from "./modules/a.lxs";
#[export_as("ADD")] function f(a, b) { #0(#"L", -a + (b * 1.5), true).c; let x = "😀"; }
on key("e").pressed(name) { f(name)(1); a = !b; one(f(())); #132("f", 1); }
on title.pressed { #99999999999999999999(a + b, title); f + f; } // d"#;
    for (end, character) in text.char_indices() {
      for text in [
        text[..end].to_string(),
        text[end..].to_string(),
        format!("{}{}", &text[..end], &text[end + character.len_utf8()..]),
      ] {
        diagnostics(&text);
        hints(&text);
      }
    }
  }

  #[test]
  fn test_the_deepest_code_fits_on_the_stack() {
    let check = || {
      let nested = |open: &str, count: usize, inside: &str| {
        format!("{}{inside}{}", open.repeat(count), ")".repeat(count))
      };
      let chain = |count: usize| format!("a{}", " + a".repeat(count));
      for (code, expected_errors) in [
        // Extra parentheses don't mean anything
        (format!("f({});", nested("(", 999, "a")), 0),
        (format!("{};", nested("f(", 1000, "a")), 1),
        (format!("{};", nested("f(", 1000, &chain(1900))), 1),
        (format!("{};", nested("a + (", 1000, &chain(1900))), 1),
        (format!("f({});", nested("-(", 999, &chain(1900))), 1),
        (format!("{};", chain(3990)), 1),
        (format!("a{};", ", a".repeat(3990)), 1),
        (format!("{}a;", "-".repeat(3990)), 1),
        (format!("f(){};", "(1)".repeat(3990)), 1),
      ] {
        let errors = diagnostics(&format!("function f(a) {{ {code} }}"));
        assert_eq!(errors.len(), expected_errors, "{}", &code[..10]);
        // Errors of the compiler, so the parser didn't stop at a limit
        for error in errors {
          assert!(!error.contains("Too many"), "{error}");
          assert!(!error.contains("too long"), "{error}");
        }
      }
    };
    std::thread::Builder::new()
      .stack_size(crate::parser::STACK_SIZE / 2)
      .spawn(check)
      .unwrap()
      .join()
      .unwrap();
  }
}
