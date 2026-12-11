# Report anything on screen from Swarm

While Swarm runs on Windows, it registers one global key with the system
(`bin/ahjo-swarm/src/global_key.rs`). The key freezes the monitor under the
pointer before anything draws, and opens the pin layer over it
(`kit/app-kit/src/pin_layer.rs`), where the user points at what the report is
about and writes a line. The node keeps each report whole, its picture when
it has one and its facts, before any issue exists
(`areas/issue/node/src/reports.rs`), so a report
needs no project when it is made and is filed into a project's store when
someone knows whose it is.

We chose to keep the key and the capture in Swarm because Swarm is open
whenever the user works and already has what a report needs: the link to the
nodes, their projects and Update. We chose to keep reports before issues so
the user can log what they saw in seconds and move on.

## Considered options

- **A separate always-on program for the key and the capture.** It would work
  while Swarm is closed or hung, which is when a report about Swarm is most
  wanted, but it would duplicate the node link, projects, install and
  updates. It stays the way out if that cost turns out to matter.
- **Capturing only the window pointed at.** A report is often about two
  windows at once, and the user's own agents are its only readers.
- **The system's screenshot tool, then paste.** No pins, no project, no
  window facts, and more steps.
- **Starting an agent on every report.** A project's lead decides when a
  report is worth an agent.

## Consequences

- Global reporting depends on Swarm running. Ahjo Brain and Ahjo Desk
  register no key of their own.
- The kit has a pin layer, a frozen picture in a window of its own.
