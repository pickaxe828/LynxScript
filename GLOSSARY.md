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
