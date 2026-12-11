# Security

This file is Ahjo's trust model: whom a node acts for, where its guards
stand, and what it does not defend against. A review holds the code to it.

## Whom a node acts for

**A node acts for one user, and everything that reaches it acts as that
user.** Swarm adds no logins, no per-user checks and no permission checks of
its own (`VISION.md`, No permissions inside Swarm). An agent has the access
it already has on the machine. A remote tool set runs every command as the
user.

So the guards stand at the edges: who can reach the node, what a remote
client can run, and what the user is told.

## Who can reach a node

- **Every request passes the trust check** (`kit/node-kit/src/serve/trust.rs`),
  on every HTTP route and socket upgrade. `Host` must name this node: an IP
  literal, `localhost` or one of its own names, which defeats DNS rebinding.
  A present `Origin` must name the same host and port as `Host`, so a page
  from another site cannot drive the node. A client that sends no `Origin`
  is not a browser and passes.
- **There is no public endpoint.** The node refuses, on every route, a
  request that Tailscale Funnel brought from the public internet. A
  Cloudflare tunnel is not Funnel: whom it lets through is Cloudflare
  Access's decision.
- **Tunnels reach only the connectors' door.** A remote connector's tunnel
  reaches the node at a second loopback listener (`[node] connectors`),
  never at the node's own port. The door serves the tool sets and nothing
  else.

## What a remote client can run

- **A connector's reach is its tool set's list.** Each write a connector can
  make is a tool of its own, named in the set (`bin/ahjo/src/lib.rs`,
  `CONNECTOR_TOOLS`). No connector's set has `swarm_change`, so a chat that
  reads an injected page cannot turn it into an arbitrary change.
- **The client confirms changes.** Each command declares its effect, and its
  MCP tool carries it. A client such as ChatGPT asks the user before it runs
  a tool not marked read-only, so a command marked as a read must only read.
  `bin/ahjo/tests/effects.txt` is the reviewed list.
- **A chat's words are marked.** A connector's set starts a launch's brief
  and a reply's text with a line naming the connector and the call, so an
  agent can tell what came from a chat from what the user typed.

## What the user is told

- **Every call through the door is recorded**, reads too, with its arguments,
  whole and append-only, in `connector-calls.jsonl` in the node's folder
  (`kit/node-kit/src/mcp/notice.rs`).
- **A client never seen before is told at once**, on its first message, even
  a read: its set, its User-Agent's product and the Cloudflare Access user.
  This is what tells the user of a stolen connector credential used from
  another client.
- The user is also told of a write that could not be recorded, and of a call
  to a tool a set names in `alerts`. A change the user asks for in a chat is
  routine and is only recorded.

## Pages inside the app

- **A web page in Files never gets the node's origin.** It loads from the
  app's own scheme, one site per folder, confined to the folder it was opened
  in ([ADR 0006](docs/adr/0006-web-pages-run-in-a-web-view.md)).
- **A plugin's page has no authority over Ahjo.** It runs at its own
  program's origin and is told only the session in focus and the theme
  ([ADR 0007](docs/adr/0007-a-plugin-is-a-page-in-the-panel.md)).

## Credentials and builds

- **Ahjo holds no tracker token.** The node reads GitHub through `gh`, which
  holds the token (`areas/issue/node/src/issues/github.rs`).
- **The repository is public.** `deploy/` holds unit files, profiles and
  examples without secrets. The secrets, the real hostnames and the user's
  own tunnel config stay outside the repository.
- **Apps come from the user's own node.** A machine installs and updates the
  Windows apps from a node on the tailnet, and each file is checked against
  that node's manifest before it is put in place. Nothing is published.

## Not defended against

Anyone who reaches the node through the tailnet or Cloudflare Access acts as
the user. Ahjo does not defend against a compromised machine on the tailnet,
a stolen Access identity used from a client already seen, or an agent misusing
the access it has on the machine.
