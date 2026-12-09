# Report anything on screen: Swarm's key, a pin, an issue for an agent

The user works in many tools at once: Swarm, Desk, Brain, a game in a
browser, a Blender window. When something there is wrong or wanted, getting
it to an agent took a detour: switch to a terminal, describe the place in
words ("the third slot in the inventory, its label"), maybe save a screenshot
and say where it is. Most small things never got reported, and the ones that
did came without the picture that would have made them clear.

Ahjo's apps already had a report of their own (Ctrl+Shift+R, ahjo-l98.4): it
captures the app's window, saves the picture on the project's node and files
a Bead with the page, panels, builds and focused session. It only knows
Ahjo's own windows, and it cannot point at a spot.

This decision makes reporting work over anything on screen, and lets the user
point. Settled with the user in ahjo-59sb on 2026-12-04, after he
tried the prototype (desk AH66,
`/srv/data/ahjo-desk/evidence/ahjo-59sb/prototype/index.html`), and revised
with him on 2026-12-08 after he used the in-app half: a report is logged in
seconds and needs no project, one key opens it everywhere, and the raven is
a character.

## Decision

- **Swarm owns one global key.** While Swarm runs, it registers a key with
  the operating system that works whichever window is in front:
  Ctrl+Shift+F12 unless the user's settings name another. Every other
  Ctrl+Shift letter belongs to the apps' own chords (`ARCHITECTURE.md`,
  Keys), and Win and Alt keys belong to Windows and the terminal. When
  another program already holds the key, Swarm says so in its status line
  and in Settings, where the user picks another; it never fails silently.
  Swarm releases the key when it quits.
- **It lives in Swarm, not in a program of its own.** Swarm is open whenever
  the user works, and it already has everything a report needs: the link to
  the nodes, their projects, the capture, the report box, install and
  Update. A separate always-on program would need all of that again. The
  cost: no key while Swarm is closed or hung, which is when a report about
  Swarm itself is most wanted. If that bites, the capture moves out into a
  small program that hands the picture to Swarm; nothing here prevents it.
  Brain and Desk register no global key; Swarm's reaches their windows as
  it reaches any other.
- **One key.** Ctrl+Shift+F12 is the only key that opens a report, inside
  Swarm's own window too. It is pressed seldom, so it may be out of the
  way; Ctrl+Shift+R is no longer a chord.
- **The key freezes the screen first.** Before anything draws, Swarm
  captures the monitor under the pointer and notes the window in front and
  the window under the pointer (its title and program). Then it opens report
  mode: a borderless window over that whole monitor, always on top, showing
  the frozen picture a shade darker with a light edge, so the user sees at
  once that the screen is held and nothing under it will take a click.
  Escape at any point gives the screen back untouched.
- **The user points.** A click drops a pin on a spot, a drag marks an area.
  Huginn lands beside the first pin: the forge's raven flies out and takes
  what was seen back to the agents (`DESIGN.md`, Look and feel). He is a
  character, not a mark: drawn artwork in a few poses (flying in, perched,
  leaving with the report), with a short motion when he lands and when he
  leaves, and he reads clearly at about 80 px over any screenshot. He is
  of forged iron, his beak and wing tips still hot when he lands; they cool
  while the user writes and the heat is back when he flies off (desk AH95). The
  pins and the box stay plain, so the picture stays readable. A later
  click adds another pin, numbered; a pin drags to move and a right click
  removes it. A pin never covers what it marks: a ring around the spot, its
  number and the raven outside it. Before the first pin, the window under
  the pointer shows its outline and the project it would go to.
- **The report box opens where the user is.** Beside the first pin, never in the
  screen's centre (`interface-taste`, popups appear where the user already
  is). It holds one text field and one quiet line under it, nothing else.
  Enter files, Shift+Enter starts a new line, Escape leaves. The text is
  optional: a pin alone can be filed. The picture always goes along; the
  only readers are the user's own agents on his own node.
- **A report needs no project.** The user is doing something else when he
  meets a bug or an annoyance; he logs it and moves on without deciding
  whose it is. The line under the text says where the report goes: a
  guessed project with where the guess came from ("to Korpi, from Korpi —
  Google Chrome"), or "unsorted". A click on it opens the project list.
- **The guess.** Each project's name and folder are matched against the
  pinned window's title and program, as `ahjo project search` matches a
  fragment. One match is taken; none or several leave the report unsorted.
  A report never falls back to a parent project's store
  (`/srv/AGENTS.md`, Work state).
- **Every report is kept whole on the node.** A store of its own holds one
  folder per report: the picture, the crops and a file of facts (pins,
  windows, text, time, the project if one was named). Nothing in it is
  edited afterwards. A report with a project gets its Bead at once, and the
  Bead names the folder; an unsorted one has no Bead until someone knows
  whose it is.
- **Unsorted reports are sorted by an agent.** Athena takes them at her
  gate, files each in the project it belongs to and brings the user only
  those she cannot place. Attention shows how many are unsorted, so none
  hides. No new timer.
- **What an agent gets.** The Bead, in the chosen project's store, carries:
  the monitor's picture with every pin drawn on it; a crop around each pin,
  clean, since a model reads a close crop better than a spot on a whole
  screen; each pin's position and size in the picture's pixels; the windows
  the pins are on (title, program); and the time. When a pin is on an Ahjo
  window, that app's own evidence comes too, as today: page, panel, open
  surfaces, builds and the focused session's last lines. Pictures are saved
  on the project's node as the report saves them now, and the Bead names
  their paths.
- **Filing hands it on and lets go.** Filing closes report mode at once and
  Huginn flies off with it; the status line says "Filed korpi-wy60" with
  Show. Filing does not start an agent. The Bead joins the project's work
  like any other, and its lead takes it up. Starting an agent on it at once
  is a later choice, not part of this.
- **Platforms.** Windows first, since that is where the user works:
  `RegisterHotKey` for the key, the desktop duplication or `BitBlt` of the
  monitor for the picture. On X11 the same with `XGrabKey` and the root
  window's image. Wayland lets no program take a global key or read the
  screen; there Settings says the key is not available, and the same key
  inside Swarm's window still opens a report over that window.

## What this changes

- The kit gains one element: **a pin layer**, a frozen picture filling a
  window of its own over one monitor, with pins and areas on it and a report box
  placed beside the first. Swarm's report uses it. It is a new interaction shape, which is why it is an ADR.
- `ARCHITECTURE.md`, Keys, names the global key as the one key Ahjo takes
  outside its own windows. Window evidence grows from "the app's window" to
  "the monitor, its windows and the pins".
- The report Bead's text gains the pins and the windows; its existing
  evidence stays as it is.
- The node gains a store of reports, the first data a report writes before
  any Bead exists.

## Not chosen

- **A separate always-on program** for the key and capture: works when Swarm
  is closed, but duplicates the node link, projects, report box, install and
  updates for one key. Kept as the way out if Swarm's being closed or hung
  turns out to matter.
- **Capturing only the window pinned.** Less of the screen goes into the
  report, but a report is often about two windows at once (a game and the
  agent that built it), and the user's own agents are the only readers.
  The Remove on the evidence line leaves the picture out when the screen
  holds something that should not go.
- **Windows' own Snipping Tool, then paste.** No pins, no project, no window
  facts, and three steps instead of one.
- **Dispatching an agent on every report.** Many half-understood fixes in
  parallel; the lead decides when a report is worth an agent.
