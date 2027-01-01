# Jumps compile to wrapper loops and a counter

CatWeb only has "Break", which leaves the innermost loop. For `continue`, we put the body of the loop in a "Repeat 1 times" block, so that "Break" only ends the current pass. A jump that has to leave several CatWeb loops first stores how many are left in a hidden variable. After each of these loops, the script checks the variable, lowers it by one and breaks again.

`break` in a loop with such a wrapper has to leave two CatWeb loops, so it uses the counter too. Where a `continue` ends an `if`, the rest of the body goes in its `else` instead, which needs neither.

## Considered Options

- **A flag for each loop**: needs more variables, and each one has to be reset.
- **Only moving code into `else`**: would repeat code when a `continue` is nested in several `if`s.
- **Leaving out labels**: would make the counter simpler, but not remove it, because `break` next to `continue` needs it.

## Consequences

- Compiled scripts can contain "Repeat 1 times" blocks that aren't in the source.
- A raw "Break" block directly in a LynxScript loop is an error, because it might only leave the wrapper.
