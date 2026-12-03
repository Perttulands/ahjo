# Ahjo

Ahjo is three apps on one app kit. Ahjo Swarm is the user's agent
workspace: terminals, files, work, host and relays in one Rust binary, used
through a native app and the `ahjo` CLI, which also reaches the brain. Ahjo
Brain and Ahjo Desk are standalone apps. `VISION.md` says what Swarm is for,
`DESIGN.md` what good looks like in the app, `ARCHITECTURE.md` how it is built
(its boundaries and Kit), `GLOSSARY.md` what its words mean and `CODING_STANDARDS.md` what a review holds a
change to. `skills/change-ahjo` says where a change lives, how to build and
check it, and how it reaches the user's machine.

## The user works on this machine while you do

- The user's tmux sessions survive everything you do. Tests start their own
  tmux servers and Ahjo nodes through `kit/testkit` and act only on those,
  never on the real fleet or the real Tailscale. A test needs only Rust and
  tmux: any other program (`bd`, `gh`, a harness) is a fake the test writes.
- Other agents run at the same time. Pick unique scratch names and ports.
- Build and test through `heavy run --memory <GiB>`.

## Stop before building

Three cases mean the decision is not yours to make in code. Stop and get it
from whoever leads the work, and from the user when it changes how
something feels to use:

- The change would break a boundary `ARCHITECTURE.md` lists.
- The work needs an interaction shape no kit element has (`ARCHITECTURE.md`,
  Kit). Extending an element that has the shape is ordinary work in `kit/`.
- The work reverses a behaviour that `DESIGN.md`, `ARCHITECTURE.md` or an ADR
  states.

## Owning a piece

You own an outcome, such as a page being good on its journeys, and keep going
until it is. Fix what you find where it lives, in any directory. Push to main
when the crates you changed pass the checks; CI runs the whole workspace, and a
red main is fixed forward by whoever broke it. Tell the other owners only when
you change a `contract` or `kit/` interface they use. File a bead only for work
you will not finish yourself.

When the user corrects the work or states a preference in your session rather
than on the desk, carry it to the brain page it corrects before the task ends
(`brain-update`, "When Perttu corrects you in a session"); nothing else will.
Lessons that would help work outside Ahjo go to the brain too.

For anything on screen, run the app against a node of your own on a private
display and look at the screenshot. A passing test does not show that a page
is good.

## Checks

Before pushing: `cargo fmt --check`, then `cargo clippy --all-targets -- -D warnings` and
`AHJO_REQUIRE_TMUX=1 cargo nextest run` for the crates you changed (`-p <crate>`),
as CI does: every test in a process of its own, many at once
(`.config/nextest.toml`). If `tmux` on `PATH` is a wrapper that refuses
`kill-server`, set `AHJO_TMUX` to the real binary. Write a test for behaviour that could break again, not for how
something looks. A red CI run is never rerun to green: chase a flake by reading the code and
making the test deterministic, whoever's change it surfaced on.
