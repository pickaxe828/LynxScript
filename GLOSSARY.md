# LynxScript

A scripting language that compiles to CatWeb's block scripts.

## Language

### Events

**Event**:
Something CatWeb reports to a script, such as a button being pressed.
_Avoid_: Signal, trigger

**Target**:
The UI object an event belongs to. Some events, such as the website loading, have none.
_Avoid_: Source, sender

**Handler**:
The code that runs when an event happens, fixed when the script is compiled.
_Avoid_: Listener, callback

**Event parameter**:
The script author's own name for a value that an event provides.
_Avoid_: Output variable, event argument

**Listener**:
Code attached to or removed from an event while the script runs. LynxScript doesn't have these yet.
_Avoid_: Handler, dynamic handler

### Conditions

**Condition**:
An expression that is either true or false, such as a comparison.
_Avoid_: Check, predicate

**Named condition**:
A condition that LynxScript provides to ask CatWeb about something, such as `key("R").down`.
_Avoid_: Raw condition, method

**Null**:
What a variable holds when it has no value, such as after reading a table entry that isn't there. Empty text is a value, so it isn't null.
_Avoid_: Nil, undefined, missing

**Unknown**:
The type of a value when the compiler can't tell what it is, such as a parameter without a type.
_Avoid_: Any

### Loops

**Pass**:
One run through the body of a loop.
_Avoid_: Iteration, round

**Jump**:
A `break` or `continue`, which ends a loop or its current pass early.
_Avoid_: Exit, skip

**Label**:
A name for a loop, so that a jump inside a nested loop can refer to it.
_Avoid_: Tag, marker

### Compiled scripts

**Hidden variable**:
A variable in the compiled script that the compiler made, and the script author can't name.
_Avoid_: Temporary, temp
