# Types only exist in the compiler

CatWeb can't tell the text `"true"` from a true value, so without types `if (name)` would silently be false for any other text. LynxScript gets the types `boolean`, `number`, `string`, `table` and `object`, written as in TypeScript. The compiler checks them and leaves them out of the script.

What the compiler can't work out, such as a parameter without a type, is `unknown`. It can be used anywhere except as a condition by itself, which needs a type or a comparison first.

## Considered Options

- **No types, where `if (x)` means "x equals `"true"`"**: simpler, but turns mistakes into conditions that are never true.
- **A type on every parameter**: catches more, but existing scripts would stop compiling.
- **Treating unknown values as any type without checks**: hides the mistakes that types are for.
- **Separate integer and float types**: CatWeb's blocks only have one kind of number.

## Consequences

- A wrong type on a value that the compiler can't check, such as a table entry, isn't noticed when the script runs.
- Any variable may be null, whatever its type. The compiler doesn't track this yet.
