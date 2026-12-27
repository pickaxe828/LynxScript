//! Language server, which tells editors about source files while they are being edited.

use std::collections::{BTreeMap, HashMap};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::PathBuf;
use std::time::Duration;

use lsp_server::{Connection, ErrorCode, Message, Notification, Request, Response};
use lsp_types::notification::{
  DidChangeTextDocument, DidChangeWatchedFiles, DidCloseTextDocument, DidOpenTextDocument,
  DidSaveTextDocument, Notification as _, PublishDiagnostics,
};
use lsp_types::request::{InlayHintRequest, Request as _};
use lsp_types::{
  Diagnostic, DidChangeTextDocumentParams, DidCloseTextDocumentParams, DidOpenTextDocumentParams,
  InlayHint, InlayHintParams, OneOf, PublishDiagnosticsParams, SaveOptions, ServerCapabilities,
  TextDocumentSyncCapability, TextDocumentSyncKind, TextDocumentSyncOptions,
  TextDocumentSyncSaveOptions, Url,
};
use serde::de::DeserializeOwned;

use crate::compiler::Compiler;

mod analysis;
mod test;

/// How long nothing has to be typed before files are checked again.
const TYPING_PAUSE: Duration = Duration::from_millis(50);

/// Talk to an editor over stdin and stdout until it disconnects.
pub fn run() -> Result<(), anyhow::Error> {
  let (connection, io_threads) = Connection::stdio();
  let result = serve(connection);
  // Only wait for the threads if the editor is done, as reading may never end otherwise
  if result.is_ok() {
    io_threads.join()?;
  }
  result
}

fn serve(connection: Connection) -> Result<(), anyhow::Error> {
  let capabilities = ServerCapabilities {
    text_document_sync: Some(TextDocumentSyncCapability::Options(
      TextDocumentSyncOptions {
        open_close: Some(true),
        change: Some(TextDocumentSyncKind::FULL),
        save: Some(TextDocumentSyncSaveOptions::SaveOptions(
          SaveOptions::default(),
        )),
        ..Default::default()
      },
    )),
    inlay_hint_provider: Some(OneOf::Left(true)),
    ..Default::default()
  };
  let (id, _) = connection.initialize_start()?;
  connection.initialize_finish(
    id,
    serde_json::json!({
      "capabilities": capabilities,
      "serverInfo": { "name": "lync", "version": env!("CARGO_PKG_VERSION") },
    }),
  )?;

  let mut server = Server {
    connection,
    documents: BTreeMap::new(),
  };
  let mut is_outdated = false;
  loop {
    let message = if is_outdated {
      // Read everything that was typed in the meantime first, instead of checking every version
      match server.connection.receiver.recv_timeout(TYPING_PAUSE) {
        Err(error) if error.is_timeout() => {
          server.publish_all_diagnostics()?;
          is_outdated = false;
          continue;
        }
        result => result.ok(),
      }
    } else {
      server.connection.receiver.recv().ok()
    };
    match message {
      Some(Message::Request(request)) => {
        if server.connection.handle_shutdown(&request)? {
          return Ok(());
        }
        let response = server.answer(request);
        server.connection.sender.send(response.into())?;
      }
      Some(Message::Notification(notification)) => {
        if notification.method == "exit" {
          return Ok(());
        }
        is_outdated |= server.handle_notification(notification)?;
      }
      Some(Message::Response(_)) => {}
      None => return Ok(()),
    }
  }
}

struct Document {
  text: String,
  version: i32,
}

struct Server {
  connection: Connection,
  /// Files that are open in the editor, with their unsaved contents.
  documents: BTreeMap<Url, Document>,
}

impl Server {
  fn answer(&self, request: Request) -> Response {
    if request.method != InlayHintRequest::METHOD {
      return Response::new_err(
        request.id,
        ErrorCode::MethodNotFound as i32,
        format!("Unknown method {}", request.method),
      );
    }
    match serde_json::from_value(request.params) {
      Ok(params) => Response::new_ok(request.id, self.inlay_hints(params)),
      Err(error) => Response::new_err(
        request.id,
        ErrorCode::InvalidParams as i32,
        error.to_string(),
      ),
    }
  }

  fn inlay_hints(&self, params: InlayHintParams) -> Vec<InlayHint> {
    let Some(document) = self.documents.get(&params.text_document.uri) else {
      return Vec::new();
    };
    let mut hints = keep_running(|| analysis::inlay_hints(&document.text));
    hints.retain(|hint| (params.range.start..=params.range.end).contains(&hint.position));
    hints
  }

  /// Returns whether diagnostics may have changed because of the notification.
  fn handle_notification(&mut self, notification: Notification) -> Result<bool, anyhow::Error> {
    match notification.method.as_str() {
      DidOpenTextDocument::METHOD => {
        let Some(params) = read_params::<DidOpenTextDocumentParams>(notification) else {
          return Ok(false);
        };
        let document = params.text_document;
        self.documents.insert(
          document.uri,
          Document {
            text: document.text,
            version: document.version,
          },
        );
      }
      DidChangeTextDocument::METHOD => {
        let Some(params) = read_params::<DidChangeTextDocumentParams>(notification) else {
          return Ok(false);
        };
        // Changes always have the whole text, as that is what the server asked for
        if let Some(document) = self.documents.get_mut(&params.text_document.uri)
          && let Some(change) = params.content_changes.into_iter().next_back()
        {
          document.text = change.text;
          document.version = params.text_document.version;
        }
      }
      DidCloseTextDocument::METHOD => {
        let Some(params) = read_params::<DidCloseTextDocumentParams>(notification) else {
          return Ok(false);
        };
        let uri = params.text_document.uri;
        self.documents.remove(&uri);
        self.publish_diagnostics(uri, Vec::new(), None)?;
      }
      DidSaveTextDocument::METHOD | DidChangeWatchedFiles::METHOD => {}
      _ => return Ok(false),
    }
    Ok(true)
  }

  /// Check every open file, as they may import each other.
  fn publish_all_diagnostics(&self) -> Result<(), anyhow::Error> {
    let open_files: HashMap<PathBuf, String> = self
      .documents
      .iter()
      .filter_map(|(uri, document)| {
        let path = Compiler::canonical_path(&file_path(uri)?);
        Some((path, document.text.clone()))
      })
      .collect();
    for (uri, document) in &self.documents {
      let path = file_path(uri);
      let diagnostics =
        keep_running(|| analysis::diagnostics(&document.text, path.as_deref(), open_files.clone()));
      self.publish_diagnostics(uri.clone(), diagnostics, Some(document.version))?;
    }
    Ok(())
  }

  fn publish_diagnostics(
    &self,
    uri: Url,
    diagnostics: Vec<Diagnostic>,
    version: Option<i32>,
  ) -> Result<(), anyhow::Error> {
    let notification = Notification::new(
      PublishDiagnostics::METHOD.to_string(),
      PublishDiagnosticsParams {
        uri,
        diagnostics,
        version,
      },
    );
    Ok(self.connection.sender.send(notification.into())?)
  }
}

/// Path of a document, or None if it's not a file, like `untitled:Untitled-1`.
fn file_path(uri: &Url) -> Option<PathBuf> {
  (uri.scheme() == "file")
    .then(|| uri.to_file_path().ok())
    .flatten()
}

fn read_params<T: DeserializeOwned>(notification: Notification) -> Option<T> {
  serde_json::from_value(notification.params)
    .inspect_err(|error| eprintln!("Invalid {}: {error}", notification.method))
    .ok()
}

/// Return nothing if the compiler has a bug that makes it panic, so that the server works again
/// after the next change. The panic itself is printed to stderr, which editors show in a log.
fn keep_running<T>(analyze: impl FnOnce() -> Vec<T>) -> Vec<T> {
  catch_unwind(AssertUnwindSafe(analyze)).unwrap_or_default()
}
