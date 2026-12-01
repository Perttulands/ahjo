# brain_delete: retire a brain page as a commit

Proposal for ahjo-2gs. Delete this file once the tool ships or the
proposal is dropped.

## Problem

A remote assistant (Grok, Claude) on `/mcp/assistant` can find, read and
save brain pages, but it cannot remove one. Corpus hygiene needs removal:
retiring superseded research, pruning a source whose plan was abandoned,
and merging a duplicate into the page that survives.

As of 2026-12-01 these are the routes an assistant has, and why none of
them is right:

- **`brain_write`** only rewrites a page that already exists
  (`Corpus::existing`). It cannot remove one, and blanking the page would
  leave an empty file that `brain check` and search still see.
- **`swarm_change file_delete`** reaches the corpus, because `/srv` is a Files
  root. It unlinks the file without staging or committing, so the corpus
  is left with a stray uncommitted deletion that no writer owns, and
  `brain_write` refuses nothing because of it. Nobody is told that a
  page's links now dangle.
- **GitHub `delete_file`** on `Perttulands/context-library` goes around
  the node entirely, and the corpus on this machine would then diverge
  from its remote. In the ahjo-2gs attempt Grok's GitHub connector could
  not see the private repository at all.
- **`session_launch`** with a brief to a local agent that runs `git rm` and
  `brain commit` works (it is how ahjo-2gs was cleaned up), but it spends
  a whole agent session on a single commit.

## The tool

`brain_delete`, a command in the brain area beside `brain_write`, and
listed in the `ASSISTANT` tool set next to it.

```json
{
  "name": "brain_delete",
  "description": "Remove a page as a commit. Pass the page's newest commit hash (the first in brain read's history) as base to guard the removal. Refused while other pages still link to it.",
  "inputSchema": {
    "type": "object",
    "additionalProperties": false,
    "required": ["path", "summary"],
    "properties": {
      "path":    { "type": "string", "description": "Page path relative to the corpus." },
      "summary": { "type": "string", "description": "Commit message: why the page goes (superseded by, abandoned, merged into)." },
      "base":    { "type": "string", "description": "The page's newest commit hash: the first in brain read's history." }
    }
  },
  "annotations": { "destructiveHint": true }
}
```

It answers `BrainDeleted { node, commit }`, the same shape as
`BrainSaved`.

### Behaviour, mirroring `brain_write`

It follows `history::save` step by step, with `git rm` where the save
writes the file:

1. Resolve `path` with `Corpus::existing`. A missing page, or a path
   outside the corpus or under a dot folder, is refused just as a save is
   refused.
2. Hold the same `saving` lock, so a delete and a save never interleave.
3. When `base` is given, refuse with `409` if the page's newest commit is
   not `base`.
4. Refuse with `409` when `git status --porcelain -- <path>` shows an
   uncommitted change, so the operator's work in progress is never
   committed as a deletion.
5. Refuse with `409` while other pages link to the page, by its file stem
   or by one of its `aliases`, and name the pages that link to it. The
   caller fixes those pages with `brain_write` first. This is the one
   check `brain_write` has no counterpart for. Without it, every delete
   leaves dangling `[[links]]` for the gardener to discover later.
6. Run `git rm -q -- <path>` and then commit that path alone, as the
   operator, with `summary` as the message. When the commit fails, put
   the file back with `git reset -q -- <path>` and
   `git checkout -- <path>`.
7. Answer with the new commit.

### Decisions in it

- **`summary` is required.** A save can default its message to
  `Edit <path>`, but a removal with no stated reason leaves the history
  unreadable.
- **Effect: `Destroys`.** Git still holds the page, but the assistant has
  no tool that can bring it back, so from where the caller stands the
  removal is permanent. `destroys` also makes ChatGPT and Grok ask the
  operator before each call, which is right for a removal.
- **One page per call.** Batch removal invites a bad search result to
  wipe a whole folder. Merges and retirements are rare enough that
  removing one page at a time costs nothing.
- **No soft delete or archive folder.** Git history is the archive. Moving
  dead pages to an archive folder would keep them in search and in
  `brain check`.

## Usage

Retiring a superseded page:

1. `brain_search` for the page's slug and aliases, to find the pages that
   link to it.
2. `brain_read` each page that links to it. Remove or redirect the link
   and save the page with `brain_write`, passing its `base`.
3. `brain_read` the page itself and take its newest commit hash.
4. `brain_delete { path, base, summary: "Superseded by <slug>: …" }`.

When step 4 is refused because other pages still link to the page, its
error names them, so the caller goes back to step 2.

## Open question

`ARCHITECTURE.md` describes Citadel's write route as the brain's one
writer, and says that route runs `brain check` before each commit. The
node's `brain_write`, however, commits straight to the corpus with git
and does not run `brain check`. `brain_delete` would inherit the same
gap. Two fixes would settle it, and each should be decided once for both
tools:

- Run `brain check` on the changed path inside the node.
- Route both tools through a Citadel `delete` route, which Citadel does
  not have today.
