# One drag holds the pointer: the kit's `drag::Held`

Each drag in the apps (a scroll area's thumb, a grip, the Terminals divider
and selection, the Relays board, the issue chart, the pin layer, Brain's sky,
Desk's sheet and stage) held the pointer by its own copy of the same code:
listeners on the window for the move and the release, kept while a press
was held. The copies differed in what they got right. The grip followed the
pointer after a release the window never heard. The Relays board listened
for the release only over itself, so a card let go elsewhere went back
without a word. A terminal selection's scroll kept running after a lost
release. None could be tested except through its whole page (ahjo-c2hi,
architecture review of 2026-12-06). The measure for the choice was the
codebase that is easiest to change safely and to test (desk AH74).

## Decision

- **One module holds the pointer for every drag: `widgets::drag::Held`.**
  A press starts it with what the drag needs to know (`Held::start`). The
  owner calls `Held::follow` while it paints, every frame. From then on the
  drag hears every move of the pointer anywhere on the window, and nothing
  else hears those moves: the drag listens in the capture phase and stops
  them. It ends once.
- **A drag ends one way.** It ends where the button came up. When that
  release never arrives (focus taken away during the drag), it ends where
  the pointer was last seen, as soon as a move shows the button up, through
  the same `ended` as a release. Every owner writes one ending, and one test
  covers it. Cancelling a drag with Escape is not part of it until a drag
  needs it.
- **What starts a drag stays the press's.** A double click, the thumb or its
  track, a slop before a press counts as a drag, which of a board's things
  was pressed: these differ by drag, so the owner keeps them. What a move
  means is the owner's too; the module only says where the pointer is.
- **A press strip is placed from this frame.** What places a hitbox reads
  where its owner stands in the same frame and draws from that same
  reading, so what is seen is what a press takes. A text area that kept its
  box from its paint of the frame before broke this (fixed in 5f25aa3e).
- **Drags that carry a value stay GPUI's.** `on_drag` and `on_drop` move a
  value from one place to another (a session's tag, a file); that is a
  different gesture.

## Consequences

- The scroll thumb and the grip are built on it. The other drags move onto
  it in the Beads under ahjo-c2hi, and the layout check then refuses a
  release caught by hand on the window.
- With the divider on it, `kit::grip` can grow an axis and shares and take
  the Terminals divider's place, removing that exception from the layout
  check.
