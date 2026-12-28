import { execFile } from "node:child_process";
import { existsSync } from "node:fs";
import * as vscode from "vscode";
import { LanguageClient } from "vscode-languageclient/node";

let client: LanguageClient | undefined;
/** The `lync` that comes with the extension. Packages for some platforms don't have it. */
let includedLync: string;
/** Files that open files can import. */
let importableFiles: vscode.FileSystemWatcher;
/** Starts and stops wait for each other, so that two servers never run at once. */
let queue = Promise.resolve();

export function activate(context: vscode.ExtensionContext) {
  includedLync = context.asAbsolutePath(
    process.platform === "win32" ? "bin/lync.exe" : "bin/lync",
  );
  importableFiles = vscode.workspace.createFileSystemWatcher("**/*.{lxs,json}");
  context.subscriptions.push(
    importableFiles,
    vscode.workspace.onDidChangeConfiguration((event) => {
      if (event.affectsConfiguration("lynxscript.lyncPath")) {
        restart();
      }
    }),
  );
  return restart();
}

export function deactivate() {
  return enqueue(stop);
}

function restart() {
  return enqueue(async () => {
    await stop();
    await start();
  });
}

function enqueue(action: () => Promise<void>) {
  queue = queue.then(action).catch((error) => {
    console.error("LynxScript language server:", error);
  });
  return queue;
}

async function stop() {
  const stopped = client;
  client = undefined;
  try {
    await stopped?.dispose();
  } catch (error) {
    // Clients that failed to start can't be stopped, which shouldn't keep a new one from starting
    console.error("LynxScript language server:", error);
  }
}

async function start() {
  const command =
    vscode.workspace.getConfiguration("lynxscript").get<string>("lyncPath")?.trim() ||
    (existsSync(includedLync) ? includedLync : "lync");
  const problem = await findProblem(command);
  if (problem) {
    // Not awaited, as the message may stay open for long
    void showProblem(problem);
    return;
  }

  client = new LanguageClient(
    "lynxscript",
    "LynxScript",
    { command, args: ["lsp"] },
    {
      documentSelector: [
        { language: "lynxscript", scheme: "file" },
        { language: "lynxscript", scheme: "untitled" },
      ],
      synchronize: { fileEvents: importableFiles },
    },
  );
  await client.start();
}

/** Explain why the language server can't be started, or return undefined if it can. */
function findProblem(command: string) {
  return new Promise<string | undefined>((resolve) => {
    // Versions without a language server don't know this command
    execFile(command, ["lsp", "--help"], { timeout: 10_000 }, (error) => {
      if (!error) {
        resolve(undefined);
      } else if (typeof error.code === "number") {
        resolve(`"${command}" is too old to show LynxScript errors. Update it to a newer version.`);
      } else if (error.code === "ENOENT") {
        resolve(
          `"${command}" was not found, so LynxScript errors can't be shown. Install it, or set the path to it.`,
        );
      } else {
        resolve(`"${command}" can't be run, so LynxScript errors can't be shown: ${error.message}`);
      }
    });
  });
}

async function showProblem(problem: string) {
  const install = "How to install";
  const settings = "Open settings";
  const choice = await vscode.window.showWarningMessage(problem, install, settings);
  if (choice === install) {
    await vscode.env.openExternal(
      vscode.Uri.parse("https://github.com/pickaxe828/LynxScript#installation"),
    );
  } else if (choice === settings) {
    await vscode.commands.executeCommand("workbench.action.openSettings", "lynxscript.lyncPath");
  }
}
