# Agent and harness

Role, character and agent were three words for one idea, and "agents" also named
the area that set up the agent programs. An agent is a model at work in a
harness; the named setup kept for reuse is a saved agent, and how it has done
is its track record. A harness is the program an agent runs in. A measured
naming test showed that a misleading name makes agents misread the data.

## Decision

An **agent** is a model at work in a harness. A **saved agent** is an agent
setup kept for reuse: instructions, harness, model, effort and its **track
record**, plain entries on how it has done. It is one file, `agents/<id>.toml`
in the node's folder, made and improved with `ahjo agent
list|show|create|edit|delete`, and seats name a saved agent. The command noun
stays `agent`: it is the word an agent guesses, every verb under it works on
saved agents, and its help says so. A **harness** is the program an agent runs in (Claude Code, Codex, Pi,
Grok Build, Antigravity, Freehand) and what shapes it in a folder: instruction files,
skills, hooks and settings. That is the harness area (`areas/harness`,
`ahjo harness`, the Harness tab).
`GLOSSARY.md` holds these words.

## Why

The naming review of 2026-11-20 found three words for one idea:

- A role held only the instructions.
- A character was a saved setup that named a role.
- An "agent" was a worker whose session took its name.

The design in ahjo-biq records the idea as one good setup that is made, used and
improved. The review also measured what a misleading name costs. Shown a slot as
`agentId`/`agent`, none of five agents could say which field sets its session,
and two would have overwritten its role. With `roleId`/`agentName`, all five
were right. The program-setup area took the word harness, so that agent could
mean the reusable setup alone.

## What it replaced

On 2026-11-11 the Agents page moved into `areas/agents` (c9f638b5,
parvi-pnu.5), holding the setup of the agent programs and the roles library.
62ecad94 (11-14) made Agents the agent-setup page, with roles in a section. On
2026-11-20:

- 49be0c7d (ahjo-biq.17) renamed the setup area, its CLI noun and its MCP path
  to harness.
- 2cde8fd9 (ahjo-biq.18) merged the saved roles and characters into agent
  files. The upgrade wrote the seven built-in roles as starter agents.
- 14c37993 (ahjo-biq.19) staffed seats with agents.

48cd8f1f (11-22, ahjo-biq.34) put the Words table and the naming rules on
record. Retired: role and character, for an agent; agents, for the harness area.

## Amended 2026-12-01: saved agent and track record

The shared words settled on 2026-12-01 (desk AH24, `/srv/GLOSSARY.md`) took
**agent** back for the one at work, a model in a harness, as every other
project says it. Calling the setup an agent too made "the agent" mean both the
running session and the file it was started from. The setup became a **saved
agent**, and its notes became its **track record**, the design's word for how
it has done (ahjo-biq, section 5); the shared glossary keeps note for the
brain. The node's upgrade rewrites every saved agent file once, from
schema 1 (`notes`) to schema 2 (`track_record`), and a run's frozen copy of a
schema 1 file is read the same way (ahjo-biq.38.3).

## Amended 2026-12-10: Freehand

Freehand (`freehand`, Microsoft's open-source harness, signed in to the
ChatGPT plan) became a harness on desk AH90 (ahjo-d7we). Ahjo reads a
Freehand turn from the session's own journal,
`~/.freehand/sessions/<id>/log/journal.jsonl`, never from `transcript.json`,
which the model may rewrite. A turn ends at a reply with no command after it
once the session's `.state/meta.json` no longer says it runs; a model change
shows in the next response, an effort change in the session's `config.json`.
tmux names the program `python`, so the node takes a pane's foreground
process name from `/proc` when tmux names a Python interpreter.

Freehand is the default harness for OpenAI models (ahjo-d7we.3): it comes
before Codex wherever harnesses are offered, and the agents' skill tells them
to use it. Codex stays selectable, and saved agents and relays that name
Codex keep it until someone changes them.
