# LynxScript README
Provides support for [LynxScript](https://github.com/pickaxe828/LynxScript), a scripting language for the Roblox game [CatWeb](https://www.roblox.com/games/16855862021/CatWeb-Make-a-Website):

* Syntax highlighting
* Errors and warnings while you type
* Names of the values that events provide, shown before your event parameters. Turn them off with the `editor.inlayHints.enabled` setting.

## Requirements
Errors and event parameter names come from `lync`, the LynxScript compiler. It comes with the extension on Windows, macOS and Linux, for x64 and ARM64. To use another version, set `lynxscript.lyncPath` to its path.

On other platforms, [install it](https://github.com/pickaxe828/LynxScript#installation), and set `lynxscript.lyncPath` if it isn't on your `PATH`. If you installed it while VS Code was open, restart VS Code.

To compile scripts in a terminal, you need to install `lync` on every platform.

## For more information
* [LynxScript project repository](https://github.com/pickaxe828/LynxScript)