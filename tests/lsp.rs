//! Talks to the real `lync lsp` like an editor does.

use std::io::BufReader;
use std::path::Path;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{Receiver, channel};
use std::time::Duration;

use lsp_server::{Message, Notification, Request};
use lsp_types::Url;
use serde_json::{Value, json};

struct Editor {
  server: Child,
  input: Option<ChildStdin>,
  /// Messages from the server, read on another thread so that waiting for one can time out.
  messages: Receiver<Message>,
}

impl Editor {
  fn start() -> Self {
    let mut server = Command::new(env!("CARGO_BIN_EXE_lync"))
      .arg("lsp")
      .stdin(Stdio::piped())
      .stdout(Stdio::piped())
      .spawn()
      .unwrap();
    let mut output = BufReader::new(server.stdout.take().unwrap());
    let (sender, messages) = channel();
    std::thread::spawn(move || {
      while let Ok(Some(message)) = Message::read(&mut output) {
        if sender.send(message).is_err() {
          break;
        }
      }
    });
    let input = server.stdin.take();
    let mut editor = Self {
      server,
      input,
      messages,
    };
    let capabilities =
      editor.request("initialize", json!({ "capabilities": {} }))["capabilities"].clone();
    assert_eq!(capabilities["inlayHintProvider"], true);
    editor.notify("initialized", json!({}));
    editor
  }

  fn send(&mut self, message: Message) {
    message.write(self.input.as_mut().unwrap()).unwrap();
  }

  fn receive(&self) -> Message {
    self
      .messages
      .recv_timeout(Duration::from_secs(20))
      .expect("The server should answer")
  }

  fn notify(&mut self, method: &str, params: Value) {
    self.send(Notification::new(method.to_string(), params).into());
  }

  /// Send a request and return the result, which has to be the next message.
  fn request(&mut self, method: &str, params: Value) -> Value {
    self.send(Request::new(1.into(), method.to_string(), params).into());
    match self.receive() {
      Message::Response(response) => response.response_result.unwrap(),
      message => panic!("Expected a response, got {message:?}"),
    }
  }

  /// Wait for the next diagnostics, returning their starts and messages.
  fn diagnostics(&self, uri: &Url) -> Vec<(Value, String)> {
    let Message::Notification(notification) = self.receive() else {
      panic!("Expected a notification");
    };
    assert_eq!(notification.method, "textDocument/publishDiagnostics");
    assert_eq!(notification.params["uri"], uri.as_str());
    let diagnostics = notification.params["diagnostics"].as_array().unwrap();
    diagnostics
      .iter()
      .map(|diagnostic| {
        (
          diagnostic["range"]["start"].clone(),
          diagnostic["message"].as_str().unwrap().to_string(),
        )
      })
      .collect()
  }

  fn open(&mut self, uri: &Url, text: &str) {
    let document = json!({ "uri": uri, "languageId": "lynxscript", "version": 1, "text": text });
    self.notify("textDocument/didOpen", json!({ "textDocument": document }));
  }

  fn change(&mut self, uri: &Url, text: &str) {
    self.notify(
      "textDocument/didChange",
      json!({
        "textDocument": { "uri": uri, "version": 2 },
        "contentChanges": [{ "text": text }],
      }),
    );
  }

  fn close(&mut self, uri: &Url) {
    self.notify(
      "textDocument/didClose",
      json!({ "textDocument": { "uri": uri } }),
    );
  }

  fn stop(mut self) {
    assert_eq!(self.request("shutdown", Value::Null), Value::Null);
    self.notify("exit", Value::Null);
    assert!(self.server.wait().unwrap().success());
  }
}

impl Drop for Editor {
  fn drop(&mut self) {
    let _ = self.server.kill();
  }
}

fn fixture(name: &str) -> Url {
  let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/compiler/fixtures");
  Url::from_file_path(fixtures.join(name)).unwrap()
}

#[test]
fn test_editing_a_file() {
  let mut editor = Editor::start();
  // Not on the disk, but its imports are still relative to it
  let uri = fixture("näme with space.lxs");
  let import = "import { title } site from \"./site.json\";";
  editor.open(&uri, &format!("{import}\non message(_, 😀) {{ }}"));
  let errors = editor.diagnostics(&uri);
  assert_eq!(errors.len(), 1, "{errors:?}");
  assert_eq!(errors[0].0, json!({ "line": 1, "character": 14 }));

  editor.change(
    &uri,
    &format!("{import}\non message(_, a) {{ #0(title); }}"),
  );
  assert_eq!(editor.diagnostics(&uri), []);

  let hints = editor.request(
    "textDocument/inlayHint",
    json!({
      "textDocument": { "uri": uri },
      "range": {
        "start": { "line": 1, "character": 12 },
        "end": { "line": 2, "character": 0 },
      },
    }),
  );
  assert_eq!(hints.as_array().unwrap().len(), 1);
  assert_eq!(hints[0]["label"], "senderId:");
  assert_eq!(hints[0]["position"], json!({ "line": 1, "character": 14 }));

  editor.change(&uri, &"(".repeat(100_000));
  assert_eq!(editor.diagnostics(&uri).len(), 1);
  editor.close(&uri);
  assert_eq!(editor.diagnostics(&uri), []);
  editor.stop();
}

#[test]
fn test_versions_that_are_outdated_already_are_skipped() {
  let mut editor = Editor::start();
  let uri = fixture("typing.lxs");
  editor.open(&uri, "on loaded {");
  for _ in 0..50 {
    editor.change(&uri, "on loaded { a(");
  }
  editor.change(&uri, "on loaded { }");

  let mut checks = 1;
  while !editor.diagnostics(&uri).is_empty() {
    checks += 1;
  }
  // A slow computer may pause while sending these, so there can be more than one
  assert!(checks < 10, "Checked {checks} versions");
  editor.stop();
}

#[test]
fn test_unsaved_changes_of_imported_files_are_used() {
  let mut editor = Editor::start();
  let library = fixture("modules/a.lxs");
  // Has a name that is sorted after the library
  let main = fixture("modules/main.lxs");
  editor.open(&main, "import { added } from \"./a.lxs\";");
  let errors = editor.diagnostics(&main);
  assert_eq!(errors[0].1, "Missing imports: added");

  editor.open(&library, "function added() { }");
  assert_eq!(editor.diagnostics(&library), []);
  assert_eq!(editor.diagnostics(&main), []);

  editor.close(&library);
  assert_eq!(editor.diagnostics(&library), []);
  assert_eq!(editor.diagnostics(&main).len(), 1);
  editor.stop();
}

#[test]
fn test_imported_files_that_were_never_saved_are_found() {
  let mut editor = Editor::start();
  let library = fixture("deleted/library.lxs");
  let main = fixture("deleted/main.lxs");
  editor.open(&library, "function f() { }");
  assert_eq!(editor.diagnostics(&library), []);
  editor.open(&main, "import { f } from \"../deleted/./library.lxs\";");
  assert_eq!(editor.diagnostics(&library), []);
  assert_eq!(editor.diagnostics(&main), []);
  editor.stop();
}

#[test]
fn test_messages_that_make_no_sense_are_survived() {
  let mut editor = Editor::start();
  editor.notify("textDocument/didOpen", json!({ "nope": 1 }));
  editor.notify("workspace/nope", json!([]));
  let untitled = Url::parse("untitled:Untitled-1").unwrap();
  editor.change(&untitled, "on");
  editor.open(&untitled, "on loaded { }");
  assert_eq!(editor.diagnostics(&untitled), []);
  editor.stop();
}

fn lync(arguments: &[&str]) -> (bool, String, String) {
  let output = Command::new(env!("CARGO_BIN_EXE_lync"))
    .args(arguments)
    .output()
    .unwrap();
  (
    output.status.success(),
    String::from_utf8(output.stdout).unwrap(),
    String::from_utf8(output.stderr).unwrap(),
  )
}

#[test]
fn test_compiling_a_file_with_errors_fails_without_output() {
  let directory = std::env::temp_dir().join(format!("lync-test-{}", std::process::id()));
  std::fs::create_dir_all(&directory).unwrap();
  let source = directory.join("broken.lxs");
  let target = directory.join("out.json");
  std::fs::write(&source, "on loaded { a(; }\nfunction f() { b() }\n").unwrap();
  let (source_path, target_path) = (source.to_str().unwrap(), target.to_str().unwrap());

  let (is_success, output, errors) = lync(&["-c", source_path, "-o", target_path]);
  assert!(!is_success);
  assert_eq!(output, "");
  assert!(!target.exists());
  assert_eq!(
    errors,
    format!(
      "error: {source_path}:1:15: Unexpected `;`, expected an expression\nerror: {source_path}:2:18: Expected `;` after this\n"
    )
  );

  // Errors that aren't about syntax say where they are too, also in imported files
  let library = directory.join("library.lxs");
  std::fs::write(&library, "function f() {\n  nope();\n}\n").unwrap();
  std::fs::write(
    &source,
    "import { f } from \"./library.lxs\";\non loaded {\n  f(a);\n}\n",
  )
  .unwrap();
  let (is_success, _, errors) = lync(&["-c", source_path]);
  assert!(!is_success);
  let [source_file, library_file] =
    [&source, &library].map(|path| path.canonicalize().unwrap().display().to_string());
  assert_eq!(
    errors,
    format!(
      "error: {source_file}:3:5: In `on loaded`: Undefined identifier `a`\nerror: {library_file}:2:3: In function `f`: Undefined function `nope`\n"
    )
  );

  std::fs::write(&source, "on loaded { }").unwrap();
  let (is_success, output, _) = lync(&["-c", source_path]);
  assert!(is_success);
  assert!(output.contains("When website loaded..."));

  assert!(lync(&["--compile", source_path, "--output", target_path]).0);
  let contents = std::fs::read_to_string(&target).unwrap();
  assert_eq!(contents.trim(), output.trim());
  std::fs::remove_dir_all(&directory).unwrap();

  let (is_success, _, errors) = lync(&[]);
  assert!(!is_success);
  assert!(errors.contains("--compile"), "{errors}");
}
