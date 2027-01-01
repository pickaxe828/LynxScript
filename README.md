# 🐱 LynxScript

LynxScript is a programming language designed for CatWeb, a Roblox game where users can build website-esque creations.
The LynxScript compiler compiles source code files into a JSON format that can be imported into CatWeb.  
NOTE: This project is in early development and is still work in progress. Expect bugs and breaking changes.

## Usage
### Syntax
```js
// Familiar syntax to web-devs
on loaded {
  log("Hello, world!");
}

// In-language standard library definition
#[export_as("log")]
function write_to_console(arg) {
  // Raw CatWeb block ID calls
  #0(#"Log", arg);
}
```
### Using UI objects from a site
Give the UI object an alias in CatWeb, export the site as JSON, then import the object by its alias:
```js
import site { title } from "./site.json";

function hide_title() {
  #8(#"Make", title, #"invisible");
}
```
The alias must be a valid LynxScript name (it can't start with a digit) and unique within the site.

### Handling events
Code in an `on` block runs when its event happens:
```js
import site { TestButton } from "./site.json";

on loaded { show("Welcome!"); }

on TestButton.pressed { show("clicked"); }

// Values from the event get your own names, by position. `_` skips one.
on message(_, _, name) { show(name); }

// One key, or any key
on key("E").pressed { show("E"); }
on key.pressed(name) { show(name); }

function show(text) {
  #0(#"Log", text);
}
```
| Events | Written as |
| --- | --- |
| On a UI object | `pressed`, `rightClicked`, `mouseEntered`, `mouseLeft`, `mouseDown`, `mouseUp`, `changed`, `submitted`, `bought` |
| On their own | `loaded`, `message(content, senderId, senderName)`, `crossSiteMessage(domain, content, senderId, senderName)`, `donation(identifier, amount, purchasedNow)` |
| Keyboard | `key("E").pressed`, `key.pressed(name)` |

Event parameters can be left out from the end. Keys are named like in Roblox's [`KeyCode`](https://create.roblox.com/docs/reference/engine/enums/KeyCode), so the 1 key is `key("One")`. As `key` means the keyboard, a UI object can't be imported under that name.

An event can have several `on` blocks, which run in order. Those of imported files come first, and are included even if you only import some of the file's functions. `import { } from "./file.lxs";` imports everything.

CatWeb sends broadcasts, which `message` and `crossSiteMessage` receive, with Roblox's [MessagingService](https://create.roblox.com/docs/reference/engine/classes/MessagingService):
- They take about 1-2 seconds, and may not arrive at all.
- A message can be at most 1 kB.
- The number of messages is limited. All CatWeb sites share the limits, as they belong to the whole Roblox game.
- The sender also gets their own message, so broadcasting inside `on message` can loop forever.

### Command line interface
```bash
# Compile a LynxScript source file to JSON and output it to output.json
lync --compile ./src/main.lxs --output ./out/output.json

# Or just output the JSON onto the console
lync -c ./src/main.lxs
# (-c is shorthand for --compile, and -o for --output)
```

### Editor support
The VS Code extension in [`vscode-ext`](vscode-ext) highlights code, shows errors while you type, and shows the names of the values that events provide. The last two need `lync` to be installed.

Other editors can get them from the language server too, by running `lync lsp`. It talks over stdin and stdout.

## Features/ Roadmap
- [x] Function declarations
- [x] Event handlers
- [x] Raw CatWeb block ID calls
- [x] In-language standard library implementation
- [x] Language server (errors while typing, names of event parameters)
- [x] Import statement (modules and site JSON UI objects)
- [ ] Arbitary expression compilation (binary, boolean)
- [ ] Return statements
- [ ] If statements
- [ ] Loops
- [ ] Optimizations
  - [ ] Function inlining
  - [ ] Constant folding
  - [ ] Dead code elimination

## Installation
### Download
1. Download the file for your computer from the [releases](https://github.com/pickaxe828/LynxScript/releases):

   | | Intel/ AMD | ARM |
   | --- | --- | --- |
   | Windows | `lync-windows-x64.zip` | `lync-windows-arm64.zip` |
   | macOS | `lync-macos-x64.tar.gz` | `lync-macos-arm64.tar.gz` (Apple silicon) |
   | Linux | `lync-linux-x64.tar.gz` | `lync-linux-arm64.tar.gz` |
2. Unpack it, and move `lync` to a folder on your `PATH`
3. You can now use the `lync` command in your terminal to compile LynxScript files!

The downloads aren't signed, so your computer may warn you about them or block them:
- **macOS:** run `xattr -d com.apple.quarantine <path_to_lync>`
- **Windows:** choose "More info", then "Run anyway"

`SHA256SUMS` in each release has the checksums of the files.

### Build it yourself
1. Install Rust and Cargo from [the official Rust website](https://rust-lang.org/)
2. Clone the repository
3. Go to the project directory and install the CLI tool with the following command:
```bash
cargo install --path .
```

## Development
### Prerequisites
- [Rust](https://rust-lang.org/) (Edition 2024 or newer)
- Cargo (comes with Rust)
- [Deno](https://deno.com/) (Option, only used for data generation scripts)
- [Node.js](https://nodejs.org/) 22 or newer (Optional, only used for the VS Code extension)

### Building and Running
To build the project, run the following command in the project directory:
```bash
cargo build
```
To run the CLI in development mode, use the following commands in the project directory:
```bash
# Compiles the script and output to a file
cargo run -- --compile "<path_to_your_script>.lxs" --output "<path_to_destination>.json" 

# Compiles the script and output to stdout
cargo run -- -c "<path_to_your_script>.lxs" 
# -c is shorthand for --compile, and -o for --output
```

### Releasing `lync`
Raise `version` in `Cargo.toml`, run `cargo check` to update `Cargo.lock`, and merge both into `master`. CI then builds `lync` for every platform and creates a release with the downloads. It does nothing if that version has been released already.

If a release fails, run the "Release lync" workflow again by hand.

### VS Code extension
```bash
cd vscode-ext
npm ci
npm run package # Makes a .vsix file, which you can install in VS Code
```
To try changes, open the `vscode-ext` folder in VS Code and press F5. The extension uses the `lync` on your `PATH`, unless you set `lynxscript.lyncPath` to another one like `target/debug/lync`, as an absolute path.

List notable changes under Unreleased in [the changelog](vscode-ext/CHANGELOG.md). To publish them to the [Marketplace](https://marketplace.visualstudio.com/items?itemName=Pickaxe828.lynxscript):
1. Raise the version with `npm version <version> --no-git-tag-version`
2. Move the changes under Unreleased to a section for that version
3. Merge this into `master`. Nothing is published unless the version is new

## License
This project is licensed under the [MIT License](LICENSE)

## Acknowledgments
- Built with the blazingly fast [Rust](https://www.rust-lang.org/)
- PEG-grammar parser powered by [pest](https://pest.rs/)
- Similar project: [catlua](https://github.com/quitism/catlua) also shaped the ecosystem of CatWeb text-based programming languages ✨

---

<div align="center">

**⭐ Star this repo if you find it helpful!**

Made with ❤️ by [pickaxe828](https://github.com/pickaxe828) and [the contributors](https://github.com/pickaxe828/LynxScript/graphs/contributors)

</div>