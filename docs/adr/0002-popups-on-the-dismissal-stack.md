# Popups on the dismissal stack, beside what was clicked

Every menu, confirm and small form a page opens over itself is a popup on the
window's one dismissal stack (`Host::popup`, `kit/app-kit/src/popup`). The
shell places it against what it came from, closes the top surface on Escape,
decides what a press outside does, and puts the keyboard back when it closes
(`frame::settle`). Pages give up their own placement and dismissal in
exchange for surfaces that close in order and return the keyboard the same
way on every page and in all three apps.

We chose this because each page handled Escape, outside presses and the
keyboard in its own way, and they disagreed most when surfaces overlapped.
Anchoring a popup at its source keeps the eye and hand where they were, and
its place says what it acts on (`DESIGN.md`, Act where it is).

## Considered options

- **Popups each page places and dismisses itself.** We had this, with an
  anchored popup kept off the stack, and dropped it for the reasons above.
- **Centred dialogs.** Kept only for a decision about the whole window, such
  as the close guard.

## Consequences

- Escape closes only the top surface. A layer whose content needs Escape
  keeps it (`Layer::keeps_escape`): Peek gives plain Escape to the session's
  program and closes on Shift+Escape. A popup may refuse to close for now
  (`Popup::may_close`), such as one holding a draft.
- Since Escape is not the only way to close, every surface that opens shows
  the one close control (`kit::close`), except a menu or a confirm (Escape or
  a press outside lets it go, and its rows are all it shows), an edit in
  place (Enter and Escape settle it) and a toast (it fades and takes no
  action).
- A press outside never reaches what is under the popup.
