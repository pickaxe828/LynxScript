# Change Log

All notable changes to the "lynxscript" extension will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Changed
- `lync` now comes with the extension on Windows, macOS and Linux, so it doesn't need to be installed for errors and event parameter names. To keep using your own, set `lynxscript.lyncPath`

## [0.1.0] - 2026-12-27

### Added
- Highlighting for `on` blocks
- Errors and warnings while typing. These need `lync`, the LynxScript compiler
- Names of the values that events provide, shown before event parameters
- `lynxscript.lyncPath` setting for the path to `lync`

## [0.0.1] - 2026-05-30

### Added
- Basic syntax highlighting for LynxScript