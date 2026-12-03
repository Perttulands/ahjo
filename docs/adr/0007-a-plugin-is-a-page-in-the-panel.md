# A plugin is an outside program's page in the panel

Totem, a project of its own (`/srv/totem`), wanted a place in Swarm: a page
of its runtime beside the terminals, knowing which session the user is on.
Nothing about totems may be built into Ahjo (Totem's ADR 0002), and Swarm is
built from a few general pieces (`VISION.md`). So Swarm got one general
piece, a plugin point, and Totem is its first plugin. Settled with the user
in ahjo-k5m4 on 2026-12-03.

## Decision

- **A plugin is an outside program named in the config.** `config.toml`
  names each one in `[plugins]`, with the address of the page it serves:

  ```toml
  [plugins.totem]
  page = "http://127.0.0.1:8417/attach"
  ```

  The address is as the app's computer reaches it: on Windows, Windows'
  own `127.0.0.1`, whichever machine the node runs on. Ahjo never starts,
  stops or watches the program. Removing its lines turns
  it off; no `[plugins]` means no plugins. Ahjo's own parts stay areas,
  compiled in. Any local page the user names may be a plugin: the Gallery,
  the Desk or a game's tools as well as Totem.
- **It adds one thing: its page, in the panel.** The plugin's page stands in
  the window's one panel (ADR 0001), beside whatever page shows, not as a
  page or tab of its own. One plugin shows at a time: the one asked for, else the
  one shown last, else the first by name; with more than one, the panel's
  head switches between them. On Windows the page runs in the
  kit's web view, loaded from the plugin's own address. On Linux it opens in
  the system's browser, once each time the user opens it, as a web page in
  Files does there (ADR 0006).
- **Swarm tells the page one fact: the session in focus.** When the page
  loads and whenever the focused terminal window shows another session, the
  page hears the session's node, tmux id and name. Nothing else passes either way.
- **Every capability has a command.** `ahjo plugin list` says what the
  config names; `ahjo plugin open <name>` shows one in the open app's panel.
  Alt+U opens or puts away the panel's plugin from any page.
- **A plugin that does not answer is said.** When nothing answers at its
  address, the panel says so with the address instead of a blank page.

## How it is built

The plugins area (`areas/plugins`) holds the point. Its node side reads
`[plugins]`, its own config section as every area reads its own, and serves
`plugin_list` and `plugin_open`; `plugin_open` shows the plugin through view
control (`view_open` with `page = "plugins"` and `plugin`). Its app side is
a page without a tab, as the brain's is: it owns the chord and shows the
plugin's page in the panel, and it reads the focused session from the
Sessions page's read model (`SessionList::focused`).

On Windows the page is told the fact in the page itself, by a script the
app runs there:

- `window.ahjo.session` is `{ node, id, name }`, or `null` while no
  terminal window shows a session; it is unset until the first
  `ahjo-session` event, which comes once the page has loaded. `name` is what the `ahjo session`
  commands take (`user/name` on another user's tmux server) and lasts
  across a tmux restart; `id` is tmux's (`$3`), which does not, or `null`
  before the node has listed the session;
- an `ahjo-session` event on `window` carries the same as its `detail` each
  time it changes, and once after every load.

The page has no authority over Ahjo through the panel. It reaches Ahjo the
way any program on the machine does: its own program runs `ahjo` commands.

## Why

- **Kept small on purpose.** Before deciding, the point was stress-tested:
  it has one user, it is a contract that outlives whatever uses it, Totem
  works mostly without it, and the vision keeps other apps out of Swarm. A
  page and one fact are enough for Totem's first need (reattach a totem to
  the session in focus) and cost Swarm one area. Each later addition is a
  contract other programs will lean on, so it waits for a second user.
- **A page, not a tab.** A tab is one of Swarm's own purposes (`DESIGN.md`);
  a plugin is someone else's, used while working in a terminal, which is
  what the panel is for (ADR 0001).
- **Its own address, not the app's scheme.** A web page in Files comes
  through the app's scheme so it gets only its folder (ADR 0006). A
  plugin's page is its program's: it needs that program's origin to call
  it, and gets nothing of Ahjo's.
- **Plugin, not extension.** Plugin is the word people use for an outside
  program a host shows and does not own.
- **Its own area, not the node's.** The node's own commands are those every
  node needs whatever it serves (config and view control). The plugin point
  is a part of Swarm like any other: its own config section, MCP server
  (`/mcp/plugins`) and page, off with `enabled = false`.

## Left out

Each of these waits until a second plugin needs it:

- marks on a session in the rail (Totem's `TOTEM-01`);
- entries in a session's menu (Totem's "Attach a totem");
- a plugin's commands forwarded as MCP tools, as the brain bridge's are;
- more facts for the page than the session in focus, and any way for the
  page to call Ahjo;
- Ahjo starting or watching a plugin's program;
- the focused session on Linux, where the page is in the browser.
