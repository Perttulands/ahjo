# One saved agent, run in a harness

A saved agent is one record that holds an agent setup kept for reuse: its
instructions, harness, model, effort and track record
(`engine/relay-model/src/agent.rs`). It is one file per saved agent in the
node's folder, and a relay's seat names it by one id. A harness is the
program an agent runs in and what shapes it in a folder, which the harness
area owns. `GLOSSARY.md` and `/srv/GLOSSARY.md` hold the words.

We chose one record so that a setup's instructions, launch settings and
track record are edited and judged together, and so that a seat names its
setup by one id. This gives up instruction templates shared between setups
as records of their own.

## Considered options

- **Roles and characters**: a role held instructions, and a character was a
  named launch setup that named a role. We had this and merged them, because
  two ids for one launch made the setup ambiguous, and agents misread data
  whose field names mixed the two.

## Consequences

- Seats, relays and a run's frozen copy of a seat's setup refer to saved
  agents by id, so splitting the record again needs a stored-data upgrade
  (`engine/relays/src/agents_migration.rs`).
- The command noun is `agent`: every verb under it works on saved agents.
