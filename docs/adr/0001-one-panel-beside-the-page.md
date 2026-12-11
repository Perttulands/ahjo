# One panel for everything opened beside a page

Everything a page opens beside another page stands in the window's one
panel, which the shell owns (`Host::show_panel`, `kit/app-kit/src/panel.rs`).
It shows one content at a time, and Back brings back the content it opened
over. We chose this because surfaces that pages owned themselves had each
grown their own look, keys, layout and dismissal, and duplicated features
such as Files beside the Files page. One panel has one of each, one place to
fix them, and keeps the work beside it visible.

## Considered options

- **Surfaces owned by each page** (a dock, views beside the page drawn by the
  page that asked, drawers over the terminals, a page's own column). We had
  these and dropped them for the reasons above.
- **Several panels at once.** Rejected: one visible panel gives up showing
  two things beside the work in exchange for one set of controls.

## Consequences

- Layers over the page (Overview, Peek, a rename in place) are a separate
  thing. Peek stays over the page because it is a glance.
- The shell's left column, where pages lend side sections
  (`Host::lend_side`), is a separate thing too.
