# Slice 03: Manual and wiki documentation

## Status

done

Completed on 2026-12-14 after risk-first and two-axis (Standards/Spec) review via parallel sub-agents. Review P2 findings fixed: wiki log entry moved to the newest-first top of the log, `updated:` frontmatter bumped on the subsystem page, and the manual terminal-variance sentence qualified for the pre-login no-op. Wiki lint (exit 0) and `mkdocs build --strict` pass. This completes the slash-command history feature (slices 01–03).

## Suggested branch name

`feature/slash-command-history`

## Parent

[Slash Command History PRD](prd.md)

## Type

AFK

## Triage label

`ready-for-agent`

## User stories covered

11 from the parent PRD, plus the definition-of-done requirement that user-visible behavior changes update the manual in the same change.

## What to build

Document the new recall keys for players. `docs/manual/ui.md` gains the Shift+Up/Shift+Down slash recall next to the existing "After login, Up and Down recall prior commands you typed" sentence: Shift+Up/Shift+Down recall client slash commands, plain Up/Down recall game commands, slash recall works before login too, and the terminal encoding limitation (some terminals cannot encode Shift+arrows and the combination does nothing there) is stated.

Record the manual change in the wiki log (`docs/wiki/log.md`) with an `update` entry. Validate the docs with the repo's docs build (`mkdocs build --strict`) and run wiki lint. No new wiki concept page is needed for input handling.

## Acceptance criteria

- [x] `docs/manual/ui.md` states both key mappings (game ring on Up/Down, slash ring on Shift+Up/Down), slash recall availability before login, and the terminal encoding limitation.
- [x] `docs/wiki/log.md` has one `update` entry for the manual change.
- [x] `mkdocs build --strict` passes after the docs change.
- [x] Wiki lint passes.
- [x] No live BatMUD connection or user-local config access is needed.

## Implementation handoff

**Contracts from slices 01–02**

- The shipped key mapping and pre-login availability are fixed by slices 01 and 02; the manual text must match them exactly. If implementation diverges, update the manual to describe what shipped rather than the plan.

## Implementation knowledge from Slice 01

**Implementation knowledge from Slice 01 (Separate slash-command recall ring)**

- **Contracts/seams:** The shipped key mapping is fixed: plain Up/Down = game ring (login-gated), Shift+Up/Down = slash ring (not login-gated). Slash recall before login becomes user-visible only after slice 02 records pre-login submissions; word the manual accordingly.
- **Decisions/traps:** The PRD's "no-op" wording for terminals without modified-arrow encoding is imprecise: such terminals deliver Shift+Up/Down as plain Up/Down, so the combo browses the game ring (when logged in) instead of doing nothing. State that in the manual instead of "no-op".
- **File/API map:** `docs/manual/ui.md` line 15 (extend or replace the "After login, **Up** and **Down** recall prior commands" sentence with the Shift+Up/Shift+Down slash recall), `docs/wiki/log.md` (one `update` entry; see the wiki skill for the entry schema). Validate with `.venv-docs/bin/mkdocs build --strict` and run wiki lint. No source changes.

## Implementation knowledge from Slice 02

**Implementation knowledge from Slice 02 (Slash recall before login)**

- **Contracts/seams:** Pre-login slash recall now ships: `docs/manual/ui.md` can state that Shift+Up/Shift+Down recall client slash commands both before and after login.
- **Decisions/traps:** Nothing typed at the `Password:` prompt is ever recorded, even slash-prefixed lines; login name, server choice, and password never enter any ring. Keep any manual secret-safety wording aligned with that.
- **File/API map:** `docs/manual/ui.md` line 15, `docs/wiki/log.md` (one `update` entry); slice 03 owns both. No source changes.

## Blocked by

- [Slice 01: Separate slash-command recall ring](01-slash-recall-ring.md)
- [Slice 02: Slash recall before login](02-slash-recall-before-login.md)
