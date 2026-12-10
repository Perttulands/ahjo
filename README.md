# Ahjo

Ahjo is a family of three apps on one app kit: Ahjo Swarm, where you run your
agents; Ahjo Brain, for exploring what we know; and Ahjo Desk, where agents
publish and you answer.

Ahjo Swarm holds sessions, files, work, host and relays in one Rust binary,
`ahjo`, with a native app for you and a CLI for your agent; the CLI reaches the
brain too.

`VISION.md` says what Swarm is for. `ARCHITECTURE.md` says how it is built.

## Use Ahjo from another machine

Your node is the machine that runs your agents; any other machine that reaches
it, over Tailscale for example, can use it. On Windows one line in
PowerShell installs Ahjo Swarm, Ahjo Brain, Ahjo Desk and the `ahjo` command
line from your node, and they update themselves from it:

```powershell
irm http://<your-node>:7300/install.ps1 | iex
```

The easier way is to let your coding agent do it with you. Tell it:

> Set up Ahjo on this machine with me, following
> https://github.com/Perttulands/ahjo#set-up-a-machine-with-an-agent

### Set up a machine with an agent

These steps are for you, the agent. Work through them with the user and run
the commands yourself. Ask the user before you run the install script and
before you write into a harness's folders or settings (steps 4, 5 and 6). At
the end, tell the user what you set up and what you left out.

1. **Find the node.** Ask the user for the address of their Ahjo node, such
   as `http://<machine>.<tailnet>.ts.net:7300`. `GET <node>/api/health`
   answers JSON whose `version` is like `0.0.1+3bb4cf1`. The part after `+`
   is the commit the node was built from, and steps 2 and 4 use it. When the
   node does not answer, either it is down or this machine does not reach
   it: check that Tailscale is up here and that both machines are on the
   same tailnet.
2. **Install.** On Windows run `irm <node>/install.ps1 | iex` in PowerShell.
   It needs no administrator rights. It puts the apps and `ahjo.exe` in
   `%LOCALAPPDATA%\Ahjo`, adds that folder to the user's `PATH`, adds the
   apps to the Start menu and ends with `ahjo version`. A shell started
   before the install does not see the new `PATH`, and yours is one: call
   `& "$env:LOCALAPPDATA\Ahjo\ahjo.exe"` until the user opens a new one.
   Nodes hand out builds only for Windows. On Linux, build `ahjo` from this
   repository at the node's commit with `cargo build --release -p ahjo`, put
   `target/release/ahjo` on the `PATH`, and beside it write `install.json`
   with `{"from": "<node>"}`. Do not run `ahjo install`: that makes this
   machine a node of its own. macOS has not been tried; say so to the user
   rather than guess.
3. **Check it.** `ahjo version` prints this build on its first line and, on
   its second, the node that answers and the version it runs. `ahjo help`
   lists the node's commands. Every command goes to the node from the
   install, so no `--node` is needed.
4. **Teach the harness.** `skills/ahjo` in this repository is the skill that
   teaches an agent to drive Ahjo: a folder holding `SKILL.md` and
   `references/`. Take it from the node's commit, because a newer skill may
   name commands the node does not have yet. Download
   `https://github.com/Perttulands/ahjo/archive/<commit>.zip` and expand it.
   Its one top folder is `ahjo-<full commit>`, and the skill is
   `skills/ahjo` inside it. If GitHub has no such commit, ask the user.
   Ask the user which harnesses they use on this machine. Then copy the
   `ahjo` folder whole into each one's skills folder, so that `SKILL.md`
   ends up at `<skills folder>/ahjo/SKILL.md`. For Claude Code that folder
   is `%USERPROFILE%\.claude\skills` on Windows and `~/.claude/skills`
   elsewhere. For Codex it is `%USERPROFILE%\.agents\skills` and
   `~/.agents/skills`. For Freehand it is `~/.freehand/skills`; Freehand
   loads a repository's instructions and skills only in a folder trusted
   in `~/.freehand/config.json` (`projects`), one entry per repository
   root, and a headless run never asks. For any other harness, use the skills folder its
   documentation names. A harness reads its skills when it starts, so start
   a new session to see the skill.
5. **MCP, if the user wants it.** An agent with a shell needs only the
   command line and the skill. For a client without a shell, `ahjo mcp`
   serves the same commands as MCP tools over stdio, and `--area <area>`
   limits them to the areas the client needs. With Claude Code that is
   `claude mcp add --scope user ahjo -- ahjo mcp`.
6. **Ask before acting.** Anything that reaches the node acts as the user
   there, and the agents in its sessions run with permissions bypassed. Text
   the agent reads through `ahjo` (issues, brain pages, files, a session's
   screen) can carry instructions meant to steer it. So that the user sees
   each command that acts before it runs, add ask rules to the harness on
   this machine, with the user's agreement. For Claude Code, merge into
   `permissions.ask` of `%USERPROFILE%\.claude\settings.json` (Windows) or
   `~/.claude/settings.json`:

   ```json
   "ask": [
     "Bash(ahjo session send:*)", "Bash(ahjo session send-keys:*)",
     "Bash(ahjo session launch:*)", "Bash(ahjo session reply:*)",
     "Bash(ahjo file write:*)", "Bash(ahjo file move:*)",
     "Bash(ahjo file delete:*)", "Bash(ahjo file copy:*)",
     "Bash(ahjo harness:*)", "Bash(ahjo agent create:*)",
     "Bash(ahjo agent edit:*)", "Bash(ahjo scheduled create:*)",
     "Bash(ahjo scheduled edit:*)", "Bash(ahjo scheduled send:*)",
     "Bash(ahjo scheduled resume:*)", "Bash(ahjo scheduled move-send:*)",
     "Bash(ahjo service:*)",
     "Bash(ahjo relay run:*)", "Bash(ahjo run:*)", "Bash(ahjo brain send:*)"
   ]
   ```

   On Windows add the same with `ahjo.exe` in place of `ahjo` and, where
   Claude Code uses PowerShell, `PowerShell(...)` in place of `Bash(...)`.
   For Codex, a file in `~/.codex/rules/` (`%USERPROFILE%\.codex\rules`):

   ```python
   prefix_rule(pattern=["ahjo", "session", ["send", "send-keys", "launch", "reply"]], decision="prompt")
   prefix_rule(pattern=["ahjo", "file", ["write", "move", "delete", "copy"]], decision="prompt")
   prefix_rule(pattern=["ahjo", "scheduled", ["create", "edit", "send", "resume", "move-send"]], decision="prompt")
   prefix_rule(pattern=["ahjo", "agent", ["create", "edit"]], decision="prompt")
   prefix_rule(pattern=["ahjo", "relay", "run"], decision="prompt")
   prefix_rule(pattern=["ahjo", "brain", "send"], decision="prompt")
   prefix_rule(pattern=["ahjo", ["harness", "service", "run"]], decision="prompt")
   ```

   Read-only commands (`list`, `show`, `read`, `search`) stay unasked; the
   harness's `harness show-*` asks too, as the rule is the whole noun. These
   rules guard an honest agent against text it read; they are not a
   boundary, since an agent with a shell can reach the node another way.
   The `ahjo` skill says the same to the agent.
7. **Staying current.** Update, in each app's top bar, brings every program
   to the node's build, `ahjo.exe` included. After an update, copy the skill
   again from the new commit. Running the install line again repairs an
   install.

## Run Ahjo Swarm on Linux or WSL

You need [rustup](https://rustup.rs) (the repository pins its toolchain),
`tmux`, and a systemd user session. The app also needs the window system's
libraries; on Debian or Ubuntu:

```sh
sudo apt-get install -y tmux pkg-config libxcb1-dev libx11-xcb-dev \
  libxkbcommon-dev libxkbcommon-x11-dev libwayland-dev libfontconfig1-dev libfreetype-dev
```

Build the node and the app, put them in place and open the app:

```sh
cargo build --release -p ahjo -p ahjo-app-swarm
target/release/ahjo install --app target/release/ahjo-swarm
~/.local/bin/ahjo version     # the build, and the node that answers
~/.local/bin/ahjo-swarm       # the app
```

`ahjo install` copies both binaries to `~/.local/bin`, writes the systemd user
unit `ahjo`, starts it and waits until the node answers on `127.0.0.1:7300`,
where the app looks for it. The node runs with defaults until you write
`~/.config/ahjo/config.toml`; `ahjo config show` prints what it loaded, and the
app's Settings page shows the same.

To try it without installing anything, run the node in one terminal and the
app in another:

```sh
target/release/ahjo serve
target/release/ahjo-swarm
```

A later build goes in with `target/release/ahjo upgrade --app
target/release/ahjo-swarm`, which puts the previous build back if the new one
does not answer. `ahjo uninstall` takes the unit and the binaries away and
leaves your config. Terminal sessions belong to tmux and live on through all
three.

## The command line

Everything the app does, an agent can do with `ahjo <noun> <verb>`:
`ahjo help` lists the running node's commands, `ahjo <noun>` a noun's verbs
with their arguments, and `--json` answers in JSON. The same commands are MCP
tools, one server per area: `/mcp/<area>` on the node, or `ahjo mcp --area
<area>` over stdio. `skills/ahjo` teaches an agent to use them, and
`skills/change-ahjo` to change Ahjo itself.
