//! Names of the keyboard's keys, which CatWeb spells like Roblox's `KeyCode`.

/// Every key of the keyboard in <https://create.roblox.com/docs/reference/engine/enums/KeyCode>,
/// except for `World0` to `World95`. Left out are the names for gamepads, mice and touch screens.
#[rustfmt::skip]
const NAMES: &[&str] = &[
  "A", "B", "C", "D", "E", "F", "G", "H", "I", "J", "K", "L", "M",
  "N", "O", "P", "Q", "R", "S", "T", "U", "V", "W", "X", "Y", "Z",
  "Zero", "One", "Two", "Three", "Four", "Five", "Six", "Seven", "Eight", "Nine",
  "F1", "F2", "F3", "F4", "F5", "F6", "F7", "F8", "F9", "F10", "F11", "F12", "F13", "F14", "F15",
  "Backspace", "Tab", "Clear", "Return", "Pause", "Escape", "Space", "Delete",
  "QuotedDouble", "Hash", "Dollar", "Percent", "Ampersand", "Quote", "LeftParenthesis",
  "RightParenthesis", "Asterisk", "Plus", "Comma", "Minus", "Period", "Slash", "Colon",
  "Semicolon", "LessThan", "Equals", "GreaterThan", "Question", "At", "LeftBracket", "BackSlash",
  "RightBracket", "Caret", "Underscore", "Backquote", "LeftCurly", "Pipe", "RightCurly", "Tilde",
  "KeypadZero", "KeypadOne", "KeypadTwo", "KeypadThree", "KeypadFour", "KeypadFive", "KeypadSix",
  "KeypadSeven", "KeypadEight", "KeypadNine", "KeypadPeriod", "KeypadDivide", "KeypadMultiply",
  "KeypadMinus", "KeypadPlus", "KeypadEnter", "KeypadEquals",
  "Up", "Down", "Right", "Left", "Insert", "Home", "End", "PageUp", "PageDown",
  "NumLock", "CapsLock", "ScrollLock", "RightShift", "LeftShift", "RightControl", "LeftControl",
  "RightAlt", "LeftAlt", "RightMeta", "LeftMeta", "LeftSuper", "RightSuper",
  "Mode", "Compose", "Help", "Print", "SysReq", "Break", "Menu", "Power", "Euro", "Undo",
];

/// Other ways to write a key, in lowercase, and its name in Roblox.
#[rustfmt::skip]
const ALIASES: &[(&str, &str)] = &[
  ("0", "Zero"), ("1", "One"), ("2", "Two"), ("3", "Three"), ("4", "Four"),
  ("5", "Five"), ("6", "Six"), ("7", "Seven"), ("8", "Eight"), ("9", "Nine"),
  (" ", "Space"), ("#", "Hash"), ("$", "Dollar"), ("%", "Percent"), ("&", "Ampersand"),
  ("'", "Quote"), ("(", "LeftParenthesis"), (")", "RightParenthesis"), ("*", "Asterisk"),
  ("+", "Plus"), (",", "Comma"), ("-", "Minus"), (".", "Period"), ("/", "Slash"),
  (":", "Colon"), (";", "Semicolon"), ("<", "LessThan"), ("=", "Equals"), (">", "GreaterThan"),
  ("?", "Question"), ("@", "At"), ("[", "LeftBracket"), ("\\", "BackSlash"),
  ("]", "RightBracket"), ("^", "Caret"), ("_", "Underscore"), ("`", "Backquote"),
  ("{", "LeftCurly"), ("|", "Pipe"), ("}", "RightCurly"), ("~", "Tilde"),
  ("enter", "Return"), ("esc", "Escape"), ("del", "Delete"), ("spacebar", "Space"),
  ("shift", "LeftShift"), ("ctrl", "LeftControl"), ("control", "LeftControl"),
  ("alt", "LeftAlt"),
  ("arrowup", "Up"), ("arrowdown", "Down"), ("arrowleft", "Left"), ("arrowright", "Right"),
];

/// Whether a name is in Roblox's `KeyCode` as a key of the keyboard.
pub fn is_known(name: &str) -> bool {
  let is_world_key = || {
    let number = name.strip_prefix("World")?;
    // Compared as text, so that `World01` or `World+1` don't count
    (0..=95).find(|key: &u8| key.to_string() == number)
  };
  NAMES.contains(&name) || is_world_key().is_some()
}

/// Guess which key an unknown name stands for.
pub fn suggest(name: &str) -> Option<&'static str> {
  let alias = ALIASES
    .iter()
    .find(|(alias, _)| alias.eq_ignore_ascii_case(name))
    .map(|(_, key)| *key);
  alias.or_else(|| {
    NAMES
      .iter()
      .copied()
      .find(|key| key.eq_ignore_ascii_case(name))
  })
}
