# Engineering Wiki Log

## [2026-12-14] update | Input history ring split and slash-command recall keys

- Updated: [batrs client application](subsystems/batrs-client.md), `docs/manual/ui.md`
- Sources: `src/app/input_state.rs`, `src/app/mod.rs`, `CONTEXT.md`
- Notes: Up/Down now browse the game-command ring only; Shift+Up/Shift+Down browse a new slash-command ring, available before login. Slash lines are recorded regardless of Command Dispatch outcome; login name, choice, and password are never recorded, and nothing typed at the Password prompt is recorded. Both rings share one typed-input draft and stay in-memory only.

## [2026-11-06] update | Shared meditation and dreary hibernation cooldown

- Updated: [Nergal Status](concepts/nergal-status.md), UI and Nergal manuals
- Sources: `src/stats.rs`, `src/app/mod.rs`, `src/guilds/nergal/triggers.rs`
- Notes: Both recovery markers now use one readiness value. Either recognized skill-start message clears both eligible markers; harmony restores both through either enabled matching trigger path. Guild selection changes preserve shared readiness. Regression checks cover each start independently, selection during cooldown, and all core/guild trigger-switch combinations. Dark-meditation-specific server messages remain unverified.

## [2026-11-05] update | Consistent settings dialog labels

- Updated: [Player Profile](concepts/player-profile.md), UI manual
- Sources: `src/ui/mod.rs`, `docs/manual/ui.md`
- Notes: Known and custom settings now use title-cased, space-separated labels matching Damn Armament. Stored keys and values are unchanged; rendering and cursor positioning share the label function. UI regression checks cover every registered setting, custom and Unicode keys, and cursor alignment. Cursor placement uses terminal display widths rather than scalar counts, including uppercase combining-character expansion and wide values.

## [2026-11-05] update | Configurable Damn Armament target

- Updated: [Player Profile](concepts/player-profile.md)
- Sources: `src/config.rs`, `src/player_profile/registry.rs`, `src/player_profile/runtime.rs`, `src/player_profile/persistence.rs`, `src/guilds/triad/commands.rs`, `src/ui/mod.rs`, `src/app/mod.rs`, corresponding guild and settings manuals
- Notes: Added per-character `damn_armament_target`, displayed as Damn Armament in `/settings` and exported through the existing registry. Triad `cda` no longer hardcodes weapon2: missing/blank targets produce a local setup error and no send; unsafe separators are rejected. Regression checks cover persistence, runtime export, save/cancel/reload, failed-save nonactivation, formatting, and display-label cursor alignment. Bulk settings saves now persist a cloned candidate before replacing loaded settings; the failure regression exercises a loaded profile with a real disk-write error and subsequent refresh.

## [2026-11-05] skip | Remove reconnect failure test port-reuse race

- Sources: `src/main.rs`
- Notes: Full-suite validation exposed a test-only race where a released ephemeral port was reused by another listener. The failure test now connects to loopback port zero, which cannot be a listener’s assigned port. Production reconnect behavior and wiki knowledge are unchanged.

## [2026-11-03] update | Required guild arguments report local errors

- Updated: [Command Dispatch](concepts/command-dispatch.md)
- Sources: `src/command/mod.rs`, `src/guilds/disciple/commands.rs`, `src/guilds/liberator/commands.rs`, `src/guilds/monk/commands.rs`, `src/guilds/nergal/commands.rs`, `src/guilds/reaver/commands.rs`, `src/guilds/spider/commands.rs`, corresponding guild manuals
- Notes: Preserved mandatory targets while replacing twelve missing-input no-send paths with local target/argument diagnostics. Monk kiai-cry now validates before creating rotation resets. Dispatch regression checks diagnostics without automation/send effects and preserves valid-input sends.

## [2026-11-03] update | Nergal stab accepts an optional target

- Updated: [Command Dispatch](concepts/command-dispatch.md)
- Sources: `src/guilds/nergal/commands.rs`, `src/command/mod.rs`, `docs/guilds/nergal.md`
- Notes: Removed the empty-target no-op by reusing Abilities `use_skill`; bare `us` now sends stab while explicit targets remain supported. Added dispatch regression coverage and aligned shortcut discovery and the guild manual.

## [2026-10-29] skip | Complete incremental output wrapping ticket

- Sources: `docs/features/output-history-performance/02-incremental-output-wrapping.md`, `docs/features/output-history-performance/prd.md`
- Notes: Marked slice 02 done and recorded combined delivery completion after validation, three independent reviews, and user confirmation that it works. Tracker status only; benchmark and subsystem knowledge are unchanged from the incremental wrapping update below.

## [2026-10-29] update | Incremental output wrapping

- Updated: [batrs client application](subsystems/batrs-client.md), [Output history scaling benchmark](source-notes/output-history-benchmark.md), [Historical text input profiling note](source-notes/text-input-slow-profiling.md), [index](index.md)
- Sources: `src/app/output_buffer.rs`, `src/app/mod.rs`, three isolated final release benchmark invocations
- Notes: Cache updates wrap only the pending retained source suffix at unchanged width; clear resets progress and zero width preserves pending content. Added content/style/order, clear/refill, zero-width, real batched append/draw and selected-row regressions; replaced allocator-pointer assertions. Recorded 0.163–0.168 ms 10,000-line append/draw versus original 101.132 ms, separate extension outliers, unbounded history memory, and full-history initial/width-change work. Reconciled the UI manual and affected PRDs without closing tickets or unrelated plans.

## [2026-10-29] skip | Complete viewport-limited rendering ticket

- Sources: `docs/features/output-history-performance/01-viewport-limited-rendering.md`, `docs/features/output-history-performance/prd.md`
- Notes: Marked slice 01 done after implementation, validation, review, sibling handoff, and user confirmation that the game still works. Tracker status only; current subsystem knowledge and benchmark evidence are unchanged. Slice 02 remains pending.

## [2026-10-29] update | Viewport-limited output rendering

- Updated: [batrs client application](subsystems/batrs-client.md), [Output history scaling benchmark](source-notes/output-history-benchmark.md), [Historical text input profiling note](source-notes/text-input-slow-profiling.md)
- Sources: `src/app/mod.rs`, `src/app/scrollback.rs`, `src/ui/mod.rs`, three isolated release benchmark invocations
- Notes: Presentation copies only selected wrapped rows using clamped usize offsets and exact shared HUD geometry. Cached redraws have no material history-size trend; append wrapping remains full-history for slice 02. Added screen, long-history, paging/following, geometry/style, and cached reconnect regressions; retained baseline measurements and explicitly marked obsolete profiling claims historical.

## [2026-10-29] skip | Output-history performance execution tickets

- Sources: `docs/features/output-history-performance/01-viewport-limited-rendering.md`, `docs/features/output-history-performance/02-incremental-output-wrapping.md`
- Notes: Published the approved AFK breakdown in dependency order; parent PRD is unchanged. Tickets describe planned implementation only, so current wiki behavior remains unchanged until execution provides evidence.

## [2026-10-29] skip | Output-history performance specification

- Sources: `docs/features/output-history-performance/prd.md`
- Notes: Accepted planning intent only; production behavior and domain vocabulary are unchanged. Implementation will update the existing benchmark evidence and client subsystem documentation rather than presenting planned behavior as current wiki facts.

## [2026-10-29] ingest | Offline output-history scaling benchmark

- Created: [Output history scaling benchmark](source-notes/output-history-benchmark.md)
- Sources: `src/app/mod.rs`, `src/app/output_buffer.rs`, `src/ansi/styled_line.rs`, `src/ui/mod.rs`
- Notes: Recorded release measurements of real append/wrap/draw paths at fixed viewport size. Full-history wrapping and copying scale with retained output; synthetic offline results do not establish the cause of a particular live slowdown. Production behavior is unchanged.

## [2026-10-29] update | Combat Damage heading permalinks and section navigation

- Updated: [Combat Damage Tracking](concepts/combat-damage-tracking.md)
- Sources: `src/combat_damage/viewer.rs`, `assets/combat_damage/style.css`, `README.md`
- Notes: Added accessible native heading permalinks and a filter-form target; Back, sort, record/verb, Previous/Next, and bulk-removal returns now use the relevant heading/section. Existing single-delete `#unattributed` redirects, filter submission, query selection, storage, and review/deletion semantics remain unchanged.

## [2026-10-29] update | Unattributed record Delete tooltip

- Updated: [Combat Damage Tracking](concepts/combat-damage-tracking.md)
- Sources: `src/combat_damage/viewer.rs`
- Notes: Moved the single-record permanence warning into the Delete button's native tooltip; landing-page warning and deletion behavior remain unchanged.

## [2026-10-29] update | Main-page-only Combat Damage filters

- Updated: [Combat Damage Tracking](concepts/combat-damage-tracking.md)
- Sources: `src/combat_damage/viewer.rs`, `README.md`
- Notes: Both drill-down types replace editable time/player forms with an inherited-scope summary and main-page change link, right-aligned beside navigation in a wrapping flex row (`assets/combat_damage/style.css`). URL-based selection, rolling ranges, sorting, family scoping, review writes, and deletion semantics remain unchanged. Out-of-filter unattributed records retain their full transcript and explain missing Previous/Next navigation; direct links default to All time / All players.

## [2026-10-29] update | Delete individual unattributed HP loss records

- Updated: [Combat Damage Tracking](concepts/combat-damage-tracking.md)
- Sources: `src/combat_damage/aggregate.rs`, `src/combat_damage/viewer.rs`, `assets/combat_damage/style.css`, `README.md`
- Notes: Native Delete forms on each landing row and single-record page remove only the selected ID, reviewed or not. Permanent deletion has no undo or confirmation; 303 returns to the filtered landing section without reviewing a neighbor. Single-delete rejects foreign browser submissions and reports database failures with 503. Bulk reviewed removal and attributed damage are unchanged.

## [2026-10-29] update | Guild-gated meditation and dark meditation indicator

- Updated: [Nergal Status](concepts/nergal-status.md)
- Sources: `src/stats.rs`, `src/app/mod.rs`, `src/triggers/recovery_bracket.rs`, `docs/manual/ui.md`, `docs/guilds/tzarakk.md`
- Notes: Yellow `m` requires selected Curate, Monk, Psionicist, Tiger, or Tzarakk and tracked readiness. Selection changes preserve readiness; Nergal alone no longer shows `m`. Dark meditation server messages remain unverified; existing trigger behavior is unchanged.

## [2026-10-29] update | Nergal dreary hibernation recovery readiness

- Updated: [Nergal Status](concepts/nergal-status.md)
- Sources: `src/stats.rs`, `src/guilds/nergal/triggers.rs`, `src/app/mod.rs`, `docs/manual/ui.md`, `docs/guilds/nergal.md`
- Notes: Main-line `d` is Nergal-selected-only, clears on cocoon start, and restores on the shared harmony message. Login/selection use optimistic ready defaults; deselection and fresh sessions clear transient state.

## [2026-10-29] update | Refresh Nergal score on login and selection

- Updated: [Nergal Status](concepts/nergal-status.md)
- Sources: `src/app/mod.rs`, `docs/guilds/nergal.md`
- Notes: Send literal `nergal sc` once on eligible login and newly selecting Nergal while logged in; unchanged selections and repeated prompts do not resend.

## [2026-10-29] update | Include HP-loss trigger in unattributed transcript

- Updated: [Combat Damage Tracking](concepts/combat-damage-tracking.md)
- Sources: `src/combat_damage/viewer.rs`, `README.md`
- Notes: Append the separately stored triggering `H:` line to the displayed context transcript, including empty-context and existing records. Database storage and backfill remain unchanged.

## [2026-10-22] update | Plain fatal error output

- Updated: [batrs client application](subsystems/batrs-client.md)
- Sources: `src/main.rs`, `docs/manual/ui.md`
- Notes: Fatal errors now print only their display message to stderr and exit with status 1. Initial connection errors remain before terminal setup; reconnect handling is unchanged.

## [2026-10-22] update | Nonblocking reconnect on the existing runtime

- Updated: [Session Lifecycle](concepts/session-lifecycle.md), [batrs client application](subsystems/batrs-client.md)
- Sources: `src/main.rs`, `src/app/mod.rs`, `src/app/session_lifecycle/reconnect.rs`, `docs/manual/commands.md`
- Notes: Reconnect now returns pending setup, wakes on completion, retains duplicate protection, and discards game input while pending. Removed nested runtime startup and blocking command receives; superseded socket tasks terminate when their command channel closes.

## [2026-10-22] update | Remove game-output wait and completed-line buffering

- Updated: [batrs client application](subsystems/batrs-client.md)
- Sources: `src/main.rs`, `src/app/telnet_buffer.rs`, `docs/manual/ui.md`
- Notes: Network arrival now wakes the UI independently of terminal input and clock ticks, including reconnects. Complete CRLF lines are released before partial prompts; regression checks cover wake permits and split delimiters.

## [2026-10-05] skip | Slash-prefixed input passthrough bug fix

- Updated: none
- Sources: `src/command/mod.rs`, `docs/manual/commands.md`
- Notes: Blocked logged-in slash-prefixed input from falling through to BatMUD passthrough and clarified the player manual. No engineering wiki concept page required updates.

## [2026-10-05] skip | Compound input manual clarification

- Updated: none
- Sources: `docs/manual/commands.md`, `src/command/mod.rs`, `docs/features/compound-command-dispatch/03-document-standalone-slash-command-behavior-for-compound-input.md`
- Notes: Updated the player manual to explain logged-in semicolon-separated compound input, trimming and empty-segment skipping, standalone-only slash commands, and non-recursive shortcut payload handling. No engineering wiki concept page required updates.

## [2026-10-05] skip | Compound Command Dispatch effect ordering

- Updated: none
- Sources: `src/command/mod.rs`, `docs/features/compound-command-dispatch/02-preserve-effect-ordering-and-automation-in-compound-command-dispatch.md`
- Notes: Kept the change inside Command Dispatch effect ordering and regression coverage only. No wiki-owned concept or subsystem page required updates.


## [2026-10-02] skip | ADC update for bundled Pi skills and rules

- Updated: none
- Sources: `AGENTS.md`, `.agents/skills/implement/SKILL.md`, `.agents/skills/fix/SKILL.md`, `.agents/skills/orchestrator/SKILL.md`, `.agents/rules/mkdocs.md`, `.agentic-config/manifest.json`
- Notes: Updated agent setup, bundled skill wiring, and rule configuration only. No engineering wiki concept/subsystem/workflow page owns this setup metadata, so no wiki page change was needed.

## [2026-09-14] skip | Manual dark-theme palette

- Updated: none
- Sources: `mkdocs.yml`
- Notes: Added Material `theme.palette` (system-preference + toggle, dark-anchored) to the user-facing manual. Presentation-only change; maps to no `docs/wiki/path-map.json` source and alters no domain vocabulary, so no wiki page update.

## [2026-09-10] skip | Combat Damage row-processing optimization

- Updated: none
- Sources: `src/combat_damage/aggregate.rs`, `src/combat_damage/storage.rs`, `docs/features/codebase-optimization-opportunities/combat-damage-row-processing.md`
- Notes: Reduced intermediate collection in Combat Damage aggregate and backfill paths without changing wiki-owned behavior or domain semantics.


## [2026-09-10] skip | Combat Damage melee matcher reuse

- Updated: none
- Sources: `src/combat_damage/matcher.rs`, `docs/features/codebase-optimization-opportunities/combat-damage-melee-matcher-reuse.md`
- Notes: Reused a precomputed melee match order and kept the existing recent-family preference inside the matcher. Combat Damage semantics and wiki-owned behavior stayed unchanged.

## [2026-09-10] skip | Automation trigger-state borrowing

- Updated: none
- Sources: `src/app/mod.rs`, `src/automation.rs`, `src/triggers/mod.rs`, `docs/features/codebase-optimization-opportunities/automation-trigger-state-borrowing.md`
- Notes: Trigger evaluation now borrows automation flags/vars instead of cloning them per logged-in line. The change stays within the existing TriggerFacts seam and does not change wiki-owned subsystem behavior.

## [2026-09-10] skip | Combat Damage open-path split

- Updated: none
- Sources: `src/combat_damage/storage.rs`, `src/combat_damage/viewer.rs`, `src/app/mod.rs`, `docs/features/codebase-optimization-opportunities/combat-damage-open-path.md`
- Notes: Open-path maintenance split is implementation-local to Combat Damage storage/runtime flow; no wiki concept page required changes.

## [2026-09-08] skip | Ranger cs opener now uses explicit kill

- Updated: none
- Sources: `src/guilds/ranger/commands.rs`, `docs/guilds/ranger.md`
- Notes: Ranger `cs` now sends `target`, `use 'bladed fury'`, then explicit `kill` on the same target; docs updated; no engineering wiki concept page owns this guild-local shortcut detail.

## [2026-09-07] update | Update ADC agent setup + wiki lint compliance

- Updated: [Guild Background Map](concepts/guild-background-map.md)
- Sources: `src/guilds/catalog/selection.rs`, `src/guilds/catalog/mod.rs`, `src/guilds/good_religious/commands.rs`, `CONTEXT.md`
- Notes: Added the required `## Verified Facts` section so the page satisfies `scripts/wiki-lint.mjs` (schema requires Summary + at least one of Verified Facts/Agent Synthesis + Related). Lint now passes clean. No behavioral change; page content unchanged.

## [2026-08-31] skip | Planning tracker returned to repo-local markdown

- Updated: none (planning-process docs; no wiki concept page owns this)
- Sources: `docs/agents/issue-tracker.md`, `.agents/skills/to-spec/SKILL.md`, `.agents/skills/to-tickets/SKILL.md`, `AGENTS.md`, `docs/adr/0003-github-issues-are-the-canonical-planning-tracker.md` (superseded), `docs/adr/0004-repo-local-markdown-files-are-the-canonical-planning-tracker.md`
- Notes: Reverted ADR-0003; `/to-spec` and `/to-tickets` now write repo-local markdown under `docs/features/<feature_name>/` (PRD at `prd.md`, slices as sibling files). GitHub issues treated as historical. .agentic-config left untouched per request.

## [2026-08-31] update | Riposte & skill backfill docs alignment (issue 11)

- Updated: [Combat Damage Tracking](concepts/combat-damage-tracking.md)
- Sources: `src/combat_damage/storage.rs`, `src/combat_damage/matcher.rs`, `docs/adr/0002-unattributed-hp-loss-outside-damage-events.md`, `CONTEXT.md`
- Notes: Aligned wiki concept with riposte & skill backfill; added `## Verified Facts` and `## Related` sections and removed stale references to the deleted `docs/features/combat-damage-tracking/` PRD path so the wiki lint gate passes.

## [2026-08-28] update | Good Religious background guild spells (issue 3)

- Updated: [Guild Background Map](concepts/guild-background-map.md), `CONTEXT.md`
- Sources: `src/guilds/good_religious/commands.rs`, `src/guilds/catalog/selection.rs`, `src/guilds/catalog/mod.rs`
- Notes: Recorded Good Religious as an auto-injected background-only guild module (activated by primary theme keyword, not a `/guilds` toggle) with the five spell alias send-line semantics (`ccs`, `clw`/`csw`/`ccw`, `ccf`) and the interim merge-order rule where the background guild merges first and wins alias conflicts.

## [2026-08-22] update | Wiki automation setup

- Updated: [Engineering Wiki Index](index.md)
- Sources: `docs/wiki/index.md`, `docs/wiki/path-map.json`, `scripts/wiki-lint.mjs`, `docs/wiki/subsystems/batrs-client.md`, `docs/wiki/concepts/command-dispatch.md`, `docs/wiki/concepts/player-profile.md`
- Notes: Replaced seed wiki index with links to existing pages, prepared path-map expansion for current subsystem coverage, and retained the Node wiki lint reference implementation.

## [2026-08-22] skip | Planning tracker docs moved to GitHub Issues

- Updated: none
- Sources: `docs/agents/issue-tracker.md`, `.agents/skills/to-spec/SKILL.md`, `.agents/skills/to-tickets/SKILL.md`, `.agentic-config/USAGE.md`, `AGENTS.md`, `docs/adr/0003-github-issues-are-the-canonical-planning-tracker.md`
- Notes: Workflow and planning-tracker conventions changed, but no engineering wiki page currently owns this process documentation.

## [2026-08-22] skip | Removed legacy local planning artifact folders

- Updated: none
- Sources: `docs/prds/`, `docs/issues/`, `docs/features/`, GitHub issues `#1` to `#5`
- Notes: Deleted legacy repo-local planning folders after migrating remaining open work to GitHub Issues and confirming the rest was done, superseded, or obsolete.

## [2026-08-11] skip | Skill backfill from unattributed rows on DB open

- Sources: `src/combat_damage/storage.rs` (`backfill_skills_from_unattributed`)
- Notes: re-matches saved context lines through skill matcher after riposte backfill; converts quick-step stab and other previously unmatched skill lines; no wiki concept change.

## [2026-08-11] skip | Stab quick-step-forward matcher

- Sources: grill-with-docs-batch acceptance; `src/combat_damage/matcher.rs`
- Notes: fourth stab skill regex (`quickly steps forward and stabs you, before you can move!`); mechanical matcher addition; wiki concept page unchanged.

## [2026-08-07] update | Remove reviewed unattributed triggers (slice 08)

- Updated: [Combat Damage Tracking](concepts/combat-damage-tracking.md), `CONTEXT.md`, `docs/features/combat-damage-tracking/prd.md`, `docs/features/combat-damage-tracking/map.md`
- Created: `docs/features/combat-damage-tracking/08-remove-reviewed-unattributed.md`, `docs/features/combat-damage-tracking/tickets/how-should-reviewed-unattributed-triggers-be-purged.md`
- Notes: **Remove reviewed** on landing; `POST /unattributed/remove-reviewed`; filter-scoped delete of reviewed triggers; 303 redirect.

## [2026-08-07] update | Unattributed drill navigation (slice 07)

- Updated: [Combat Damage Tracking](concepts/combat-damage-tracking.md), `CONTEXT.md`, `docs/features/combat-damage-tracking/prd.md`, `docs/features/combat-damage-tracking/map.md`
- Created: `docs/features/combat-damage-tracking/07-unattributed-drill-navigation.md`, `docs/features/combat-damage-tracking/tickets/how-should-unattributed-drill-navigation-work.md`
- Notes: Previous/Next on `/unattributed/{id}` within filtered landing order; preserve `range`/`player`; mark reviewed on nav GET.

## [2026-08-07] update | Unattributed review state (slice 06)

- Updated: [Combat Damage Tracking](concepts/combat-damage-tracking.md), `CONTEXT.md`, `docs/features/combat-damage-tracking/prd.md`, `docs/features/combat-damage-tracking/map.md`
- Created: `docs/features/combat-damage-tracking/06-unattributed-review-state.md`, `docs/features/combat-damage-tracking/tickets/how-should-unattributed-review-state-be-tracked.md`
- Sources: grill-with-docs-batch acceptance; `src/combat_damage/storage.rs`, `aggregate.rs`, `viewer.rs`
- Notes: schema v5 `reviewed_at`; auto-mark on `/unattributed/{id}` drill-down; landing Reviewed column + unreviewed count.

## [2026-08-07] update | Riposte skill matcher (slice 05)

- Updated: [Combat Damage Tracking](concepts/combat-damage-tracking.md), `CONTEXT.md`, `docs/features/combat-damage-tracking/prd.md`, `docs/features/combat-damage-tracking/tickets/what-counts-as-an-incoming-damage-event.md`, `docs/features/combat-damage-tracking/map.md`
- Created: `docs/features/combat-damage-tracking/05-riposte-skill-matcher.md`
- Sources: grill-with-docs-batch acceptance; `src/combat_damage/matcher.rs`, `collector.rs`
- Notes: two-line enemy riposte (`parries.` → `...AND counterattacks.` / `...AND ripostes.`); `skill` / `riposte`; matcher reset on `H:` flush and `reset_buffer()`.

## [2026-08-07] update | Unattributed HP loss implementation (slice 04)

- Updated: [Combat Damage Tracking](concepts/combat-damage-tracking.md) (if needed), `docs/features/combat-damage-tracking/04-unattributed-hp-review.md`
- Sources: `src/combat_damage/storage.rs`, `collector.rs`, `aggregate.rs`, `viewer.rs`
- Notes: schema v4 `unattributed_hp_events`; dual-buffer collector; HTTP `/unattributed/{id}` drill-down; landing unattributed section with `range`/`player` filters.

## [2026-08-07] update | Unattributed HP loss review capture

- Updated: [Combat Damage Tracking](concepts/combat-damage-tracking.md), `CONTEXT.md`, `docs/features/combat-damage-tracking/prd.md`, `docs/features/combat-damage-tracking/map.md`
- Created: `docs/features/combat-damage-tracking/tickets/how-should-unattributed-hp-loss-be-captured.md`, `docs/features/combat-damage-tracking/04-unattributed-hp-review.md`, `docs/adr/0002-unattributed-hp-loss-outside-damage-events.md`
- Sources: grill-with-docs-batch acceptance (unattributed context window plan)
- Notes: zero-candidate negative `H:` triggers save context window to `unattributed_hp_events` (schema v4); no `damage_events` / no `unknown` category; HTTP unattributed section planned in slice 04.

## [2026-08-06] update | Melee landing weapon-family sub-sections

- Updated: [Combat Damage Tracking](concepts/combat-damage-tracking.md), `CONTEXT.md`, `docs/features/combat-damage-tracking/prd.md`, `docs/features/combat-damage-tracking/03-http-damage-viewer.md`, `README.md`
- Created: `docs/adr/0001-melee-aggregation-includes-weapon-family.md`
- Sources: grill-with-docs-batch acceptance; `src/combat_damage/aggregate.rs`, `src/combat_damage/viewer.rs`, `build.rs`
- Notes: melee landing grouped by `weapon_family`; aggregation key includes family; drill-down `?family=` param; `FAMILY_TITLES` from `hit_messages.md` headers.

## [2026-08-06] update | Combat damage drill-down batch siblings

- Updated: [Combat Damage Tracking](concepts/combat-damage-tracking.md), `CONTEXT.md`, `docs/features/combat-damage-tracking/03-http-damage-viewer.md`
- Sources: grill-with-docs-batch acceptance; `src/combat_damage/aggregate.rs`, `src/combat_damage/viewer.rs`
- Notes: verb drill-down shows inline batch siblings for ambiguous attribution batches; cross-category siblings included.

## [2026-08-06] update | Combat damage catalog rank

- Created: [Combat Damage Tracking](concepts/combat-damage-tracking.md)
- Updated: `CONTEXT.md`, `docs/hit_messages.md`, `docs/features/combat-damage-tracking/prd.md`, `docs/features/combat-damage-tracking/map.md`, weight ticket addendum
- Sources: grill-with-docs-batch acceptance; `docs/hit_messages.md`, `docs/features/combat-damage-tracking/`
- Notes: `catalog_rank` vs attribution `weight`; rank-estimated avg for loose ambiguous batches; schema v2 `catalog_rank` + `weapon_family` on melee rows (planned).

## [2026-08-05] update | Monk chain rotation wrap

- Updated: [Monk Skill Tracks](concepts/monk-skill-tracks.md)
- Sources: `src/guilds/monk/triggers.rs`, `src/guilds/monk/skills_config.rs`
- Notes: two-slot chains now wrap rotation to the first enabled skill after a full success on the last enabled slot (was skipping `SetVar` when the next slot was disabled).

## [2026-08-05] update | `/show` command

- Updated: [Command Dispatch](concepts/command-dispatch.md), `CONTEXT.md`, `docs/manual/commands.md`
- Sources: `src/command/show.rs`, `src/command/catalog.rs`, `src/guilds/*/commands.rs`, `src/guilds/*/triggers.rs`
- Notes: login-gated `/show commands|triggers [guild|generic]`; introspection metadata co-located with guild registrations.

## [2026-08-05] update | Monk skill tracks and `/monk` dialog

- Created: [Monk Skill Tracks](concepts/monk-skill-tracks.md)
- Updated: [Player Profile](concepts/player-profile.md), `CONTEXT.md`, `docs/guilds/monk.md`, `docs/manual/ui.md`
- Sources: `src/guilds/monk/skills_config.rs`, `src/app/dialogs/monk_dialog.rs`, `src/config.rs`
- Notes: `[monk_skills]` profile section; prefix-chain UI; rotation gating vs line coloring split.

## [2026-08-04] ingest | Combat scan status suffix

- Updated: [Combat Awareness](concepts/combat-awareness.md)
- Sources: `CONTEXT.md`, `src/combat_awareness.rs`, `src/ui/mod.rs`
- Notes: `#scan all` rows may include an optional `and <status>` suffix; HUD renders it as `[status]`.

## [2026-07-31] skip | Guild dialog save primary on drill open

- Touched: `src/app/dialogs/guild_dialog.rs`
- Reason: bugfix only; no durable wiki concept change.

## [2026-07-31] update | Multi-background guild drill filtering

- Updated: [Guild Catalog](concepts/guild-catalog.md), [Guild Background Map](concepts/guild-background-map.md)
- Sources: `src/guilds/grouping.rs`, `src/guilds/catalog/browse.rs`
- Notes: `/guilds` multi-background section filters by thematic eligibility rules from the background map.

## [2026-07-31] ingest | Guild background map and stub guilds

- Created: [Guild Background Map](concepts/guild-background-map.md)
- Updated: [Guild Catalog](concepts/guild-catalog.md)
- Sources: `CONTEXT.md`, `src/guilds/catalog/mod.rs`, `src/guilds/stub.rs`, BatMUD background→guild reference
- Notes: Documented thematic and multi-background membership; background-only auto-injection for all five themes; stub implementations for previously unimplemented catalog entries.

## [2026-07-31] skip | Good Religious guild spells

- Notes: Background-only guild auto-injection and spell shortcuts documented in `CONTEXT.md`; no wiki concept page updates in this slice. Later superseded by the [2026-08-28] adaptation of the [Guild Background Map](concepts/guild-background-map.md) to spell-alias detail (issue 3).

## [2026-07-28] skip | Code hygiene cleanup backlog close-out

- Notes: Jul 2026 audit slices (stats test gating, telnet UTF-8, config/logging migration, companion cache, LazyLock) verified shipped in code; PRD and tickets marked done. No wiki concept updates required.

## [2026-07-28] skip | Move guild wrappers to Abilities backlog close-out

- Notes: Feature shipped in `a7c2f26`; PRD and ticket status aligned to done. Wiki ingest already recorded 2026-07-27.

## [2026-07-27] ingest | Move guild wrappers to Abilities

- Updated: [Abilities](concepts/abilities.md), [Guild Catalog](concepts/guild-catalog.md)
- Sources: `CONTEXT.md`, `src/abilities/mod.rs`, `docs/features/move-guild-wrappers-to-abilities/prd.md`
- Notes: Documented Abilities bounded context, targeted-command formatting rules, and guild→Abilities import seam.

## [2026-07-27] update | Configurable trigger chain

- Updated: [Command Dispatch](concepts/command-dispatch.md), [Player Profile](concepts/player-profile.md)
- Sources: `CONTEXT.md`, `src/command/mod.rs`, `src/triggers/mod.rs`, `src/player_profile.rs`, `docs/features/configurable-trigger-chain/prd.md`
- Notes: Documented `/triggers`, `[triggers]` player profile section, fixed pipeline order, and in-session save semantics.

## [2026-07-27] skip | Extract trigger rule engine

- Notes: Internal module extraction and Animist companion gating behavior change; no durable wiki concept updates required.

## [2026-07-24] update | Clear Command documentation sweep (ticket 02)

- Updated: [Command Dispatch](concepts/command-dispatch.md)
- Sources: `CONTEXT.md`, `docs/manual/commands.md`, `docs/features/clear-command/prd.md`, `src/command/mod.rs`
- Notes: Documented `/clear` as client-only terminal redraw (not output-buffer wipe); aligned domain vocabulary, player manual, and wiki command-dispatch concept with PRD semantics.

## [2026-07-23] update | Guild Catalog browse extraction (ticket 03)

- Updated: [Guild Catalog](concepts/guild-catalog.md)
- Sources: `src/guilds/catalog/browse.rs`, `src/app/dialogs/guild_dialog.rs`, `CONTEXT.md`
- Notes: Browse submodule ownership documented; dialog no longer implied as owner of drill row topology.

## [2026-07-23] ingest | Initial wiki bootstrap

- Updated: [batrs client application](subsystems/batrs-client.md), [Command Dispatch](concepts/command-dispatch.md), [Guild Catalog](concepts/guild-catalog.md)
- Sources: `CONTEXT.md`, `src/main.rs`, `src/app/mod.rs`, `src/command/mod.rs`, `README.md`
- Notes: Greenfield ADC post-install; first substantive wiki pages from live repo sources.

## [2026-07-23] update | Wiki automation setup

- Updated: `docs/wiki/path-map.json`
- Sources: `src/` layout, `scripts/wiki-lint.mjs`
- Notes: Added subsystem mappings for `src/app`, `src/command`, `src/guilds`. Node `wiki-lint.mjs` kept as reference; no git-hook wiring yet (repo has no Husky/pre-commit).

## [2026-07-23] ingest | CONTEXT.md concept pages

- Updated: [Combat Awareness](concepts/combat-awareness.md), [Nergal Status](concepts/nergal-status.md), [Player Profile](concepts/player-profile.md)
- Sources: `CONTEXT.md`, `src/app/combat_scan.rs`, `src/triggers/combat_round.rs`, `src/player_profile.rs`, `src/config.rs`, `src/triggers/nergal_resource_status.rs`
- Notes: Post-install follow-up; remaining CONTEXT.md concepts now indexed.

## [2026-07-23] update | Combat status UI rendering (ticket 02)

- Updated: [Combat Awareness](concepts/combat-awareness.md), `CONTEXT.md`
- Sources: `src/combat_awareness.rs`, `src/ui/mod.rs`, `src/app/mod.rs`
- Notes: Combat status presentation moved to UI layer; domain exposes snapshot data only.

## [2026-08-05] update | Death line combat-end detection

- Updated: [Combat Awareness](concepts/combat-awareness.md), `CONTEXT.md`
- Sources: `src/combat_awareness.rs`, `src/guilds/monk/triggers.rs`, `src/triggers/common.rs`
- Notes: Added `DEATH_COMBAT_END_LINE` and `is_combat_end_line`; monk kata interrupt and lich drain use both canonical combat-end lines.

## [2026-07-23] update | Combat Awareness cohesion (ticket 01)

- Updated: [Combat Awareness](concepts/combat-awareness.md), `CONTEXT.md`, `docs/wiki/path-map.json`
- Sources: `src/combat_awareness.rs`, `src/app/mod.rs`, `CONTEXT.md`
- Notes: Replaced `combat_scan` / `combat_round` references with unified Combat Awareness module and app fan-out adapter.

## [2026-07-23] update | Combat Awareness docs + stale reference sweep (ticket 03)

- Updated: [Combat Awareness](concepts/combat-awareness.md)
- Sources: `src/combat_awareness.rs`, `src/app/mod.rs`, `src/ui/mod.rs`, `src/guilds/monk/triggers.rs`, `src/triggers/common.rs`
- Notes: Structured module boundary, effect fan-out table, and UI rendering seam; verified canonical `NOT_IN_COMBAT_LINE` imports in monk/common; added app regression test for single combat-end fan-out per line.

## [2026-07-23] update | Nergal guild-gated HUD lifecycle (ticket 02)

- Updated: [Nergal Status](concepts/nergal-status.md), `docs/wiki/path-map.json`
- Sources: `src/app/mod.rs`, `src/stats.rs`, `src/guilds/nergal/triggers.rs`
- Notes: HUD gated on guild selection only; deselect clears Nergal resource status and minions from stats.

## [2026-07-23] update | Nergal resource status ownership (ticket 01)

- Updated: [Nergal Status](concepts/nergal-status.md), `docs/wiki/path-map.json`
- Sources: `src/guilds/nergal/triggers.rs`, `src/triggers/mod.rs`, `src/app/mod.rs`
- Notes: Removed duplicate core trigger; guild module is sole parser when Nergal is selected.

## [2026-07-23] skip | Session Lifecycle login-name comparison

- Sources: `CONTEXT.md`, `src/app/session_lifecycle/output_disposition.rs`
- Notes: One-line CONTEXT.md clarification only; no wiki page change.

## [2026-07-23] update | Session Lifecycle extraction and scrollback disposition

- Created: [Session Lifecycle](concepts/session-lifecycle.md)
- Updated: [batrs client application](subsystems/batrs-client.md), [Command Dispatch](concepts/command-dispatch.md), [Player Profile](concepts/player-profile.md), `docs/wiki/index.md`, `docs/wiki/path-map.json`
- Sources: `CONTEXT.md`, `src/app/session_lifecycle/`, `src/app/mod.rs`
- Notes: Documented extracted bounded context, fresh-session reset manifest, reconnect guard, stale-event filtering, and same-character scrollback preservation on reconnect.

## [2026-07-23] update | Secondary Status extraction docs (ticket 02)

- Created: [Secondary Status](concepts/secondary-status.md)
- Updated: [Nergal Status](concepts/nergal-status.md), [Session Lifecycle](concepts/session-lifecycle.md), `docs/wiki/index.md`, `docs/wiki/path-map.json`, `docs/guilds/riftwalker.md`
- Sources: `src/secondary_status.rs`, `src/app/mod.rs`, `src/app/session_lifecycle/fresh_session.rs`, `src/guilds/*/triggers.rs`, `CONTEXT.md`
- Notes: Guild HUD ownership moved from stats to Secondary Status; Nergal and session-lifecycle pages updated; nergal-resource-status-ownership tickets marked superseded; stale riftwalker guild-selected-only wording fixed.

## [2026-09-10] skip | Command Dispatch active-lookup caching

- Sources: `src/command/mod.rs`, `src/app/mod.rs`
- Notes: Pure refactor with identical dispatch behavior; merged guild-command map now built once per guild-selection change and passed to `dispatch`. No user-visible or API-visible behavior change, so no wiki page update.
