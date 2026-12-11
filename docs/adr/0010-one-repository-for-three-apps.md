# One repository for three apps

Ahjo Swarm, Ahjo Brain and Ahjo Desk live in one repository and share one app
kit: theme, fonts, art and widgets. We chose this because the kit changes
often, and often together with an app. In separate repositories each such
change would need a kit release, a version bump in each app and a CI run for
each. One repository gives the three apps one theme, one check, one install
procedure and one Windows build.

The boundaries between them are still enforced: a standalone app uses the
app kit and area contracts and nothing of Swarm's shell or the node
(`ARCHITECTURE.md`, Rules the compiler holds).

## Considered options

- **A repository per app, with the kit versioned.** Rejected while the kit
  changes this often.

## When to revisit

Revisit when either is true:

1. a product gets users outside this machine, with its own release rhythm;
2. the kit has been stable long enough to version.
