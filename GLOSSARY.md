# Ahjo

The words Ahjo uses, for all three apps: Swarm, Brain and Desk. One word means
one thing, everywhere: in a command, in a saved file and on the screen. Words
under _Avoid_ are old names; do not use them.

## Relays

**Relay**:
A plan of work for agents: steps, gates, limits and ends, saved as one file.
_Avoid_: mission, board, flow

**Card**:
Anything on a relay's board: an input, a step, a gate, a limit or an end.
_Avoid_: node

**Step**:
One piece of a relay's work. Agents sitting in its seats do it, or, in a
command step, one command.
_Avoid_: formation (for the step itself), node

**Command step**:
A step with no seat that runs one command line in its folder; what it printed
and its exit code are its output.
_Avoid_: script step, shell step

**Seat**:
A place in a step where one agent sits, with a harness, a model and an effort,
or a saved agent that brings them.
_Avoid_: slot

**Lead seat**:
The seat whose agent leads the others in an orchestrated step.
_Avoid_: controller

**Formation**:
How a step's seats work together: one agent alone (solo), agents side by side
(peer), or one agent leading others (orchestrated).
_Avoid_: type

**Gate**:
A check between steps that passes or fails what a step made, or picks the
best of what several steps made side by side. You, a judge agent or a code
check decides; only you or a judge can pick.

**Judge**:
A gate kind: an agent that judges what a step made.
_Avoid_: step (as a gate kind)

**Wire**:
A line on a relay's board that carries what one card makes to the next.
_Avoid_: connection

**Comment**:
A remark on a relay, a card, a step's seat or port, or a wire that asks for
a change (kind `change`).
It stays open until a reply resolves it with what was done; a later reply
opens it again. Several can sit on one thing, each resolved on its own.
_Avoid_: note, thread

**Annotation**:
A remark on a relay, a card, a step's seat or port, or a wire that explains
its shape (kind `annotation`), such as what the relay is for. It is never open.
_Avoid_: note, intent note

**Reply**:
One thing said in a comment or annotation, the first being the remark itself.
It belongs to whoever wrote it.
_Avoid_: entry

**Run**:
One time a relay is carried out.

**Attempt**:
One try at a step within a run. A step that fails its gate can try again;
a limit caps how many attempts it gets.
_Avoid_: round

**Reason**:
The words you give when you approve, pick, stop or resume something.
_Avoid_: response

## Agents and where they run

**Agent**:
A model at work in a harness.
_Avoid_: bot, persona, role

**Saved agent**:
An agent setup kept for reuse: its instructions, harness, model, effort and
its track record. One file, `agents/<id>.toml`; a seat names one. `ahjo agent`
makes and changes them.
_Avoid_: agent (for the setup), profile, role, character

**Track record**:
How a saved agent has done, in plain entries that agents and the user write:
when, by whom and what.
_Avoid_: notes (for this)

**Harness**:
The program an agent runs in, such as Claude Code, Codex, Grok Build or
Antigravity, and the files in a folder that shape it.

**Session**:
A tmux session. During a run, a seat's agent works in one. `session launch`
starts one, with a brief when an agent is to work in it; `session show` says
where the agent in any session is, and `session reply` answers it.
_Avoid_: session stem, handoff (for launching or following an agent; a handoff
is a note on an issue)

**Node**:
A machine running Ahjo. Nothing else is called a node.
_Avoid_: device

**Environment**:
Which system of a node a session runs in: Linux, WSL or Windows. A step
names the node it runs on as `<node>/<environment>`.
_Avoid_: device, place, home

## Work

**Issue**:
A Beads or GitHub issue: something to be done. A step works on one; the
Issues page lists them.
_Avoid_: work, work item, task

**Scheduled prompt**:
A prompt sent into sessions on a timer.
_Avoid_: task (on its own)

**Scheduled send**:
One time a scheduled prompt is pasted into its sessions, when its time
comes or at `scheduled send`.
_Avoid_: run (for this)

## On screen

**Panel**:
The one column at the edge of the window. What a page opens next to itself
stands there.
_Avoid_: dock, drawer, side panel, edge panel, beside view, view beside, beside panel

**Side section**:
A page's part of the left column, which is on every page. Sessions' list is
one, shown on every page.
_Avoid_: side panel

**Popup**:
A small menu, question or form that opens next to what you clicked and closes
with Escape.
_Avoid_: popover

**Layer**:
Something that covers the whole page or window for a moment, such as Overview,
Peek or a rename, and closes with Escape.
_Avoid_: overlay

**Peek**:
A session's terminal laid over the page, usable as in its own window.

**Overview**:
A layer showing every session as a card with its screen.

**Beside**:
Next to something without covering it.

**Web page**:
A `.html` file in Files, shown running rather than as text, with its source a
switch away. It loads only from the folder it was opened in.
_Avoid_: preview, prototype view

**Send**:
Send to Session: handing a reference and a note to one or more sessions, from
the panel.
_Avoid_: drawer, Send drawer
