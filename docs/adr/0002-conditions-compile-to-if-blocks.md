# Conditions compile to `If` blocks

CatWeb has no blocks that return true or false: every check, such as "If key down", is an `If` block. We compile a condition straight to nested `If` blocks, so `if (key("R").down && blood < 20)` becomes one `If` inside another. Only when a condition is needed as a value, or has an `||` or `else` that would repeat code, does its result go into a hidden variable as `"true"` or `"false"`.

## Considered Options

- **A function per check that returns a boolean**: makes every check an ordinary value, but each one costs a "Run function" block, and UI objects can't be passed to functions yet.
- **CatWeb's `If AND`/`OR`/`NOR`/`XOR` blocks**: they only take variables, and count the text `false` as true.
- **Raw blocks as conditions, `if (#82("E"))`**: covers every check at once, but is confusing to read. Named conditions replace it.
- **`1` and `0` instead of `"true"` and `"false"`**: would work in the `AND`/`OR` blocks, but `true` and `false` already compile to text.

## Consequences

- The right side of `&&` and `||` only runs if it's needed, as in JavaScript.
- Each new check in CatWeb needs a name in LynxScript before conditions can use it.
