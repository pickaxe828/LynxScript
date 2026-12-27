# `on` blocks for events

Event handlers are written as top-level blocks, `on TestButton.pressed { ... }`, instead of JavaScript-like listeners, `TestButton.pressed += function() { ... }`. CatWeb events are fixed cards in a script, so a handler can't be attached conditionally or removed while the script runs. An assignment inside a function suggests that it can, while a top-level block can't be misread that way.

## Considered Options

- **`site.onLoad = ...`**: also suggests that a second assignment replaces the first, while CatWeb allows several cards for one event.
- **`+=` with a table of handlers at runtime**: would allow real listeners, but adds blocks to every event and needs "Run function" to accept a name from a variable. CatWeb answers that with "Function not found".

## Consequences

`+=` on events stays a syntax error, so that listeners can use it later alongside `on`.
