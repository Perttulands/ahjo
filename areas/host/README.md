# Host

Host is the part of Ahjo Swarm that looks after the machine Swarm runs on.
It shows how the machine is used, cleans up its disks, and shares out its
processor, memory and graphics card among the jobs that ask for them. This
page says what Host is for and what good looks like, not how Host works.

## What Host is for

This machine has a powerful processor and graphics card, and many agents,
services and jobs run on it at once. Host makes sure that work runs when
there is room for it, that the machine is not overloaded, and that queued
work runs when the machine would otherwise sit idle. Host also keeps a
record of what happened on the machine, so that anyone can understand how it
is used and find the cause of a problem.

## What good looks like

1. **The machine keeps working without anyone acting.** Day to day, nobody
   has to open a page, read a graph or act on a message for things to keep
   running. Each folder that grows belongs to a project, and that project
   sets the rule for what in it may be deleted and when. Host deletes by
   those rules on its own, not because someone asked an agent to clean up.
2. **Work runs when there is room, and idle time is used.** Every job that
   needs a large share of the processor, memory or graphics card asks Host
   for it, and Host runs it when there is room, so the machine is never
   overloaded. Work that can wait is queued and runs when the machine is
   free, such as overnight. When there is not room for everything, work the
   user is doing at the keyboard goes first, then the work of agents in open
   sessions, then queued work. Host runs the work it is given. It never
   makes up work of its own.
3. **Load is understood by who causes it.** Host keeps a history of how the
   processor, memory, graphics card and disks are used, by project, session
   and job, not only as machine totals. It includes programs that run on
   Windows, such as Unreal. Host does not admit those programs, but it
   counts what they use when it decides whether other work has room. From
   that history a person or an agent can say what happened and why.
4. **The page and the commands explain the machine.** Swarm's Host page
   shows clearly what the machine is doing now and what it did before. The
   `ahjo` command line and its MCP tools answer the same questions and can
   change what runs, so an agent can understand and tune the machine's use
   as well as a person can on the page. Nothing needs to be looked at for
   the machine to keep working; the page and the commands are there to
   understand it and to make it better.
5. **Problems are fixed where they start.** When a problem comes back, the
   fix is a change to the rule or the code that caused it, not another round
   of cleanup by hand.
6. **Host has few parts.** Every scheduled job, check and alert is one more
   thing to maintain. Host uses as few as it can and adds one only when an
   existing one cannot do the work. Three scheduled jobs are better than
   ten.
7. **The user hears only what needs them.** A problem goes to the project
   that owns it. The user is told only when a step needs them and no agent
   can take it, such as one that needs root or money.

## Limits

- The WSL disk grows only when the user decides it should. Until then the
  space inside it is reused, not added to.
- Host deletes only what a project's rule says may go. When those rules do
  not free enough space, the project that owns the folder is told and
  changes its rule; Host does not delete beyond the rules.
- Host shares out the processor, memory and graphics card of this machine.
  It is built so that it can later share work across more machines.

## What belongs to Host

- **Deciding when a job may run** belongs to Host. It is the one place that
  admits work to the processor, memory and graphics card, for every agent
  and service, including media-gen.
- **landmass-host** owns how this machine is set up: what starts at boot,
  and the WSL and Windows settings. Host does not change that setup.
- **Athena's gate** wakes Athena when work across projects has stalled. It
  watches work, not the machine. Host does not add a second way to wake
  agents.
