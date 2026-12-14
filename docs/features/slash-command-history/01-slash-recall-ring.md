# Slice 01: Separate slash-command recall ring

## Status

done

Completed on 2026-12-14 after risk-first and two-axis (Standards/Spec) review via parallel sub-agents. Review P2 findings were fixed: sibling ring index reset on submit, consolidated slash boundary at the pre-login dispatch site, plus app-level tests for pre-login slash browse, unknown-command recall, and pasted mixed-line routing. Gates: format, warning-clean Clippy, and 823 automated tests pass. Accepted residual risks (terminal Shift+arrow encoding variance, shared-draft cross-ring edge) are recorded in the knowledge handoffs to slices 02 and 03.

## Suggested branch name

`feature/slash-command-history`

## Parent

[Slash Command History PRD](prd.md)

## Type

AFK

## Triage label

`ready-for-agent`

## User stories covered

1, 2, 3, 4, 5, 8, 9, 10, 12, 13 from the parent PRD.

## What to build

After submitting commands while logged in, the player recalls history in two separated rings. Plain Up/Down cycles only game commands sent to BatMUD; Shift+Up/Shift+Down cycles only client slash commands. Neither ring leaks into the other. This is the core of the feature: the rings, the routing, and the keys, working end to end for the logged-in path.

The `InputState` module gains a second in-memory history ring next to the existing game ring. The slash boundary is defined once: a submitted line whose first non-whitespace character is `/` belongs to the slash ring. `push_history` routes by that boundary, so callers do not classify. Both rings keep the existing per-ring rules: empty entries and consecutive duplicates are skipped. The browse entry point becomes ring-aware (`move_history(ring, direction)`); the game ring keeps the legacy behavior so existing call sites keep their meaning. A single typed-input draft serves both rings; the known cross-ring draft-overwrite edge from the PRD is accepted, not fixed here.

Key handling routes Shift+Up/Shift+Down to the slash ring without a login gate, plain Up/Down to the game ring with a SHIFT-modifier guard so the modifier never falls through to the plain handler, and the game ring keeps its login gate. The logged-in submit path records every submitted line through the content router, so slash lines move out of the game ring and unknown slash lines (for example a typo like `/ll`) are still recorded in the slash ring.

No persistence, no Command Dispatch changes, no new dependencies. Session Lifecycle behavior is unchanged: both rings live in the same in-memory state as today.

## Acceptance criteria

- [x] Submitting `look`, `north`, then `/clear`, `/help` while logged in: Shift+Up recalls `/help` then `/clear`; Shift+Down returns to the typed draft; plain Up recalls `north` then `look`; no ring shows a line from the other ring.
- [x] A line typed with leading whitespace before `/` routes to the slash ring; a line without it routes to the game ring.
- [x] Empty submissions and consecutive duplicates do not duplicate entries in either ring; editing a history entry promotes the edited line to the typed-input draft.
- [x] Submitting `/ll` (dropped by Command Dispatch) still records it in the slash ring and recalls it.
- [x] Shift+Up/Shift+Down browse the slash ring; plain Up/Down with SHIFT held never triggers the plain handler, and plain Up/Down browses the game ring only while logged in (uploaded/pasted multi-line submit keeps routing per line).
- [x] `InputState` unit tests (existing style in the module) cover routing, per-ring dedupe, independent ring indices, ring switching, draft restore after submit, and the recorded-unknown-command case.
- [x] App-level tests drive the key handler with represented key events: Shift+Up/Down browse the slash ring, plain Up/Down browse the game ring, login gate applies only to the game ring. Existing tests that call `move_history`/`push_history` keep their meaning through the ring-aware API.
- [x] No live BatMUD connection, user-local config/log/database access, or runtime session is needed for automated acceptance.
- [x] Cargo gates pass: `cargo fmt --all`, `cargo build --all-targets`, `cargo clippy --all-targets --all-features -- -D warnings`, `cargo test --all-targets --all-features`.

## Blocked by

None - can start immediately.
