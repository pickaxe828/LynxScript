# How CatWeb behaves

Things about CatWeb's blocks that LynxScript relies on and that CatWeb doesn't document. **Found in CatWeb 2.19.3.0**, in January 2027, by running the scripts below. Check them again if a newer version behaves differently.

## Null

| Case | Result |
| --- | --- |
| "Get entry" with a key that isn't in the table | The variable becomes null, and loses its old value |
| "If exists" on null | No |
| "If exists" on empty text | Yes |
| "If exists" on a variable set to a null one | No, so "Set" copies null |
| Null in a text, `[{l!x}]` | Nothing: `[]` |
| Null "is equal to" a variable that was never set | Yes |
| Null "is equal to" empty text, `null`, `nil` or `true` | No |

So "If exists" means "is not null".

## Comparing

- "If equal" compares text: `5` and `5.0` are different.
- "If OR" counts the text `false` as true.

## Loops

- "Break" leaves the innermost loop, also from inside an "If".
- "Break" works in "Repeat" and "Iterate through".
- "Break" inside "Repeat 1 times" skips the rest of that block, and the loop around it goes on.
- Leaving two loops with a counter variable works. The variable is 0 again afterwards.
- "Iterate through" doesn't follow the order in which entries were added. A table that got `x` and then `y` gave `y` first.
- A nested "Iterate through" clears the outer loop's `{l!index}`, which is empty after the inner loop. A variable it was copied to keeps its value.
- A "Repeat" inside "Iterate through" leaves `{l!index}` alone.
- "Repeat forever" without a "Wait" doesn't hold up other cards. A second card kept logging every second, and button presses still worked. The loop only contained one "Set" block, so this doesn't show how a heavier one affects speed.

## Functions as values

- "Set entry ... to function" (block 131) fails with "Function not found", even if the function exists.
- "Run function" with a name from a variable, such as `{l!f}`, fails with "Function not found" too.
- An error inside a function ends that function, which then returns null. The caller goes on.
- "Run function" with null fails with "Invalid argument #1".

So functions can't be stored, returned or passed around. Whether a stored function could be run isn't known, as storing it already fails. Run the script below again if CatWeb fixes that.

## Not tested

These come from the unofficial [catweb-docs](https://github.com/Mailo037/catweb-docs/blob/main/game/JSONScript.md):

- An event can have at most 360 actions.
- "If greater" and "If lower" count text and null as `0`.
- Roblox's text filter can censor words in variable names, but not numbers.

It also says that "Repeat forever" needs a "Wait" or it can freeze the page, which didn't happen in the test above.

"Delete variable" (block 96) should make a variable null, but this hasn't been tested either.

## Test scripts

Compile these with `lync`, import the JSON into a site and look at the console.

<details>
<summary>Null, comparing and loops</summary>

```js
on loaded {
  #0(#"Log", "START");
  #54(#"Create table", "l!t");
  #55(#"Set entry", "a", #"of", "l!t", #"to", "hello");
  #11(#"Set", "l!r", #"to", "old");
  #56(#"Get entry", "missing", #"of", "l!t", #"→", "l!r");
  #92(#"If", "l!r", #"exists");
  #0(#"Log", "N1 exists after missing key: yes");
  #112(#"else");
  #0(#"Log", "N1 exists after missing key: no");
  #25(#"end");
  #0(#"Log", "N2 value after missing key: [{l!r}]");
  #18(#"If", "{l!r}", #"is equal to", "");
  #0(#"Log", "N3 equals empty text: yes");
  #112(#"else");
  #0(#"Log", "N3 equals empty text: no");
  #25(#"end");
  #18(#"If", "{l!r}", #"is equal to", "{l!never}");
  #0(#"Log", "N4 equals a variable never set: yes");
  #112(#"else");
  #0(#"Log", "N4 equals a variable never set: no");
  #25(#"end");
  #18(#"If", "{l!r}", #"is equal to", "null");
  #0(#"Log", "N5 equals text null: yes");
  #112(#"else");
  #0(#"Log", "N5 equals text null: no");
  #25(#"end");
  #18(#"If", "{l!r}", #"is equal to", "nil");
  #0(#"Log", "N6 equals text nil: yes");
  #112(#"else");
  #0(#"Log", "N6 equals text nil: no");
  #25(#"end");
  #56(#"Get entry", "a", #"of", "l!t", #"→", "l!g");
  #92(#"If", "l!g", #"exists");
  #0(#"Log", "N7 exists after good key: yes");
  #112(#"else");
  #0(#"Log", "N7 exists after good key: no");
  #25(#"end");
  #11(#"Set", "l!e", #"to", "");
  #92(#"If", "l!e", #"exists");
  #0(#"Log", "N8 empty text exists: yes");
  #112(#"else");
  #0(#"Log", "N8 empty text exists: no");
  #25(#"end");
  #11(#"Set", "l!c", #"to", "{l!r}");
  #92(#"If", "l!c", #"exists");
  #0(#"Log", "N9 exists after copying null: yes");
  #112(#"else");
  #0(#"Log", "N9 exists after copying null: no");
  #25(#"end");
  #18(#"If", "{l!r}", #"is equal to", "true");
  #0(#"Log", "N10 null equals true: yes");
  #112(#"else");
  #0(#"Log", "N10 null equals true: no");
  #25(#"end");
  #22(#"Repeat", 3, #"times");
  #0(#"Log", "B1 pass");
  #22(#"Repeat", 1, #"times");
  #18(#"If", "a", #"is equal to", "a");
  #24(#"Break");
  #25(#"end");
  #0(#"Log", "B1 WRONG");
  #25(#"end");
  #0(#"Log", "B1 after wrapper");
  #25(#"end");
  #11(#"Set", "l!1", #"to", "0");
  #22(#"Repeat", 3, #"times");
  #0(#"Log", "B2 outer");
  #22(#"Repeat", 3, #"times");
  #11(#"Set", "l!1", #"to", "1");
  #24(#"Break");
  #25(#"end");
  #20(#"If", "{l!1}", #"is greater than", "0");
  #13(#"Decrease", "l!1", #"by", 1);
  #24(#"Break");
  #25(#"end");
  #0(#"Log", "B2 WRONG");
  #25(#"end");
  #0(#"Log", "B2 counter: {l!1}");
  #54(#"Create table", "l!p");
  #55(#"Set entry", "x", #"of", "l!p", #"to", "1");
  #55(#"Set entry", "y", #"of", "l!p", #"to", "2");
  #113(#"Iterate through", "l!p", #"({l!index},{l!value})");
  #0(#"Log", "I1 pass");
  #24(#"Break");
  #25(#"end");
  #113(#"Iterate through", "l!p", #"({l!index},{l!value})");
  #11(#"Set", "l!2", #"to", "{l!index}");
  #113(#"Iterate through", "l!t", #"({l!index},{l!value})");
  #0(#"Log", "I2 inner {l!index}={l!value}");
  #25(#"end");
  #0(#"Log", "I2 outer index [{l!index}] copy [{l!2}]");
  #25(#"end");
  #113(#"Iterate through", "l!p", #"({l!index},{l!value})");
  #22(#"Repeat", 1, #"times");
  #0(#"Log", "I3 in repeat [{l!index}]");
  #25(#"end");
  #0(#"Log", "I3 after repeat [{l!index}]");
  #25(#"end");
  #11(#"Set", "l!f", #"to", "false");
  #45(#"If", "l!f", #"OR", "l!f");
  #0(#"Log", "F1 text false in OR: true");
  #112(#"else");
  #0(#"Log", "F1 text false in OR: false");
  #25(#"end");
  #18(#"If", "5", #"is equal to", "5.0");
  #0(#"Log", "F2 5 equals 5.0: yes");
  #112(#"else");
  #0(#"Log", "F2 5 equals 5.0: no");
  #25(#"end");
  #0(#"Log", "DONE");
}
```

</details>

<details>
<summary>Loop without a "Wait"</summary>

The test also had a card that logged "C: click" when a button was pressed, added in the editor.

```js
on loaded {
  #0(#"Log", "A: loop starts");
  #23(#"Repeat forever");
  #11(#"Set", "l!x", #"to", "1");
  #25(#"end");
}

on loaded {
  #23(#"Repeat forever");
  #0(#"Log", "B: tick");
  #3(#"Wait", 1, #"seconds");
  #25(#"end");
}
```

</details>

<details>
<summary>Functions as values</summary>

If `hello ran` shows up in the console, functions can be used as values after all.

```js
function hello(unused) {
  #0(#"Log", "hello ran");
}

function give(unused) {
  #54(#"Create table", "l!t");
  #131(#"Set entry", "fn", #"of", "l!t", #"to", "hello");
  #56(#"Get entry", "fn", #"of", "l!t", #"→", "l!f");
  #115(#"Return", "{l!f}");
}

on loaded {
  #0(#"Log", "G1 stored, run {l!f}: start");
  #54(#"Create table", "l!t");
  #131(#"Set entry", "fn", #"of", "l!t", #"to", "hello");
  #56(#"Get entry", "fn", #"of", "l!t", #"→", "l!f");
  #92(#"If", "l!f", #"exists");
  #0(#"Log", "G1: has a value [{l!f}]");
  #112(#"else");
  #0(#"Log", "G1: null");
  #25(#"end");
  #132(#"Run function", "{l!f}", "-", #"→", "l!r");
  #0(#"Log", "G1 stored, run {l!f}: end");
}

on loaded {
  #0(#"Log", "G2 stored, run l!f: start");
  #54(#"Create table", "l!t");
  #131(#"Set entry", "fn", #"of", "l!t", #"to", "hello");
  #56(#"Get entry", "fn", #"of", "l!t", #"→", "l!f");
  #132(#"Run function", "l!f", "-", #"→", "l!r");
  #0(#"Log", "G2 stored, run l!f: end");
}

on loaded {
  #0(#"Log", "G3 returned, run {l!f}: start");
  #132(#"Run function", "give", "-", #"→", "l!f");
  #92(#"If", "l!f", #"exists");
  #0(#"Log", "G3: has a value [{l!f}]");
  #112(#"else");
  #0(#"Log", "G3: null");
  #25(#"end");
  #132(#"Run function", "{l!f}", "-", #"→", "l!r");
  #0(#"Log", "G3 returned, run {l!f}: end");
}

on loaded {
  #0(#"Log", "G4 name as text: start");
  #11(#"Set", "l!f", #"to", "hello");
  #132(#"Run function", "{l!f}", "-", #"→", "l!r");
  #0(#"Log", "G4 name as text: end");
}
```

</details>
