# Architecture

This file says how Ahjo is built: its crates, the boundaries between them, and
the kit every app is made from. Read it before you decide where a change goes.

This repository holds Ahjo's three apps.

**Ahjo Swarm** is two binaries:

- `ahjo` is the node and the command line (CLI).
- `ahjo-swarm` is the native app. It talks to a node only over the node's
  WebSocket and HTTP interface.

**Standalone apps** have one purpose of their own. Each is a separate binary
built on the same app kit. They look like Swarm but do not use Swarm's shell.
There are two: Ahjo Brain and Ahjo Desk.

**Ahjo Brain** (`ahjo-brain`) shows the company brain as a night sky, with a
search, a reader and an editor.

The brain is a project of its own (`/srv/context-citadel`, the repository keeps
its old name): it owns the knowledge, its rules, and the one service that
writes it. Ahjo Brain and the brain area are its clients. They read the brain's
files and send every change to the brain service, and keep no knowledge rules
of their own (AH39).

Every MCP client sees one brain interface, the brain's own tools: ChatGPT
through the brain's own connector, Grok and Claude through Swarm's
`grok` and `claude` tool sets (and `assistant`, which they shared), which forwards the tools of the brain's MCP bridge as
the bridge lists them and defines no brain tool of its own (ctx-rxi).

- Brain reads the brain's files directly.
- Brain writes a page only through the brain service's write route. That route
  is the brain's one writer: it runs `brain check` and then commits.
- When another writer has changed a page in the meantime, Brain does not write
  over it without asking.
- Brain saves each user's note, daily notes included, through the same route
  into `knowledge/_inbox`, with its header filled in.
- Agents later file the user's notes from the inbox into the brain. When the
  user opens the inbox, Brain reads the brain's git history to show which of
  them agents filed, and where.
- Brain can read another machine's brain through that machine's node. The
  other machine is one of Swarm's nodes, or is named with `--from <node>`.
  That node's brain area lists its page files and returns their text.
- Brain keeps a copy of a remote brain in its cache. Each time its window comes
  forward, it fetches only what changed. It reads the copy as a read-only brain
  and sends searches to that node.

**Ahjo Desk** (`ahjo-desk`) is where agents publish and the user answers in
their own words and marks.

- Desk talks only to the decision desks' HTTP API (`/srv/desk`), never to a
  node.
- Desk keeps marks in the desk's one format.
- Desk wears each project's world around its asks (`DESIGN.md`): each desk
  declares it at `/api/world`, a whole theme (grounds, line, inks,
  selection, and its own light for action and focus), its faces, and a
  painting made for each place (`/api/world/painting/<place>`: the rail's
  tile, the answer's band, three slices for the list's rows, the stage at
  rest). The window wears the world of the ask in front by making it the
  app's theme while that ask is in front; the four state colours stay the
  theme's.
- Desk decodes H.264 video itself, so clips step frame by frame with nothing
  installed.
- On Windows, Desk renders a published page inside its own window, in the
  kit's web view (Kit), with its own marking script, marks and Comment mode.
- On Linux, Desk opens a published page in the browser, where the kit's web
  view cannot show.

```
areas/<area>/
    contract/   the area's wire types: requests, events, errors, and its frames. No I/O.
    node/       the node side: state, routes, commands
    app/        the app side: store and views
kit/
    core/       ids (node + local id), the error shape, the frame envelope and the node's own frames
    node-kit/   what a node area plugs into: events, config, registration
    app-kit/    what an app area plugs into: tokens, widgets (fields, a code editor),
                node link, Host and Page
    app-shell/  the app's shell: window chrome, tab bar, keys, view control
    testkit/    starts a node holding only the areas a test names
bin/
    ahjo/        the node and CLI: a list of areas, install and upgrade
    ahjo-swarm/  Swarm's native app: the shell in a window, and its list of pages
    ahjo-brain/  Ahjo Brain: the brain's sky, search and reader
    ahjo-desk/   Ahjo Desk: agents' asks answered in words and marks, over the desks' API
engine/         terminal engine, session holder, issue references, relay model and engine
```

Each directory under an area, `kit/`, `bin/` and `engine/` is one crate.

An app's package is named `ahjo-app-<name>`: `ahjo-app-swarm`, `ahjo-app-brain`
and `ahjo-app-desk`. The prefix is needed because `ahjo-brain` is already the
name of the brain area's node crate. The app's binary has the name the user
runs.

The areas are terminals, files, issue, brain, host, scheduled, harness,
relays, attention and plugins. Fleet is planned as an area after the first release.

- **Brain in Swarm.** The brain area appears in Swarm only as the Brain that
  Ctrl+Shift+B opens in the window's one panel, beside the terminals. A page without a
  tab provides it. The brain is read at length and edited in Ahjo Brain. The
  brain area's node side serves the `ahjo brain` commands and the panel.
  Its writes and removals go through the brain service too (`write`, and `delete`, a
  route no MCP tool has), naming the checkout the node reads; the service
  refuses a node whose checkout is not its own. The service's rules are the only
  ones for a change: it checks the base the editor read, refuses a removal
  while a page links to it, and refuses a page outside its collections, as
  the Brain app already lives with; the node passes its reason on. Without a
  brain service (`[brain].citadel`) the node only reads. `[brain].bridge`
  names the brain's MCP bridge, whose tools the `assistant` set forwards;
  the brain area's own commands are in no tool set.
- **Terminals.** The terminals area launches sessions and carries agent events.
  Every delivery into a pane (Send, `session send`, `session reply`, a
  launch's brief, and what other areas deliver through `Sessions`) passes
  through the hub, which writes text longer than a threshold to a file of
  its own in the node's `sends` folder and pastes one line naming it, its
  size and its lines. Send passes the user's threshold from Settings with
  each send; everything else uses `[terminals] send_file_above_kib` (16).
  A paste is never cut, and an agent's prompt never takes a pasted wall of
  text it may truncate or mangle. Each long send written removes those
  written more than `[terminals] keep_sends_days` (7) ago: no timer, as
  nothing needs them gone sooner, and a sweep that fails is logged without
  failing the send.
- **Attention.** The attention area has one command, `attention_show`, and no
  page: what needs attention across sessions, relay runs, scheduled prompts
  and issues, worked out when asked from those areas' list commands, run
  through the one API (One API). It keeps nothing, and names a part whose
  area is off, fails or does not answer in 5 s as unavailable.
- **Relays' conversations.** `run_read` (`ahjo run read`) tells what a
  seat's agent did in one attempt, read from its harness's own
  conversation (Claude Code's or Codex's file): its words in order, each
  with the actions it took under them, the file each read or changed and
  the change. The node reads only the files the run's ledger names when
  the seat took its brief (`seat_prompt_consumed`), only inside that
  harness's own folder, and only for a seat that ran on this node (another
  node's seat is told as being there); it parses them itself, so an app on
  another machine needs only the command, and the raw file opens in Files.
  A line it cannot read is counted in the answer, not dropped quietly.
  Nothing is copied into the run: a conversation runs to tens of megabytes
  (pictures, tool output) against a run's few hundred kilobytes, and how
  long a harness keeps it is the user's harness setting (Claude Code's
  `cleanupPeriodDays`). A file the harness has removed is told as gone.
- **Plugins.** The plugins area is Swarm's plugin point
  ([ADR 0007](docs/adr/0007-a-plugin-is-a-page-in-the-panel.md)). Its node
  side reads `[plugins]`, a table per plugin with the `page` it serves, and
  serves `plugin_list` and `plugin_open`, which shows a plugin through view
  control. Its app side is a page without a tab that owns Ctrl+Shift+U and shows the
  plugin's page in the panel, in the kit's web view from the plugin's own
  address as the app's computer reaches it (the browser on Linux), and tells the page two facts, each when it
  loads and when it changes: the session in focus
  (`SessionList::focused`) as `window.ahjo.session` and an `ahjo-session`
  event, and the theme (the kit's `Theme` global, read only: surfaces, text,
  type and the five meaning colours) as `window.ahjo.theme`, `--ahjo-…`
  variables on the document's root and an `ahjo-theme` event. Ahjo never
  starts or watches a plugin's program, and the page gets no way to call Ahjo.
- **Settings.** Settings is not an area. The shell's Settings page lists the
  settings that pages declare.

## Words

The words and what they mean are in `GLOSSARY.md`.

- A word keeps the same name in the CLI, in the stored file and on the screen.
  Only the casing changes, as in `issue_id` and `--issue-id`.
- New code, schema fields and command names use only glossary words. A test
  (`bin/ahjo/tests/words`) keeps the words under _Avoid_ out of the docs,
  skills, help, the MCP tools' descriptions, property names and enum values,
  and the strings of the apps, nodes, contracts and engine (not tests, nor
  the upgrade code that must name the old words); a word that keeps another
  sense has a rule there saying where it is still wrong. Rust names
  themselves are not read, only what an MCP schema makes of them. The shared
  glossary's words are kept beside it in `srv-glossary.txt`, so CI reads the
  same words, and it fails where `/srv/GLOSSARY.md` says otherwise.
- When you change code that uses an old word, rename that word everywhere.
- A stored file's schema number changes when a field is renamed or a field's
  meaning changes, with an upgrade that moves older files on. An added
  optional field leaves the number as it is.
- A run ledger says its schema on its first event; the node upgrades an
  older ledger once and refuses a newer one. A build from before ledgers had
  a schema (ahjo-biq.38.10) reads past the number, so rolling back to one can
  append the old `response` field to a schema 2 ledger, which is not walked
  again. That rollback case is accepted. Schema 3 (ahjo-0je) only rewrote a
  folder conflict's block reason to name `run show --changed`; a build of
  schema 2 refuses a schema 3 ledger, so rolling back past it leaves those
  runs unread until the newer build is back. That rollback case is
  accepted too.
- A relay's layout records `by_hand` once a person (or an agent) places its
  cards (ahjo-jlr), an added optional field. The layout file refuses fields
  it does not know, so a build from before it cannot read a layout placed
  by hand since, and answers an error for that board's layout. That rollback
  case is accepted.
- A scheduled prompt's schedule may be `once`, with its time in `at`
  (ahjo-kbym.1), an added optional field. A schedule refuses fields it does
  not know, so a build from before it reads such a prompt's file as
  unreadable and holds the prompt: nothing is sent and nothing is lost
  until the newer build is back. That rollback case is accepted.

These code names stand for screen words:

- The panel is `Host::show_panel` with a `PanelView`.
- A side section is `Host::lend_side` with its `SideOn`.
- A popup is `Host::popup`.

## Rules the compiler holds

The build fails when code breaks one of these rules.

1. **One contract per area.** Both sides of an area use the same `contract`
   crate. A standalone app that uses an area's data uses that contract too. So
   when a field changes, every caller fails to build.
2. **Areas register themselves.**
   - A node area gives `node-kit` its commands, its client actions and the
     few routes the one API allows (Node areas, One API). One command
     definition produces the CLI verb, the MCP tool and the app's call.
   - An app area gives `app-kit` its page. The page declares its frame kinds,
     its channels, the asks it answers and its chords.
   - The binaries hold only the list of areas.

   So a change inside an area touches only that area's directory. A new area
   adds one line to each list and one dependency line to the binary's
   `Cargo.toml`. The workspace finds crates by their location. CI finds them by
   their names (`ahjo-<area>-app`).
3. **Dependencies point one way.**
   - `contract` depends on `core` and on two crates in `engine/`:
     - `issue-ref` is an issue's reference. It is plain data with no
       dependencies, and the issue area and the relay engine share it.
     - `relay-model` is the relays' wire data. The relay engine uses it.
       It depends only on `core`, serde's data formats and their schemas.
   - `node` depends on its own `contract` and on `node-kit`. A node or an
     app reaches `issue-ref` and `relay-model` only through a contract that
     re-exports them.
   - `app` depends on its own `contract` and on `app-kit`.
   - When an area needs another area, it uses that area's `contract` or an
     interface that area provides. It never uses the other area's `node` or
     `app` crate. Tests may.
   - Standalone apps under `bin/` may use `app-kit` and area contracts.
   - `kit/` and `engine/` use no area.
   - Node crates never depend on the GUI toolkit (`gpui`, `gpui-pre`,
     `gpui-pre-platform`).
   - App crates never depend on the web server (`axum`).
   - Contracts depend on neither.
   - These three bans hold on every target and under any rename. Tests of
     these crates may still use the banned dependencies.

   `bin/ahjo/tests/layout.rs` enforces this rule.

## Node areas

A node area is a `Listing` in `bin/ahjo`'s `AREAS`. The listing gives the
area's name, frame kinds, command names and build function. So the node knows
these without building the area.

The build function takes the node's `Setup`: its identity, folder, address,
config, event log, what areas provide one another and the node's commands. It returns an `Area`, which holds HTTP routes, commands,
a channel for each `/ws` client, and a stop.

`node-kit` refuses these listings before it builds any area:

- two listings that share a name, a frame kind or a command. The error names
  both.
- a listing that takes a kind `core` reserves: the hello, the fleet's peer list
  or view control.

After the build, `node-kit` also refuses an area whose commands differ from the
ones its listing named. `bin/ahjo/tests/areas.rs` checks the real list.
`ahjo kinds` prints which area owns which kinds.

- **Frames.** The first byte of a `/ws` frame is its kind. The node sends a
  client's frame to the channel of the area that owns that kind. Each channel
  pushes its own frames to clients. Its area's contract writes every frame,
  and `core` writes those no area owns (the hello, view control, the peer
  list), so sender and test call one encoder. No node sends the peer list
  yet: only the app's test fake writes it. `bin/ahjo/tests/frames.rs` encodes a
  sample of every kind against `frames.txt`: a frame that changes without a
  bump of `ahjo_core::PROTOCOL` fails there.
- **Commands.** A command has a `noun_verb` name, a typed request, a typed
  response, and a handler. The handler returns the response or the error
  shape.
  - The verb may be several words: `harness_edit_hook` is
    `ahjo harness edit-hook`.
  - The request type gives the description and the input schema. The response
    type gives the output schema. Tool lists leave output schemas out, since
    an agent's client does not show a model them: ChatGPT's set keeps them
    (its client checks `structuredContent` against them), and a `tools/list`
    whose `_meta` has `"ahjo/outputs": true` gets them. A tool's `_meta`
    names the fields the command line treats apart (`ahjo/toml`,
    `ahjo/image`).
  - `node-kit` serves each command as an MCP tool and as the CLI verb
    `ahjo noun verb`.
  - A `node` argument names the node that runs the command. MCP's tool lists
    leave this argument out while only this node can run the command.
  - A command that answers a picture marks that field `x-ahjo-image` (an
    object of `mime_type` and base64 `data`). MCP gives it as image content
    after the text and in the structured result (ChatGPT's tool wrapper
    reads only that, and drops image content), and leaves it out of the
    text; the command line puts it back for `--json`. Files' `file_read_image`
    does this for an image in a folder under the roots.
  - Each command declares its effect: reads, writes, sets or destroys. Its MCP
    tool carries the effect as annotations. Mark every command that only reads
    as a read. A client such as ChatGPT asks the user before it runs any
    tool not marked read-only.
- **One API.** Everything that acts on an area, from the app, the command
  line, MCP or a tool set, runs one of its commands.
  - `POST /api/call/<command>` runs a command. The body is its typed request
    as JSON; the answer is its typed response, or `{"error": …}` with the
    error shape. MCP's
    `tools/call`, which the command line uses, runs the same handler.
  - A handler may hold an agent's call to more than the user's: Files asks
    its `[files] guards` before an MCP call creates or replaces a path, and
    not before the app's. `node-kit`'s `mcp::transport()` says which way the
    call came in.
  - A command run by an agent's MCP call also knows which session the agent
    runs in: the command line puts its tmux session in the call's
    `_meta["ahjo/from"]`, and `node-kit`'s `from::sender()` gives it to the
    handler, which `from::stamped` turns into the `[from …]` line the text
    it delivers starts with. The app's, an area's and a connector's calls
    have none; a connector's tool set marks its own arrivals.
  - An app calls a command with `Host::call`, given the request type the
    area's contract declares with `ahjo_core::typed_commands!`. The command's name, its
    request and its response come from that one type, so a field changed on
    one side fails the build on the other. The node registers the handler
    with `Command::for_request`, the only way an area names a command, and
    the area's `Listing` names its commands by each type's `NAME`.
  - An area runs another area's command with `Setup::commands`
    (`Commands::call`), given the request type the other area's contract
    declares: the same handler, `node` check and call log (naming the
    calling area) as `/api/call`, never the other area's state.
  - An area serves its own HTTP routes only for what a command cannot carry:
    bytes (Files' file contents and drops) and hooks an outside program posts
    to (Terminals' `/api/agent/event`). A page that needs something new from
    the node gets a command, never a route.
  - `/ws` frames carry what streams: what the node pushes, and a terminal's
    keys and screen, with Send's paste among the keys in their order and a
    search's matches and history as they come. An action the user takes is
    a command.
- **MCP servers.** Each area's tools form an MCP server of their own at
  `/mcp/<area>`.
  - The node's own commands are at `/mcp/node`.
  - `/mcp/a,b` serves several areas. `/mcp` serves every area.
  - A client connects only to the servers it needs, and carries only those
    tools' schemas. For example, the relays area alone is about half of all
    tool schemas, and an agent that reads the brain does not need it.
  - When a client calls a tool on a server that lacks it, the server refuses.
    The error names the server that has the tool.
  - `ahjo mcp --area <area>` serves the same over stdio. Repeat `--area` for
    more areas.
  - The command line reads `/mcp`, so it sees every command in one request.
- **Tool sets.** A binary may name tool sets, as `ahjo` does in `TOOL_SETS`.
  Each set is an MCP server at `/mcp/<set>`. It holds chosen commands from any
  area, shaped for one client. For example, `chatgpt` holds the agent session, issue, image
  and host tools. A set may also add three tools that exist only in tool sets:
  - `swarm_search` finds any other command from an agent's own words. The
    set's vocabulary maps the words agents reach for (terminal, cron, kill)
    to the names' nouns and verbs, and each match says why it matched.
  - `swarm_read` runs a command that reads. It never needs confirming.
  - `swarm_change` runs a command that changes something. It always needs
    confirming. A set without it changes only through the tools it names:
    `swarm_read` refuses any other change and says which of its tools runs
    it, and `swarm_search` still finds it, without `run_with`. No
    connector's set has it (2026-12-04, ahjo-awgu): a chat that reads an
    injected page cannot turn it into an arbitrary change.

  A set may leave an area (`leaves`): it names none of the area's commands
  and its relays neither find nor run them, because another server has the
  tools. It may also forward an area's upstream MCP server (`forward`, the
  server an area names with `Area::upstream`): it lists that server's tools
  after its own, unchanged, and passes their calls and answers, errors
  included, through as they are. When the server does not answer, the set
  keeps listing what it listed last and a call says so as the tool's error.
  `chatgpt` leaves the brain area; `claude`, `grok` and `assistant` forward
  the brain's bridge.

  `swarm_read` and `swarm_change` go through the same call and the same `node`
  check as `tools/call`. With them, a client carries about a dozen tools'
  schemas and can still reach every command. `bin/ahjo/tests/mcp_quality.rs`
  holds each set's size and `swarm_search`'s recall to a checked-in baseline.
- **Protocol eras.** Every MCP endpoint speaks both eras. A request whose
  `_meta` names a protocol version, or `server/discover`, follows the
  2026-07-28 revision: no session, each request carries its version and
  client capabilities. `initialize` serves the revisions before it.
- **Idempotency keys.** A `Writes` command, and `swarm_change`, take
  `idempotency_key`. The kit runs a keyed call to the end even if its caller
  goes, and a repeat with the same key and arguments gets the first answer.
  Keys live a day in the node's memory.
- **One node at a time.** A request names its node with `?node=`, on any route
  and on `/ws`. A command call names its node with the `node` argument. The
  node does not forward requests to other nodes. It refuses a request that names
  another node as `unknown_node` (HTTP 421) and never runs it locally.
- **Config.** `config.toml` in the node's folder has a `[node]` section and one
  section per area. Each area reads its own section and describes it at the
  top of its node crate: `[issue]`, its projects' stores and GitHub
  repositories, in `areas/issue/node/src/lib.rs`; `[terminals]` in
  `areas/terminals/node/src/lib.rs`.
  - `enabled = false` leaves an area unbuilt. `/api/health` lists it as off.
  - When the file has a section that no area reads, the node refuses to start.
  - `ahjo config show [--section]` prints the file's path and each section as
    the node loaded it.
  - The Settings page shows the connected node's config, read only.
  - To change the config, an agent edits the file. A restart applies it.
- **The node's own commands.** Every node has a few commands of its own,
  whatever areas it serves: `config_show`, `view_show`, `view_open` and
  `view_send` (`node-kit`'s `own::COMMANDS`).
  - The node refuses a listing that names one of these commands.
  - The node refuses an area named `node`. That name belongs to the node's own
    config section and MCP server.
- **View control.** The node owns the view-control kinds itself. A client that
  reports which page it shows (0xb0) counts as an app until it disconnects.
  - `ahjo view show` lists what each app shows.
  - `ahjo view open` sends the apps a view command (0xb8) and returns the first
    app's reply (0xb1). If no app is connected, it returns `no_app`. If no app
    replies within 5 s, it returns `timeout`. Its full form is:

    ```
    ahjo view open --page <id> [--path|item|run|relay|session|setting|service|agent|plugin <id>] [--step]
    ```

    The app shows the page and passes the thing to it as an `Ask::Reveal`, on
    this node. A page without a tab is not shown; it takes only a thing it
    reveals beside, in the panel (`--page plugins --plugin <name>`).
  - When the page is one Swarm no longer has, such as `brain`, the node itself
    refuses with `no_page`. The error says where the page went.
  - `ahjo view send --text <text>` lets another app use Swarm's Send. For
    example, Ahjo Brain's Send sends `brain page <file>`. Swarm brings forward
    the page that answers `Ask::Send` and passes it the text. The user then
    picks the session in Swarm's Send to Session.
- **Provided interfaces.** When one area offers something to other areas, it
  offers a narrow trait.
  - The trait lives in the provider's contract or engine crate, never in
    `node-kit`.
  - While the provider is built, it fills the interface, keyed by that trait
    (`setup.provided.provide`).
  - A reader returns `Built::then` and reads the interface after every area is
    built. So the order of `AREAS` never matters.
  - The node refuses an interface filled twice. An empty interface reads as
    `not_provided`.

  There are two interfaces:
  - `Sessions` (in `engine/term`) lists sessions, follows them, delivers to
    them, starts them and runs a relay's seats. The terminals area provides
    it. It was the first.
  - `Resolver` (in `areas/issue/contract`) turns a written reference into the
    canonical one. It places a bare Bead id using the node's issue
    configuration. The issue area provides it.
- **Hooks.** An outside program's own hook reports to the node with this
  command:

  ```
  ahjo hook <url> [--then command...]
  ```

  It posts the payload to the URL an area gave the program. Then it runs
  `--then`, whether or not the post worked. The URL carries what the area
  needs, such as the session and the event.

## App pages

A page is a build function in `bin/ahjo-swarm`'s `PAGES`. The shell in
`kit/app-shell` holds that list. The build function takes a `Host` and returns
one entity that implements `app-kit`'s `Page`. The `Page` declares:

- an id and a title;
- whether it has a tab. A page without a tab is never shown itself. It works
  only through its chords, what it lends to the side column and what it
  reveals beside, in the panel.
- the node area it needs. Its tab hides while that area is off on every node.
- its frame kinds;
- the channels it turns on while shown;
- the asks it answers;
- its chords.

The shell owns the window, the tab bar, the dismissal stack, the keys panel, the
status line and the node connection. The shell refuses pages that share an id
or a frame kind, that take a kind `core` reserves, or whose `everywhere` chords
share a key. The error names both pages. `bin/ahjo-swarm/tests/pages.rs` mounts
the real list.

- **Host, Hub and AppFrame.**
  - The **`Hub`** is the state the shell and every page share: the fleet link
    and the settings in `app.json`. It holds the window's `AppFrame`
    (`Hub::frame`).
  - The **`AppFrame`** is the part with no node behind it: the stack of popups,
    menus and layers, the status line, the toast, and the functions that draw
    them and handle their keys.
  - A **`Host`** is a cheap handle on the `Hub`.

  Ahjo Brain and Ahjo Desk each hold an `AppFrame` of their own and no `Hub`.
  So a gesture behaves the same in all three apps.

  Through its `Host`, a page can:
  - list live nodes and see where each device is;
  - make HTTP requests, send frames and turn channels on;
  - report, and open popups, menus and layers;
  - post desktop notifications. The shell owns the one click handler and runs
    the page's click action.
  - redial;
  - keep its own section of `app.json`;
  - send asks.
- **Taps.** Some pages receive more frames than the UI thread can handle, such
  as terminal screens. Such a page registers a tap. The network thread then
  gives the page every frame of its own kinds first. The page wakes itself at
  most once per paint.
- **Events.** The hub never calls a page. These reach the shell as hub events,
  after the update that caused them:
  - a frame of the page's kinds;
  - a link to a node opening or closing;
  - an ask the page answers;
  - the dismiss of a closed popup or layer.

  So a page may use its `Host` inside its own update.
- **Tabs and chords.** A page may draw its own part of the tab bar. For
  example, the Sessions page, which belongs to the terminals area, draws its
  workspace tabs there. A chord marked `everywhere` works from every page, as
  CHROTE's terminal chords do. When it acts, it brings its page forward.
- **Keys.** Every key passes `chords::route` before the focused control sees
  it, so a chord's keys never reach a terminal. A chord therefore takes only
  keys a program loses nothing by: Ctrl+Shift and a letter, which a terminal
  sends as the same byte as Ctrl and the letter, and Ctrl with a digit, Tab, a
  function key or `,`. It never takes Alt, which is the shell's word keys and
  programs' own (Alt+B, Alt+F, Claude Code's Alt+P), and never plain Ctrl and
  a letter (Ctrl+B is tmux's, Ctrl+C, Ctrl+R and Ctrl+J the shell's); the kit
  refuses a chord on Ctrl and a letter. One key is taken outside Ahjo's own
  windows: Swarm on Windows registers Ctrl+Shift+F12 with the system while it
  runs, and it runs the report's chord whichever program has the keyboard
  (ADR 0008; `bin/ahjo-swarm/src/global_key.rs`). A key with Alt is never a chord, so
  AltGr, which Windows reports as Ctrl+Alt and a Finnish layout needs for `@`,
  `$`, `{` and `}`, reaches the terminal. The letters are the ones games use:
  Ctrl+Shift+M the map (Overview), J the journal (Issues), I the inventory
  (Files), K the keys panel; Ctrl+1 to 6 are the tabs, Ctrl+Shift and a digit
  the views, Ctrl+Tab the windows, Ctrl+F1 to F8 the pages in tab order
  (`Page::F_KEY`). The keys panel (Ctrl+Shift+K) lists every chord live and
  runs one by a click. With shortcuts off nothing is taken but Ctrl+Shift+K,
  the way back. While a page shows, a chord it marks `taken_by_page` leaves
  its keys to the page over an app chord on the same keys: on Files, Ctrl+Tab
  and Ctrl+Shift+E, F and O are the editor's, as in VS Code. Inside a surface
  that holds no terminal a page may keep a platform's Alt key (Alt+Left goes
  back, as in a browser).
- **Asks.** Pages never depend on each other. Instead, a page sends an `Ask`.
  - An ask is plain data: send a reference, open a path, reveal a thing, or
    launch a session in a folder on a node.
  - The ask goes to the page that declares it answers that ask.
  - When no page answers it, the asker gets an `unanswered` error and the
    status line says so.
  - View control's `open` reaches pages the same way.
  - A **beside ask** leaves the asking page shown. The answering page shows its
    answer in the window's panel (below). The beside asks are Send, open a path
    beside, and a reveal marked `beside`. For example, an issue named in a
    terminal opens its card beside the terminal.
- **Side sections.** The column at the window's left belongs to the shell and
  is on every page.
  - Each page may lend the column one side section (`Host::lend_side`).
  - The user can shrink the column to a narrow edge and open it again
    (`Host::set_side_open`), and drag its inner edge to size it. The app
    keeps both in `app.json`. A press on the narrow edge opens it, and a
    section draws its narrow form there (`Host::side_open` says which): the
    Sessions rail shows each session as a square of its name's first
    letters, with what it asks or reported at its corner, a click on it
    acting as on its row and leaving the column shut.
  - Sessions lends its rail, on every page. On the Sessions page, the column is
    the rail the page always had. On other pages, the column makes the page
    narrower. At its foot the rail shows each harness's quota, read with the
    harness area's `harness_show_quota` from the serving node when the app first
    reaches it, and again when the pointer rests on it and the reading is
    over 15 minutes old; nothing reads it on a timer. The node reads Claude's
    account usage through `curl` (the token on stdin), Codex's newest session
    and `agy-account list --json`; `[harness] quota` names the harnesses.
  - A lent section keeps its page's channels on while the column is open.
  - A lent section acts through its own page. For example, a session clicked
    there opens in Sessions. So each page's lists stay its own.
  - A section says on which pages it shows (`SideOn`).
- **The panel.** Everything a page opens beside another page, asked or not,
  stands in the window's one panel. The shell owns the panel. It sits at the
  right edge, unless the shell's setting says left.

  The panel shows: a file (Files, in one column: its list or the file opened
  from it), an item's card, Issues' work (Ctrl+Shift+J), the Brain (Ctrl+Shift+B), Send, the
  output search, a diagram, a relay's open card, and a plugin's page.

  A page shows content there with `Host::show_panel`. It passes a `PanelView`,
  which says what the head shows. The shell draws the panel's edge and its one
  header: Back where it applies, the head, and the close control.

  One content shows at a time. When new content opens, the earlier content
  waits under it. Back brings the earlier content back. So does the page
  removing its newer content (`Host::close_panel`), as an arrived send does.
  Content opened while the panel is put away starts the panel's history over.
  So Back leads only to content the user saw.

  Content says on which pages it stands (`SideOn`). For example, Files does not
  open in the panel on the Files page, which already shows the same thing. A
  relay's card stands in the panel only on Relays.

  Three things put the panel away: its ×, Escape while the panel has the
  keyboard, and the content's own chord. Escape in content opened over other
  content goes Back to it instead, as the panel's Back does. Each works only when the content
  allows it (`PanelView::may_close`). For example, content with unsaved edits
  asks first. The content's own chord brings it back.

  The panel never holds on to the keyboard. A click outside the panel takes
  the keyboard away and leaves the panel open. When the panel closes while it
  has the keyboard, the keyboard goes to the page. Ctrl+B is no key of the
  Swarm app's: terminals need it, for tmux's prefix, a harness's background
  key and readline.

  While a page's content shows in the panel, that page's channels stay on. The
  app keeps the panel's width, dragged at its inner edge, in `app.json`. It does
  not keep whether the panel is open.

  Every edge the user drags to size something (the side column, the panel,
  Issues' list) is `kit::grip`. A grip has one hit width. The window catches
  the release, not a cover laid over it. A double click puts back the first width. The panel's
  column (head, Back, ×, grip, slide) is `panel::EdgeColumn`. Desk's list of
  asks uses it too.

  Only Peek still opens over the page. Peek is a glance that any click outside
  closes. The reasons for one panel are in
  [ADR 0001](docs/adr/0001-one-panel-beside-the-page.md).
- **Web pages in Files.** A `.html` or `.htm` file opened in Files, in the
  reader or the panel, runs; Source in its head switches to its text. On
  Windows it runs in the kit's web view, loaded from the app's own scheme,
  which serves only the folder it was opened in: Files' `live::Live` reads
  each request over the link from the node's read-only folder route
  (`/api/files/folder/file`, streamed, one byte range at a time). On Linux it
  opens in the system's browser, once each time the user opens it. Sound
  and video play in the same web view, in a player page the scheme serves at
  the folder's root, and a PDF shows in the web view's own viewer. A 3D
  model (glb, gltf, obj, fbx, stl) turns in a model page served there too,
  with three.js, which the app ships and serves from a site of its own
  (`live::THREE`, built by `areas/files/app/web/bundle-three`), so it needs
  no network. On Linux
  they open in the system's own program, as does any file Files does not
  show (Open in its Windows app, beside Download). That program gets a copy
  made whole as it streams from the node (`/api/files/file/whole`, the file
  as the list shows it, links resolved under the roots), so no size stops
  it.
  The reasons, the folder's confinement and the Escape order are in
  [ADR 0006](docs/adr/0006-web-pages-run-in-a-web-view.md).
- **Popups.** Every menu, confirm and small form that a page opens over itself
  is a popup on the dismissal stack (`Host::popup`, `app-kit`'s `popup`). The
  shell handles everything except the popup's content, the same way on every
  page.
  - **Placement.** A popup stands against what it came from (`Spot`). A
    thing (a row, a block, a button) gives its own bounds as drawn
    (`OpensPopup::on_popup`); the shell outlines it in the light while the
    popup is open, and the popup stands flush under it, from where it was
    pressed along it or from the edge on the side with room, and above it
    when there is no room below. A bare point (a picture, the paper, tall
    words, empty ground) outlines nothing; the popup's corner stands there.
    `Spot::pressed` reads the press point, for rows about what lies under
    it, such as a link (for a thing opened by a key, the thing's corner).
    One function (`popup::beside`) places it and keeps it inside the
    window. A popup is never larger than the window, and it stands where
    it will stay from its first frame, with no fade. While its thing has
    a popup open, the thing's tooltip keeps quiet.
  - **Pages.** A popup belongs to the page that opened it. When another
    page is shown, its menus close and its other popups leave the window
    without being dismissed, a draft and all, and stand again when the
    page is shown (`AppFrame::park`). What the hidden page does to them
    still holds: one it closes is gone, and one it opens waits for the
    page. A page whose content stands in the panel keeps its popups, since
    they may have opened from that content.
  - **Closing.** Escape closes only the top popup. A press outside either
    closes the popup (`Outside::Close`) or leaves it open (`Outside::Keep`, for
    a form holding typed text). Either way, the press reaches nothing under
    the popup.
  - **Refusing to close.** A popup may refuse to close for now
    (`Popup::may_close`), for example while a start is not yet answered or
    while it holds a draft. When its own page closes it, the popup is not
    asked.
  - **Keyboard.** A popup takes the keyboard into its declared focus. When it
    closes while it has the keyboard, the keyboard goes back to where it was
    when the popup opened, including a terminal. If that was only the window,
    the keyboard goes to the page.
  - **Frame.** The shell draws the popup's frame (`popup/draw.rs`). On a
    popup that is not a menu or a confirm, it draws the close control at the
    frame's top right (`kit::close`). A click on it closes the popup as
    Escape does, and asks `may_close` first. A menu or a confirm has none:
    Escape or a press outside lets it go (AH84 Q2). The content draws no
    frame or close control of its own.
  - **Menus and confirms.** A menu is a popup of rows (`MenuRow`). The shell
    draws the rows and moves through them with the keys. A row may take a
    key of its own (`MenuRow::key`, `delete_key`), shown at its head: a
    letter, with alternates, or Delete. The menu gives each row that can
    run the first one no sibling took, when it is made; a note, rule or
    refused row takes none. A plain key picks its row only in the menu the
    keyboard is in; with Ctrl, Alt or Shift it is not the menu's, and a
    held key's repeats never pick. A page's own shortcut for the same act
    stands dim at the right (`MenuRow::chord`), and a sub-menu's state
    after the label (`MenuRow::info`). Any other popup opening closes the
    menu. A danger confirm is a one-row menu that is already
    armed (`Host::confirm`).
  - **Content.** A popup's content is a view. A page draws it through
    `popup::drawn`, which redraws with the page. A form in a popup is
    `popup::form`. Its fields scroll when the window is short. Its actions stay
    under the fields, always in view.
  - **Details cards.** What a thing is and what can be done with it, opened
    by a click on the thing (`OpensPopupOnClick`, so a drag stays a drag), is
    a details card: `popup::card`, a head, a body of named lines and a
    footer of acts (`CardAct`), each with its letter (`kit::letter`), which
    the card itself hears while it has the keyboard. It closes on a press
    outside. Its Edit and Duplicate open
    the editor where the card stood. Operations shows its prompts and
    timers this way; nothing of it opens in the panel. A card on a
    relay's run board does too: a gate, an end or the run's start is
    read whole in its card, and a step's long reading opens in the
    panel through its Open. A card on the relay's own board opens its
    editor, since the panel stays for editing. A row of the Issue
    panel's tree opens its item's card beside it, and Open reads the
    item in the panel; a Bead id pressed in a terminal opens straight in
    the panel, since that is reading. A page whose detail already stands
    beside its list (Issues, Host) keeps it there and needs no card.
  - **In place.** What opens in place stays the page's own, such as a rename in
    a head or a tab, a relay's comment field, or the files palette.
  - **Centred.** Only a decision about the whole window is centred, such as the
    close guard. This follows "Act where it is" in DESIGN.md.
  - **Layers.** Layers are the stack's other kind. They are Overview and Peek,
    which cover the page, and a rename in place while it has the keyboard.
- **Renames in place.** Every name renamed where it is shown is an
  `InlineEdit`. It follows one rule:
  - Enter, or the keyboard moving elsewhere, keeps what was typed.
  - Escape puts the old name back.

  The `InlineEdit` tells its page once: `Committed(name)` or `Reverted`. When
  the page or node refuses the name, editing continues (`resume`), with the
  reason shown beside it.
- **The pointer.** One model holds in every app (ahjo-1b8b.3, the user's
  answer AH63):
  - **Lists.** Every list whose rows are taken by a click or by Enter (the
    launcher's folders, menus, finders, the keys panel, search results, the
    Brain's lists, Overview, the Sessions panel while its search holds
    words) is a pick list (`widgets::pick`). One row is lit. The
    pointer's motion lights the row under it, the arrows move on from the
    row lit, and Enter takes it: what is lit is what Enter takes, whichever
    hand moved last. Only the pointer's own doing lights a row: its motion,
    or the wheel it turns, after which the row brought under it is lit. A
    list the keys scrolled under a still pointer keeps the row they lit. The lit row
    has one fill (`pick::lit_fill`); its rows draw no hover tint of their
    own, so two rows never look lit. A row the keys lit is brought into
    view; one the pointer lit is already under it.
  - **The launcher's folder.** The lit row is what Enter, Tab or a click
    would take; the folder a launch takes is the one the Folder field shows
    (a typed path, a fragment's best match, or the first folder offered as
    its placeholder), and the button and the suggested name follow it
    alone. Enter on a lit row that is not that folder takes it into the
    field; Enter on that folder launches. The pointer passing over the
    folders, the wheel and the arrows therefore never change where a launch
    goes or what it is named: they once did, and Enter launched in a folder
    the pointer had crossed (ahjo-9exi, `store::folder`).
  - **Rows by key.** A row's id is made from its key (a path, an id), never
    its place. GPUI matches a click to the element id pressed and runs it on
    the release, with that id's handler in the newest frame. Rows numbered
    by place therefore ran another row's click when the list changed
    between press and release (results streaming in, a list shrinking).
    Keyed, the row pressed is taken, or, gone by the release, nothing is.
  - **A press keeps the keyboard.** A press on a list's row, between its
    rows or on its thumb leaves the keyboard where it is, or gives it to the
    field that owns the list (`Rows::keeps`), so typing, the arrows, Tab
    and Enter go on after a click. GPUI gives the keyboard to any element
    around the press that tracks focus. The launcher's panel did, so a press
    on a folder took it from the Folder field. The list then turned back to
    the recent folders before the release, and the click found nothing or
    another folder.
  - **Selection lists** (Files' entries, Issues' list, Desk's asks, the
    Host page), where the arrows choose the thing the page shows, are
    not pick lists. The pointer moving over them chooses nothing, and their
    hover tint stays a pointer's mark beside the chosen row.
  - **The wheel** moves the innermost scroll area under the pointer that
    can move with it, and that area alone, so the form or board it stands
    in stays still. A turn past its end, or over an area that shows all it
    holds, moves what it stands in, as a browser chains a scroll; the turn
    that brings it to its end is still its own. A pick list's area keeps
    even a turn past its end (`Scroll::contain`, as a browser's
    `overscroll-behavior: contain` does), so the field a list belongs to
    never moves under it. Containing every area instead trapped the wheel
    in a page of nested areas: Relays' board could not be scrolled to a
    gate with the pointer over a list at its end. A panel laid over a
    canvas that zooms on the wheel (the Brain's results, inbox and page
    over its map) keeps the wheel even when its list fits, so the map
    under it does not zoom.
  - **A double click** asks more of what the first click did and never
    undoes it (`kit::second_press`): a grip goes back to its natural width,
    a divider evens its windows, a window's head maximizes it, Desk's
    picture fits or shows at its size. Where it acts on what is pressed it
    acts on the second press; a list's row acts on the second release
    (`Pick::Act`), after the first click took the row. A folder that opens
    and closes on a click, in Files' tree and its recent folders, ignores
    the second click, so a double click leaves it open.
  - **A right click** opens the menu of what is under the pointer, or
    nothing. A text field opens its own edit menu (Cut, Copy, Paste, Select
    all, Undo, Redo) in every app, over whatever it stands in, on the
    window's frame (`frame::of`). The launcher offers nothing on a right
    click, so the page's layout menu under it does not open.
  - **Terminals** hear the pointer the same way wherever they are shown: the
    windows' grid and Peek share one wiring (`Terminals::hears_the_pointer`,
    `body_hears_presses`), so a selection, a link, a program's mouse and
    the wheel behave in Peek as in a window.
- **Scroll areas.** Use `pane::scroll` for a column, `scroll_x` for a strip and
  `scroll_both` for a picture or a board. Each draws its own thumb, which is
  dragged, and a press in the track beside it pages toward the press. Each
  keeps its scroll position, unless the page holds its handle. For long lists of
  rows of equal height, use `pane::long_list`. It renders only the rows in view
  and draws the same thumb, as does a text area whose text scrolls inside it
  (`max_lines`, `fill`), through `pane::scroll_thumb`, which takes anything
  that scrolls (`pane::Scrolled`). `bin/ahjo/tests/layout.rs` refuses a scroll area
  built outside `pane.rs`. The reason: a hand-built scroll area once stretched
  its content to its own height as a row, so nothing past it was measured, and
  Desk's document did not scroll.
- **Window sizes.** A shared session's terminal windows change size only when
  the user acts:
  - they open the panel or put it away, for example when a path they click,
    Send or an item's card opens it;
  - they drag an edge.

  What opens beside the terminal windows makes room for itself and does not
  cover them. These never resize the terminal windows: a page showing, the
  panel's content changing, and Peek. Resizes settle before they reach tmux,
  so a sliding panel sends only one resize.
- **Unsaved work.** The shell owns the window's one close handler.
  - A page guards itself, or its content in the panel, with
    `Host::guard_close`. The guard names what that view holds unsaved.
  - While any guarded view names something, closing the window brings that
    view's page forward. The app then asks, over the window, whether to leave
    or keep editing.
  - A view that is gone guards nothing.
- **Settings.** A page declares its settings next to its code
  (`Page::SETTINGS`: key, label, control, default).
  - The shell's Settings page lists the shell's own settings (node, keys).
    Below them, it lists each page's settings under the page's title.
  - When the user changes a setting, the Settings page stores it under its
    key in the page's section of `app.json`. It then tells the page
    (`Page::settings_changed`).
  - A key declared twice stops the app from starting.
  - The app watches `app.json` (`Hub::watch`). An edit made outside the app,
    such as an agent's, applies at once. Each page whose section changed gets
    `settings_changed`. The app's own writes do not count as outside edits.
  - When the file cannot be read, the app reports it and keeps the last good
    settings.
  - `app.json` is a kit `SettingsFile`, like Desk's `desk.json` and Brain's
    `brain.json`. So every app reads and writes its settings the same way,
    sets aside a broken file, and picks up an outside edit (`KeepsSettings`).
- **Read models.** Sometimes one page knows something that other pages show,
  such as the Sessions page's session list.
  - That thing is a plain type in its area's `contract`.
  - The page that knows it publishes it (`Host::publish`).
  - Any page reads and watches it (`Host::model`). Pages may be built in any
    order.
  - The app refuses a second publisher.
- **Tests.** An app area's test drives `ahjo-app-shell` with the area's own
  page, or pages the test defines. It runs against a testkit node or a fake
  node, and builds no other area.

## Kit

Every interaction has one element in the kit. The element is the same in
Swarm, Brain and Desk. Build with the kit's element. When an element falls
short, extend it in `kit/`.

App pages, above, says once how popups, the panel, renames, scroll areas and
settings behave. This section says where to find each element. Paths are under
`kit/app-kit/src` (`ahjo_app_kit`). `kit::` means `widgets::kit`, and `pane::`
means `widgets::pane`.

| Element | Use it for | Where |
| --- | --- | --- |
| Popup | anything small opened over the page, beside what was clicked: `Host::popup(Popup::beside(spot, view))`, with its `Outside`, `focus` and `may_close`; `Spot::thing`, `Spot::on` (pressed along) or `Spot::point`, and `Spot::pressed` for the press point | `popup`, `Host::popup` |
| Form in a popup | a small form whose fields scroll and whose actions stay in view. A page draws it with `popup::drawn` | `popup::form` |
| Popup opener | what a popup opens from gives its own bounds as drawn, so the shell outlines it and the popup stands flush against it: on a press (`on_popup`, a button, a row, a right click), or on a click so a drag that starts there opens nothing (`on_popup_click`, a block on a week); a popup a key or an agent opens stands against the thing it belongs to as next drawn (`Opener`: New for N, the theme's control for a revealed theme, the focused window's head for its menu, the picked row for Delete, a relay's Start for a start asked for elsewhere), and one not drawn within a second is missed and said on the status line, never opened later; `to_page` hands what was pressed to a page's method | `popup::OpensPopup`, `popup::OpensPopupOnClick`, `popup::Opener`, `popup::to_page` |
| Details card | a thing's details in a popup beside it: a head, a body that scrolls when the window is short, and its acts under a rule, always in view: a "⋯" for the rarer ones, the others with their letter at their head, the verb at the right. While the card has the keyboard a letter runs its act; an act waiting for an answer is dim and runs nothing; an act can be drawn as the one pointed at, and tell the page as the pointer comes onto it and leaves, for a page that previews what it would do | `popup::card`, `popup::CardAct` |
| Menu | a list of acts, with keys, rules, refused rows and submenus that open beside their row when the pointer lights it or on Right, Left or Escape stepping back out (`MenuRow`); its rows are a pick list, so the pointer's motion and the keys move one lit row. Every row that can run has a key: the one it asks for, else the first free letter of its label, else a free digit 1 to 9; only past those is a row reached by pointer and arrows alone | `Host::menu_on`, `menu_from`, `menu_keyed`, `menu_armed`; `menu` |
| Confirm | a dangerous act asked about before it runs: one armed row beside the button | `Host::confirm` |
| Layer | a surface across the page or window (Overview, Peek). Set `keeps_escape` when Escape belongs to its content. Its shape says how it stands: it covers its room and draws its own head (`Shape::Cover`, the default); or it is a card the shell draws at the top or middle of the room (`Layer::card`, `middle`, `closes_outside`); or it is an edit in place, such as a rename (`Layer::in_place`). `takes_drops` accepts files dropped anywhere in its room. A card that grows with its content asks `frame::card_tallest` how tall it may grow | `Host::layer`, `frame::Layer`, `frame::Shape` |
| Close control | the small × that every surface that opens shows, with the tip "Close" (ADR 0002). The shell draws it on popups, on layers, on the panel and on the status line. On a layer it sits at a card's top right, or at the top right of a covering layer's room. An edit in place has none. What opens in place in a page (Brain's reading sheet, a find bar, Desk's pen) puts it at its own head, wired to close itself. A toast fades and takes no action, so it has none. A × that removes something without closing a surface is `kit::cross`, with its own tip | `kit::close`, `kit::cross` |
| Escape and the stack | Escape closes only the top popup, menu or layer. An app uses its own Escape for its own modes, only when the stack is empty | `frame::key`, `frame::dismiss_top` |
| Panel | content opened beside the page (a file, a card, Send): a `PanelView` with its head, Back and `may_close` | `Host::show_panel`, `panel::Panel`, `panel::PanelView` |
| Edge column | a column at the window's edge in an app without the shell, such as Desk's asks: head, ×, grip, slide | `panel::EdgeColumn` |
| Side section | a page's part of the shell's left column, shown on the pages its `SideOn` names | `Host::lend_side` |
| Drag | the pointer held from a press until it is let go: followed anywhere on the window, its moves heard by the drag alone, ended once where the button came up or, when that release is lost, where the pointer was last seen. The press that starts it and what a move means stay the owner's (ADR 0009) | `widgets::drag::Held`, `drag::held` |
| Grip | an edge dragged to size what it edges. A double click puts the first width back | `kit::grip` |
| Scroll area | content that scrolls down, across, or both (a picture, a board); its thumb drags and a press in its track pages | `pane::scroll`, `pane::scroll_x`, `pane::scroll_both` |
| List cursor | the keyboard cursor of a list: arrows, Page Up and Down (`cursor::page_rows` of the height of the list drawn, or `cursor::page_in` of its scroll where rows are taller than a row), Home and End, stopping at the ends. The Desk's asks take them only while the keyboard is off the reply field, and an ask stepped to puts it back there (Ctrl+PgUp and Ctrl+PgDn step one ask from anywhere). A menu or an editor's completion keeps the menu's, which wraps. A grid of things (Desk's pictures, all in one view) moves the same way in two directions: Left and Right a cell, Up and Down a row in the same column, stopping at its edges | `widgets::cursor::step`, `cursor::Step`, `cursor::page_rows`, `cursor::page_in`, `cursor::grid` |
| Long list | a scrolling list of rows of equal height, rendered as they come into view | `pane::long_list` |
| Pick list | a list whose rows are taken by a click or Enter: rows known by key, one lit row moved by the pointer's motion or the keys and brought into view after a key, a press that leaves the keyboard in the field owning the list, a click that takes (`Pick::Take`) and a double click's second release (`Pick::Act`). The page keeps a `Highlight`, or its own lit row through `Rows::new` | `widgets::pick::Highlight`, `pick::Rows`, `pick::Pick`, `pane::pick_row` |
| Calendar | timed things on a week of days and hours: each placed in its day and time, side by side where they overlap, the too frequent in a band under the heads, now drawn across today, the past veiled, a press on an empty time answered with that slot, a secondary press answered with what it is on alone (an empty slot, a day's head, or a thing, whose own menu it is, never the slot under it), a thing the page lets move dragged to another time, outlined where it would land and answered with its key and the slot it is dropped on (the wall-clock time under the pointer and where it stands, so the page refuses a time the clock skips or shows twice rather than guess), and Ctrl+wheel over it zooming its hours, every hour by the same, about the time under the pointer | `widgets::calendar::Calendar`, `calendar::Frame`, `calendar::Item`, `calendar::Moving`, `calendar::Dropped`, `calendar::OnSlot`, `calendar::OnDay` |
| Page skeleton | a list beside the thing, with its heads, rows, tables, lines, empty states and Send | `pane::page`, `list`, `detail`, `row`, `table`, `empty`, `send` |
| Text field | any typed text, one line or a wrapping note, with undo; `fill` takes the room its column leaves it; text scrolled inside it has the scroll area's thumb. A right click on it opens its edit menu (Cut, Copy, Paste, Select all, Undo, Redo) where it was clicked, in every app | `widgets::field::TextField` (`widgets::undo`) |
| Code | a file's text: line numbers, syntax colours, find, and edits when asked | `widgets::code::Code` |
| Rename in place | a name renamed where it is shown | `widgets::inline_edit::InlineEdit` |
| Fitted name | a name in a row too narrow for it at times (a session in the list, a window's tab): whole when it fits, else its first words, `…` and its last, cut only as far as its laid-out width needs, so it grows back when its room does; letters a search found stay marked | `widgets::fit::words`, `fit::fit` |
| Search | every filter of a list. It tolerates a mistyped letter and marks what matched | `text::fuzzy::filter`, `fuzzy::matches` |
| Paths in prose | a path written in a prompt, a result or a command (`/srv/x`, `~/x`, `/x.md:12:5`), offered as a link that opens it in Files, at its line; a slash command (`/review`) is not one | `text::paths::find`, drawn with `kit::linked_text` |
| Finder | picking one or several things from a list by typing, keyboard first; once rows are marked, Enter leaves instead of taking another. Its rows are a pick list | `widgets::finder::Finder` |
| Notices | the status line and the toast (`Host::report`, `Host::toast`). They are drawn over the page, or in the flow where an app gives them a place | `frame::notices`, `frame::notices_in` |
| Settings file | an app's JSON settings: read, written, a broken file set aside, an outside edit picked up | `settings_file::SettingsFile`, `KeepsSettings` |
| Page settings | a setting shown on Swarm's Settings page | `Page::SETTINGS`, `declared::Setting` |
| Unsaved work | a view holding edits not yet kept, asked about when the window closes | `Host::guard_close` |
| Theme picker | choosing the theme, in every app | `widgets::theme_picker::button`, `open` |
| Tip | an explanation shown on hover: `.tooltip(kit::tip(why))` | `kit::tip` |
| Buttons and toggles | an act (`Kind::Primary`, `Plain`, `Quiet`), a chosen option, a switch, a quiet act in a head, and an act written as words in running text (where a thing came from, a path that opens) | `kit::button`, `kit::option`, `kit::toggle`, `pane::act`, `kit::link`, `kit::linked_text` (links inside prose) |
| Folding head actions | a head's actions that go into its "…" menu, the last first, when the head has no room for them, so none is cut off; the menu offers them first, together, above a rule | `pane::folding`, `pane::Fold` |
| Tabs | a bar of tabs with the shown tab marked | `kit::tab_bar`, `kit::tab`, `kit::tab_label` |
| Dragged file | a file on a node, dragged from one page onto another | `drag::NodeFile` |
| File picking | the desktop's file picker, or a typed path where the desktop has none | `widgets::path_picker::pick`, `pick_folder` |
| Markdown | prose drawn in the theme. Its links go to the page | `widgets::markdown` |
| Selectable text | prose that can be selected and copied across a column | `widgets::select::Selectable` |
| Tokens | every colour, size, corner, type size and motion | `theme` (`size`, `ty`, `board`, `fade`, `motion`), and a page's own tokens beside the page |
| Web view | a web page inside the window, on Windows: WebView2 (`wry`) as a child window laid over a surface's bounds. A child window draws over everything the app draws there, so the kit decides once a frame, after the stack is drawn, whether it shows: where its surface was painted this frame and no popup, menu or layer overlaps it (`frame::stack` calls `web_view::settle`). The owner gives it an optional script that runs before the page's own, hears what the page posts, may serve it from a scheme of the app's own (`Scheme`, `scheme_url`), and names the focus that stands for the page's keyboard: an Escape the page leaves unhandled is pressed there, once (ADR 0006). On Linux it cannot show (a system web view would need GTK's event loop, which a GPUI window does not run): `SHOWS_INSIDE` is false and opening fails with `web_view_unsupported` | `web_view::WebSurface`, `WebViewSetup`, `Scheme` |
| Window evidence | what a report attaches: the window's own pixels, the pins the user put on them in the pin layer (each in the picture's pixels), and its page, panel, open surfaces, builds and size. Windows captures with `PrintWindow`, X11 with the X window's image. On Wayland it reports that it cannot. Where the app can read the screen (Swarm on Windows), a report stands on the monitor under the pointer and has the windows on it, each with its title and program | `Host::capture` (`capture::Picture`; the binary names the capture method, as Swarm's `capture` does), `Host::capture_screen` (`capture::Screen`), `Host::window_state` |
| Pin layer | pointing at what a report is about: the frozen picture of a window or the screen in a borderless window of its own laid over it, with pins on spots, areas, and the owner's box beside the first pin on the side that covers no pin, which keeps the keyboard; Escape or its close control leaves (ADR 0008) | `pin_layer::open`, `PinLayer::set_report`, `PinLayerEvent`, `pin_layer::close` |
| AppFrame and Hub | `AppFrame` is a window's stack, status line and toast, with no node. Swarm's `Hub` holds one, beside the fleet and settings. Brain and Desk hold an `AppFrame` alone (see App pages, Host, Hub and AppFrame) | `frame::AppFrame`, `hub::Hub` |

`bin/ahjo/tests/layout.rs` refuses these hand-made versions outside the kit:

- a page's own scroll area or scrollbar;
- a popup placed with `anchored`;
- something drawn over the page with `deferred`;
- a press outside caught with `on_mouse_down_out`;
- a page's own × or Close button;
- a type size, corner or colour written as a number.

When the test fails, it names the element to use. The test lists its allowed
exceptions, each with its reason. That list only shrinks.

## One repository

Swarm, Brain and Desk live in one repository. They share the app kit: theme,
fonts, art and widgets.

The reason is how often the kit changes. When this section was written, the
kit had changed in 9 of the last 29 commits. In one week, four commits changed
the kit and a standalone app together. With separate repositories, each of
those commits would have needed a release, a version pin bump and three CI
runs. One repository gives the three apps one theme, one check, one install
procedure and one Windows build checkout.

Standalone apps get their shared UI from the app kit and their wire types from
the area contracts. For example, Brain uses the brain area's contract to read a
remote node's brain. A standalone app takes from the kit everything Swarm's
shell takes, except the node:

- its `AppFrame`: popups, menus, layers, status line, toast, and Escape
  closing only the top one;
- its settings, as a `SettingsFile`;
- the theme picker (`widgets::theme_picker`). In Brain and Desk it can follow
  Swarm's theme.
- the edge column and the grip;
- its errors, as `ahjo_core::Error`.

An app uses its own Escape for its own modes, such as Desk's drawing or Brain's
open page, only when the frame's stack is empty. The build enforces this
boundary (`bin/ahjo/tests/layout.rs`).

Revisit the one-repository choice when either is true:

1. a product gets users outside this machine, with its own release rhythm;
2. the kit has been stable long enough to version.

## The app's zoom

The app's zoom (`zoom::app`, the `size` setting) is the window's own scale in
GPUI. `vendor/gpui-pre` adds this scale to the GPUI release this repository
pins (`Window::set_ui_scale`). The added lines are marked `Ahjo:` in its
`window.rs` and `platform.rs`.

The zoom works as a browser's zoom does. GPUI multiplies the display's scale
factor by the zoom, and divides the viewport and every input position by it.
So every measure grows together: tokens, a page's own pixels, what a canvas
draws, and a measured text width. No view needs to know the zoom. A layout
that is right at 100% is right at 130%.

GPUI's rem size is not used. It would scale only what is written in rems, and
the apps size everything in pixels, much of it computed from measured widths.

`vendor/gpui-pre` carries a few other changes of Ahjo's, each marked `Ahjo:`
where it is made, such as an icon whose PNGs are RGB being shown (the
`image` crate takes only RGBA ones). When you raise `gpui-pre` to a new
release, carry every `Ahjo:` change over to it, not only the zoom's
(`grep -rn "Ahjo:" vendor/gpui-pre/src`).

## Why this shape

Many agents work on Ahjo at the same time. This shape does three things for
them:

- It keeps one piece of work inside one directory.
- It limits a build to the area being changed.
- It turns the boundaries from a convention into something the build refuses
  to break.

## Errors

Every error has one shape, defined in `core`: a stable `code` and a `message`
for people. Each area owns its codes in its `contract`. Routes, commands and
the app all use that shape. Nothing returns a bare string.

The command line reports how a command ended in its exit code:

- 0: done.
- 1: the command ran and failed, or its answer says that what it did does
  not hold (an output field marked `x-ahjo-cli-ok` is false, as relay
  apply's `valid`).
- 2: the command line was wrong (`bad_arguments`).
- 3: no node answers (`no_node`).

With `--json`, the command prints its result as JSON on stdout. It prints a
failure as the error shape on stderr: `{"error": {code, message}}`.

## Sessions survive

Terminal sessions belong to the holder process, not to the node. Installing,
upgrading or restarting Ahjo never stops a session.

A relay run goes on across a restart too. Stopping the node leaves each
working seat in its session and blocks the run as `coordinator_shutdown`,
marking the block with the `restart` resume policy when it names every seat
left working. The next node reattaches to those seats without sending the work
again, as it does after a crash. Only a block so marked is taken up this way:
any other block waits for the user, and so do a shutdown that overtook an
abort and a block written by a node older than this rule. A restart never asks
a seat that stopped short to go on; that seat waits for the user as it
does in a live run.

A command step's command is the node's own child, so it stops with the node:
a stop ends its whole process group, and on Linux a crash kills its shell
(what the shell started in the background may outlive it). The command may
have done half its work, so a restart never runs it again by itself: a
stop blocks the run with the explicit resume policy and a crash with
`command_interrupted`, and the user's resume runs it again as a new
attempt.

When a node attaches a control client, tmux records the session as active.
Ahjo keeps the pane's earlier output time until the pane writes again.

## Install and upgrade

`ahjo install`, `ahjo upgrade` and `ahjo uninstall` are the binary's own verbs,
not commands of an area. They put the binary itself in place and restart the
node, so no node can own them. They have no MCP tool, because a node upgrading
itself would be stopped by its own restart before it could reply.

On Linux and WSL, the node runs as a systemd user unit. The unit is named
`ahjo`, unless `--unit` names another. It runs
`<root>/bin/ahjo serve --listen <addr>` with `KillMode=process`. So a restart
signals only the node, and a tmux server the node started keeps running.

- **Install** does the following:
  1. copies the build, and the app if `--app` is given, to `<root>/bin`
     (`<root>` is `~/.local` by default);
  2. writes the unit, enables it and starts it;
  3. waits until `/api/health` reports the build's version from the unit's
     own process (`pid`, systemd's `MainPID`), not another node on the port.

  Run again with nothing changed, install changes nothing. If the unit is
  already running another build, install refuses, because that is an upgrade.
- **Upgrade** refuses a unit without `KillMode=process`, before it changes
  anything. Otherwise it:
  1. reads the binary and the address from the unit's `ExecStart`;
  2. sets the installed build aside;
  3. puts the new build in its place;
  4. restarts the unit.

  If the new node is not healthy in time, upgrade stops it, puts back the
  build it set aside, with each stored relay, layout and comments file the
  new node upgraded as the old build wrote it, starts it, and fails with
  `upgrade_failed`. Once the new node is healthy, upgrade deletes the old
  build.

  The relays area brings every stored relay, layout and comments file (live,
  archived and kept in `history`) to the current schema once as the node
  starts. It keeps each old file beside it (`<file>.bak`) until a later
  start finds the file current, so a failed upgrade has them to put back. A
  file that will not upgrade stays as it was and is a failure among the
  node's events (`ahjo host show --full`, the Host page).
- **Uninstall** stops and disables the unit. It removes the unit and the
  binaries its `ExecStart` names. Sessions, and the node's config and state,
  stay.
- **Version.** A build's version is the package version plus its commit, such
  as `0.0.1+8cdb58b`. It shows in `ahjo --version`, in `ahjo version` and in
  the health response.
- **The address.** A node records the address it bound in its config folder
  (`listen`). So `ahjo` commands on the same machine reach the node without
  `--node`.
- **Apps for other machines.** A node serves the Windows builds of Swarm, Brain
  and Desk made from its own commit, and of `ahjo` itself. Another machine on
  the tailnet installs them from that node, and so stays in step with it. It
  only reaches the node and runs none of its own. Nothing is published.
  - `ahjo upgrade --windows-apps <dir>` checks that each app carries the new
    build's version. It puts the apps in `<root>/apps/windows/<version>/` with
    a manifest of sizes and SHA-256s. It removes every other version.
  - The node serves the manifest at `/apps/<platform>`, and each file the
    manifest names. It also serves `/install.ps1`. That script points at the
    node by the address the request used, and at `[node] desk`.
  - `irm <node>/install.ps1 | iex` puts the apps in `%LOCALAPPDATA%\Ahjo`, with
    an `install.json` that names the node. It sets Swarm's node and Desk's
    first desk, and adds Start-menu entries. It puts that folder on the
    user's `PATH`, so `ahjo` runs in any terminal, and ends with `ahjo
    version` to show the node answers. It needs no administrator rights.
  - `ahjo` with an `install.json` beside it talks to that node when no
    `--node` names one. On Windows `ahjo install`, `upgrade` and `uninstall`
    refuse with `not_here`: the apps' Update brings `ahjo.exe` too.
  - The rest of a machine's setup, its agents' skill and harnesses, is an
    agent's work with the user: `README.md`, Set up a machine with an agent,
    tells that agent how. The script does only what every machine needs.
  - An app with `install.json` beside it asks the node for its build at these
    times: at start, when its window comes forward, and, for Swarm only, when
    its link opens or is refused. When the node's build differs from the app's
    own, the app shows Update in its chrome.
  - Update fetches every file and checks each one. It renames the running
    files aside, because Windows lets a running program's file be renamed but
    not replaced. It puts the new files in place and restarts the app with its
    arguments. In Swarm, the unsaved-work guard runs first.
  - When a node refused the app's protocol, the app says so, with Update as
    the action.
  - The user's own apps have no `install.json` and never update this way.

`deploy/` holds the user's own machine's setup:

- `ahjo.service`, as `ahjo install --root ~/.local/share/ahjo` wrote it,
  linked into `~/.config/systemd/user`. It listens on 127.0.0.1:7310. Windows
  Tailscale serves that as tailnet port 7300.
- the ChatGPT tunnel's unit and profile. They reach the node's `/mcp/chatgpt`
  tool set through the connectors' door.
- `ahjo-mcp-tunnel.example.yml`, a Cloudflare tunnel config publishing only
  the `claude`, `grok` and `assistant` tool sets for those connectors behind
  Cloudflare Access, through the connectors' door. The node must list that
  hostname in `[node] names`. The user's own copy, which names the real
  hostname and tunnel, lives outside this public repository.

The tunnels reach the node at its connectors' door (`[node] connectors`, a
second loopback listener) and not at its own port. The door serves the tool
sets and nothing else. Every call through it is logged with `door=connectors
set=<set>`, and every call through it, reads too, is recorded with its
arguments in `connector-calls.jsonl` in the node's dir (its line's fields,
version 1, are listed at `RECORD_VERSION` in `kit/node-kit/src/mcp/notice.rs`;
it is raw data, kept whole and append-only, per `/srv/AGENTS.md` Data
models), each saying whether it changes something (a set's own write tool, or a forwarded brain tool not
marked read-only): what the chats ask for is the material for tuning the
connectors (ahjo-8zt8, AH77). A change the user asks for in a
chat is routine and is not mailed (Perttu, 2026-12-06: "Only mail me if I
need to do something or really know something"). `notify_command` gets a
`connector_write` notice only for a tool the set lists in `alerts` (none of
the connectors' sets lists one: launching an agent from a chat is daily use,
2026-12-07), for a write that could not be recorded, and for a client the
door has not seen before: its set, its User-Agent's product and the
Cloudflare Access user, kept in `connector-clients`. That last
one is what tells the user of a stolen connector credential used from
another client, on its first message, even a read. A set may also mark a call's
arguments before it runs (`mark`): Swarm's connector sets start a launch's
brief and a reply's text with a `[from ChatGPT · Ahjo connector <set> · call
<id> · <time>]` line, the shape `/srv/AGENTS.md` gives every message between
agents, so the
agent and its session's history can tell what came from a chat from what the
user typed (ahjo-8zt8); the record keeps the arguments as the chat sent them. A notice runs alongside
the call, and a failure to send it is logged, not the call's.

The node refuses on every route a request Tailscale Funnel brought from the
public internet (`serve::trust`). A Cloudflare tunnel is not Funnel: what it
lets through is Access's decision.

A remote tool set runs every command as the user, as VISION's "No permissions
inside Swarm" says. Its guards are at the edges: the tunnel or Access decides
who reaches the node, and the client asks the user before any tool not marked
read-only. The node adds no logins or per-user checks (AH44, ahjo-5va); what a
connector can change is the set's own tool list, and the user is told of each
change (ahjo-awgu).

The `change-ahjo` skill has the steps.

`bin/ahjo/tests/install.rs` runs install, upgrade and uninstall against a
stand-in `systemctl` on `PATH`. The test uses a node, a tmux server and a
session of its own.

## Tests

An area's tests live in its crates and run against `testkit`. `testkit` starts
a node with only the named areas, on a port and a tmux server of its own. The
node's home is the test's own, and so is the test process's (`HOME` and the
XDG folders). A program an area runs on the user's own state (`[terminals]
bd`) is one that is not there unless the test's config names a stand-in, so a
test that forgets fails rather than reading the user's stores.
A node built for tests (`check-outputs`, which `testkit` turns on) checks
every command's answer against the output schema it publishes and stops
the process at the first mismatch, so every area test is also a contract
test for the commands it reaches. What each command does (its effect, and
whether it reaches beyond this machine) is a reviewed list in
`bin/ahjo/tests/effects.txt`.
`bin/ahjo` holds the few tests that need the whole binary.
