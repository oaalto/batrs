# UI and interaction

The client fills the terminal. The **main area** is game text (scrolls as new lines arrive). Below that you get **status lines**, a **clock**, and the **input** line where you type.

## Connection failures

If the initial BatMUD connection fails, the client prints only the error message to stderr and exits with status 1 before opening the full-screen interface. For example: `unable to connect to BatMUD: No route to host (os error 113)`.

## Game text and typing

- Text wraps to the width of your terminal. Completed game lines appear as they arrive, without waiting for a keypress or clock tick; an incomplete prompt waits for its line ending or telnet Go-Ahead.
- Use **PageUp** and **PageDown** to review earlier game text, one visible screenful at a time. Incoming output keeps your selected rows in place while you read; paging down to the bottom resumes following new output. When you type a command and send it to the game with **Enter**, the view jumps back to the newest output.
- All session history is retained, including beyond 65,535 wrapped rows; the view can still reach the actual newest output and earlier rows. Redraws prepare only the selected screenful, and new output wraps only newly retained lines while terminal width is unchanged. Source and wrapped history memory still grow with output; changing terminal width re-wraps all history. Height-only resizing reuses wrapping. Resizing keeps wrapped-row/clamping behavior, not a source-text anchor.
- `/clear` redraws the terminal without erasing history. Reconnecting as the same character preserves history and scrollback; logging in as a different character, or first logging in after a pre-login reconnect, clears old output.
- **Up** and **Down** recall game commands you sent to BatMUD (after login). **Shift+Up** and **Shift+Down** recall client slash commands (for example `/clear` or `/help`), both before and after login. Terminals that cannot encode a Shift+arrow may deliver it as a plain arrow, in which case it recalls a game command instead after login; before login it does nothing.
- Select and copy game text with your terminal’s normal drag-select (right-click for the context menu works too).
- After login, the prompt looks like `> ` plus what you are typing. During password entry the prompt behaves differently for privacy.
- The **clock** shows the current local time (`HH:MM:SS`).

## Main status line

After you are logged in, a **single summary line** can show combat and character info. Before login it stays empty.

The recovery bracket shows tracked readiness in order: green **`c`** for camping, yellow **`m`** for meditation or dark meditation only when **Curate, Monk, Psionicist, Tiger, or Tzarakk** is selected in `/guilds`, and normal-colored **`d`** for dreary hibernation only when **Nergal** is selected. Multiple qualifying guilds still show only one `m`. For example, Nergal alone can show `[cd]`; Nergal with Tzarakk can show `[cmd]`. Meditation and dreary hibernation share one cooldown: either recognized start message hides both eligible markers, and “You feel in harmony with yourself, the universe and life in general.” restores both. Dark meditation uses the same readiness tracker; its server start/recovery messages have not been verified.

Readiness defaults to ready on login; this is not a server-confirmed cooldown check. Guild selection changes hide or reveal eligible markers without resetting shared readiness. Meditation start and camping updates require core triggers; dreary hibernation start requires Nergal guild triggers. The harmony line restores shared readiness when either matching trigger group is enabled. Disabling both groups freezes message-driven readiness updates.

## Extra status rows

Sometimes the client adds **another line or two** under the main status:

- **Soul companion** (Animist, or when the game shows companion status): a short soul summary.
- **Riftwalker entity** (Riftwalker guild or after battle-listen entity lines): battle-style text such as `Fire entity  HP:629(633) [+5] [] []`. The label picks up **fire/air/water/earth** colors; current HP uses the same gradient as your main Hp bar, max inside parentheses is bold white like the main line, the **first** bracket is the HP delta (inner **green**/**red** by sign; the `[` `]` characters use normal white), the **second** bracket’s inner text is **bold white** (delimiters normal white), and the **third** bracket’s inner text follows default styling (delimiters normal white).
- **Tzarakk mount**: mount name and current health percentage.
- **Nergal minions**: extra rows when you have minion status to show.

When these rows appear, the story window above gets a little shorter so everything still fits.

## Dialogs

When you open **Guilds**, **Generic commands**, or **Settings**, you work in a full-screen dialog. The typing cursor is hidden until you close the dialog.

### Guild selector (`/guilds`)

1. **Pick a theme** (civilized, magical, and similar buckets). That choice is saved and shapes which guilds are suggested.
2. **Turn guilds on or off** for this character. That is saved as your guild list.

**Extra fields** (only when the matching guild is selected):

| Guild | What you can set | Saved as |
|-------|------------------|----------|
| Tzarakk | Mount name | `tzarakk_mount` |
| Sabres | Main-hand weapon | `sabre_weapon` |
| Riftwalker | Names for fire / air / water / earth entities | `riftwalker_entity_fire`, `…_air`, `…_water`, `…_earth` |

Use **Tab** / **arrow keys** / **Enter** as usual to move around the dialog (same as in the app).

### Generic commands (`/generic`)

Turn whole groups of shortcuts (cures, travel spells, and so on) on or off. Changes are saved as described under [Player settings](player-settings.md).

### Settings (`/settings`)

Edit settings in a simple list with title-cased labels, such as **Rig:**, **Tzarakk Mount:**, and **Sabre Weapon:**. Underscores are shown as spaces, including for custom settings; the stored TOML keys stay unchanged. **Up/Down** selects a row, typing edits its value, **Backspace/Delete** removes the last character, **Enter** saves, and **Esc** cancels. A successful save updates your profile file and takes effect immediately.

The **Damn Armament:** row saves `damn_armament_target` for Triad’s `cda`. It is visible regardless of guild selection and defaults to empty. If left empty or whitespace-only, `cda` sends nothing and displays **`Set the Damn Armament target in /settings`**. Set an item target such as `weapon2`; semicolons and line breaks are not valid targets.

### Monk skills (`/monk`)

Available when **monk** is enabled in **`/guilds`**. Configure which chain slots are unlocked on each skill track (disrupt, armour, area, avoid). Checkbox rows use prefix-chain rules. Saved under **`[monk_skills]`** in the player profile.
