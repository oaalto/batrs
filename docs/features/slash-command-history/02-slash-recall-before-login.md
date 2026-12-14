# Slice 02: Slash recall before login

## Status

done

Completed on 2026-12-14 after risk-first and two-axis (Standards/Spec) review via parallel sub-agents. Review findings fixed: game-ring leak regression guard in tests (login name, choice, and password verified absent after login), a recording guard at the Password prompt (slash-prefixed lines typed there are never recalled), and Choice-state coverage. Gates: format, warning-clean Clippy, and 827 automated tests pass. Knowledge handoff delivered to slice 03.

## Suggested branch name

`feature/slash-command-history`

## Parent

[Slash Command History PRD](prd.md)

## Type

AFK

## Triage label

`ready-for-agent`

## User stories covered

6, 7 from the parent PRD.

## What to build

Slash commands stop being forgotten before login. The pre-login submit path already runs client slash commands through Command Dispatch; this slice records those submissions in the slash ring, so Shift+Up/Shift+Down recall `/help`, `/clear`, and other client commands during the login flow.

The pre-login path pushes a submitted line into the slash ring exactly when the content router classifies it as a slash line. Everything else submitted pre-login — the login name, the server-choice input, and the password — still never enters any ring, preserving the existing secret-safety property. The slash-ring browse keys from slice 01 are already login-independent, so no gate change is needed here: the slice is the recording change plus its tests.

## Acceptance criteria

- [x] Before login, submitting `/help` then `/clear` makes Shift+Up recall `/clear` then `/help`; Shift+Down returns to the typed draft.
- [x] Before login, submitting a non-slash line (for example the login name in Name state) records nothing in either ring; password input never appears in any ring (including slash-prefixed lines typed at the `Password:` prompt).
- [x] The logged-in recording behavior from slice 01 is unchanged (regression covered by the slice 01 tests).
- [x] No live BatMUD connection, user-local config/log/database access, or runtime session is needed for automated acceptance.
- [x] Cargo gates pass: `cargo fmt --all`, `cargo build --all-targets`, `cargo clippy --all-targets --all-features -- -D warnings`, `cargo test --all-targets --all-features`.

## Implementation handoff

**Contracts from slice 01**

- `InputState::push_history` routes by the single slash boundary (first non-whitespace character is `/`); this slice relies on that classifier, not a second one at the submit site.
- The slash ring browse entry point is not login-gated; the game ring keeps its gate.
- Seam: the pre-login submit branch in the app key/submit handling.

## Implementation knowledge from Slice 01

**Implementation knowledge from Slice 01 (Separate slash-command recall ring)**

- **Contracts/seams:** Push pre-login slash lines through `InputState::push_history` — it routes by `InputState::is_slash_command` (first non-whitespace character `/`), the single boundary; do not re-implement it. The slash ring browse is already login-independent at the key-handler seam. `push_history` resets both ring indices on submit; keep that for pre-login pushes.
- **Decisions:** No plan divergence. The pre-login submit branch already uses `InputState::is_slash_command` for Command Dispatch routing (consolidated in slice 01); this slice adds only the slash-ring push.
- **Traps:** Push only slash lines pre-login — login name, server-choice input, and password must never enter any ring (existing secret-safety property). Classify the taken input before pushing; `take_displayed_input` moves the string.
- **File/API map:** pre-login branch of `submit_input` (`src/app/mod.rs`), `InputState::push_history`/`is_slash_command` (`src/app/input_state.rs`); pre-login tests use `test_app()` without `log_in`.

## Blocked by

- [Slice 01: Separate slash-command recall ring](01-slash-recall-ring.md)
