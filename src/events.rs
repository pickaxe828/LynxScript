//! The events that `on` blocks can handle, independent of how they are compiled.

/// What is written before the dot in `on target.event`.
#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum Target {
  /// The event happens on its own: `on loaded`.
  None,
  /// A UI object: `on TestButton.pressed`.
  UIObject,
  /// One key of the keyboard: `on key("E").pressed`.
  Key,
  /// The whole keyboard: `on key.pressed(name)`.
  AnyKey,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Event {
  /// Name in LynxScript, without the target.
  pub name: &'static str,
  /// ID of the CatWeb card.
  pub id: &'static str,
  pub target: Target,
  /// Values the event provides, in the order that event parameters are matched to them.
  pub parameters: &'static [Parameter],
}

#[derive(Debug, PartialEq, Eq)]
pub struct Parameter {
  /// Name that describes the value to script authors.
  pub name: &'static str,
  /// Fixed name of the variable in which CatWeb provides the value.
  pub variable: &'static str,
}

const fn event(
  name: &'static str,
  id: &'static str,
  target: Target,
  parameters: &'static [Parameter],
) -> Event {
  Event {
    name,
    id,
    target,
    parameters,
  }
}

const fn parameter(name: &'static str, variable: &'static str) -> Parameter {
  Parameter { name, variable }
}

pub static EVENTS: &[Event] = &[
  event("pressed", "1", Target::UIObject, &[]),
  event("rightClicked", "13", Target::UIObject, &[]),
  event("mouseEntered", "3", Target::UIObject, &[]),
  event("mouseLeft", "5", Target::UIObject, &[]),
  event("mouseDown", "11", Target::UIObject, &[]),
  event("mouseUp", "12", Target::UIObject, &[]),
  event("changed", "10", Target::UIObject, &[]),
  event("submitted", "8", Target::UIObject, &[]),
  event("bought", "7", Target::UIObject, &[]),
  event("loaded", "0", Target::None, &[]),
  event(
    "message",
    "9",
    Target::None,
    &[
      parameter("content", "messageContent"),
      parameter("senderId", "messageSenderId"),
      parameter("senderName", "messageSenderName"),
    ],
  ),
  // The variable names of `crossSiteMessage` and `donation` haven't been tested in CatWeb yet
  event(
    "crossSiteMessage",
    "14",
    Target::None,
    &[
      parameter("domain", "sourceDomain"),
      parameter("content", "messageContent"),
      parameter("senderId", "messageSenderId"),
      parameter("senderName", "messageSenderName"),
    ],
  ),
  event(
    "donation",
    "15",
    Target::None,
    &[
      parameter("identifier", "identifier"),
      parameter("amount", "robuxAmount"),
      parameter("purchasedNow", "purchasedNow"),
    ],
  ),
  event("pressed", "2", Target::Key, &[]),
  event("pressed", "16", Target::AnyKey, &[parameter("name", "key")]),
];

/// Find the event with a name that belongs to a kind of target.
pub fn find(name: &str, target: Target) -> Option<&'static Event> {
  EVENTS
    .iter()
    .find(|event| event.name == name && event.target == target)
}

/// Find an event like `find`, or return an error that explains what to write instead.
pub fn find_or_explain(name: &str, target: Target) -> Result<&'static Event, anyhow::Error> {
  if let Some(event) = find(name, target) {
    return Ok(event);
  }
  if target == Target::None && EVENTS.iter().any(|event| event.name == name) {
    anyhow::bail!("`{name}` needs a target, like `on TestButton.{name}`");
  }
  if find(name, Target::None).is_some() {
    anyhow::bail!("`{name}` doesn't have a target, use `on {name}`");
  }

  let expected: Vec<_> = EVENTS
    .iter()
    .filter(|event| event.target == target)
    .map(|event| format!("`{}`", event.name))
    .collect();
  let expected = match expected.as_slice() {
    [others @ .., last] if !others.is_empty() => format!("{} or {last}", others.join(", ")),
    _ => expected.join(""),
  };
  anyhow::bail!("Unknown event `{name}`, expected {expected}")
}
