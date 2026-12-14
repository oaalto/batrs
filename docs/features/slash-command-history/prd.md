# Slash Command History PRD

## Status

accepted

The plan review for a separate slash-command history was accepted by the user; the planning lane directed this feature to `to-spec`. No implementation has happened yet. The keybindings change is user-visible and will require a manual update (`docs/manual/ui.md`) and a wiki log entry in the same change.

## Triage label

`ready-for-agent`

## Suggested branch name

`feature/slash-command-history`

## Problem Statement

The batrs client recalls submitted input through the Up/Down keys, but it keeps one single history for everything. Slash commands are mixed into that history when logged in, and they are not recorded at all before login. A player who wants to repeat a client command such as `/clear` or `/help` cannot scroll through previous slash commands on their own; they must retype them, or they accidentally recall game commands that were meant for BatMUD.

## Solution

Give slash commands their own history ring, separate from the game-command history ring. The player scrolls the slash-command ring with Shift+Up/Shift+Down. Plain Up/Down keeps scrolling only game commands for BatMUD. The slash ring is browsable before, during, and after login, because client commands already work before login.

## User Stories

1. As a player, I want to recall a previous slash command with Shift+Up, so that I do not retype commands such as `/clear` or `/help`.
2. As a player, I want Shift+Down to scroll forward through my slash commands, so that I can return to my typed draft after browsing.
3. As a player, I want plain Up/Down to cycle only my game commands for BatMUD, so that slash commands no longer interrupt my recent game-command recall.
4. As a player, I want the slash-command history to contain only slash commands, so that my game commands never appear in it.
5. As a player, I want the game-command history to contain only game commands, so that slash commands never appear in it.
6. As a player before login, I want to browse my slash commands with Shift+Up/Shift+Down, so that I can repeat client actions during the login flow.
7. As a player, I want slash commands I submitted before login to be remembered, so that they are not forgotten after use.
8. As a player, I want the slash ring to record commands even when the client drops them as unknown (for example a typo like `/ll`), so that I can recall and correct what I actually typed.
9. As a player, I want consecutive duplicate entries and empty entries skipped in both rings, so that browsing does not repeat the same line.
10. As a player, I want to keep my typed-but-not-submitted draft when I browse and return, so that navigating history does not destroy what I was writing.
11. As a player using a terminal that cannot encode Shift+arrows, I want the limitation to be documented, so that I understand why the combination does nothing there.
12. As a maintainer, I want the ring routing and deduplication logic to live behind one testable seam, so that history behavior is covered by focused unit tests.
13. As a maintainer, I want game-command history and slash-command history to keep the same in-memory lifetime as today, so that Session Lifecycle behavior does not change.

## Implementation Decisions

- **Module: `InputState` (`src/app/input_state.rs`) is the deep module that changes.** It gains a second history ring. Both rings keep the existing shape: a `Vec<String>` plus a `history_index`, with the existing dedupe rule (skip empty entries and consecutive duplicates) applied per ring.
- **Slash-command boundary, defined once.** A line belongs to the slash ring when its first non-whitespace character is `/`. `InputState` owns the classifier and routes on `push_history`, so submit sites cannot misroute. The boundary is the whole submitted line; it deliberately does not reuse Command Dispatch's per-segment parsing, because history recalls what the player typed as one line.
- **Ring-aware navigation.** `InputState` gains a ring-aware browse entry point (`move_history(ring, direction)`). The game ring is the legacy default so existing call sites and tests keep their meaning.
- **Key handling (`src/app/mod.rs`).** Plain Up/Down gain a `SHIFT`-modifier guard and stay gated on the session being logged in; that gate applies to the game ring only. New Shift+Up/Shift+Down branches browse the slash ring and are not login-gated. The existing `KeyModifiers::SHIFT` pattern from `Tab`/`BackTab` handling is reused.
- **Submit handling (`src/app/mod.rs`).** The logged-in submit path keeps calling `push_history`; routing happens inside `InputState`. The pre-login submit path starts recording slash lines in the slash ring; non-slash pre-login input (login name, server choice, password) still never enters any ring, preserving the existing secret-safety property.
- **Single shared typed-input draft.** One `current_typed_input` draft serves both rings. Accepted edge, flagged as a known simplification: browsing mid-ring A and then descending ring B can overwrite the draft with a history line instead of the typed text. Per-ring draft buffers are the upgrade path if the edge matters.
- **Recording regardless of dispatch outcome.** The submitted line is recorded as typed, even when Command Dispatch drops it as unknown. Command Dispatch parsing and effects are untouched; this feature only re-routes history bookkeeping.
- **No persistence.** Both rings live in `InputState` memory only, exactly like today: they survive session reconnects and reset when the client exits. Persistence to the Player Profile area is out of scope.
- **Known terminal limitation.** crossterm yields Shift+Up/Shift+Down only when the terminal sends modified arrow sequences; some terminals and tmux defaults do not, and the combination becomes a no-op there given the new SHIFT guard. The limitation is documented in the manual; enabling crossterm keyboard enhancement flags is a possible later fix and is out of scope.
- **No changes** to Command Dispatch, Session Lifecycle, Player Profile, the render path, or dialogs. No new dependencies.

## Testing Decisions

- A good test asserts external behavior through the public seam: calling the ring API and checking the resulting displayed input and cursor offset. It does not assert internal vectors or indices.
- `InputState` unit tests cover the new logic at its own seam, in the style of the existing history tests in `src/app/input_state.rs` (`history_moves_and_restores_typed_input`, `history_skips_empty_entries_and_consecutive_duplicates`, `history_navigation_returns_to_empty_input_after_submit`). Cover: routing by `/` prefix (with and without leading whitespace), per-ring dedupe, independent ring indices, ring switching, draft restore after submit, and the recorded-unknown-command case.
- App-level tests in `src/app/mod.rs` (module tests using `test_app_with_coordinator`, for example the reconnect test that drives `input.move_history`) cover the key-handler gate: Shift+Up/Shift+Down browse the slash ring without a login gate, plain Up/Down browse the game ring only when logged in, and the SHIFT guard prevents overlap. Existing call sites of `move_history`/`push_history` in tests are updated to the ring-aware API.
- Command Dispatch has no behavior change, so `src/command/mod.rs` tests are not expected to change.

## Out of Scope

- Persistence of either history ring across client restarts.
- Content-aware Up/Down (browsing the slash ring when the current input already starts with `/`).
- Enabling crossterm keyboard enhancement flags to force modified-arrow encoding.
- Per-ring typed-input draft buffers.
- Any change to Command Dispatch parsing, the slash command set, or dialog-internal key handling.

## Further Notes

- **Manual update:** `docs/manual/ui.md` line 15 ("After login, Up and Down recall prior commands you typed") must gain the Shift+Up/Shift+Down slash recall, note that it works before login too, and note the terminal encoding limitation.
- **Wiki:** record one `update` (or `skip` if unchanged otherwise) entry in `docs/wiki/log.md` with the manual change; no new wiki concept page is needed for input handling.
- **Slices:** `to-tickets` should split this into implementation slices in this folder, linked back to this PRD. The smallest useful split is (1) `InputState` dual-ring API with unit tests, (2) key handling and submit routing with app-level tests, (3) manual and wiki documentation update.
