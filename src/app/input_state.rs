use ratatui::text::{Line, Span};
use std::mem;
use unicode_segmentation::UnicodeSegmentation;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HistoryDirection {
    Previous,
    Next,
}

/// Which recall ring a history browse targets: game commands sent to BatMUD
/// versus client slash commands handled locally.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HistoryRing {
    Game,
    Slash,
}

#[derive(Default, Debug)]
struct HistoryRingState {
    entries: Vec<String>,
    index: usize,
}

impl HistoryRingState {
    fn at_bottom(&self) -> bool {
        self.index == self.entries.len()
    }

    fn push(&mut self, input: String) {
        if input.is_empty() || self.entries.last() == Some(&input) {
            self.index = self.entries.len();
            return;
        }

        self.entries.push(input);
        self.index = self.entries.len();
    }
}

#[derive(Default, Debug)]
pub struct InputState {
    current_typed_input: String,
    displayed_input: String,
    cursor_position: usize,
    cursor_display_offset: u16,
    game_history: HistoryRingState,
    slash_history: HistoryRingState,
}

impl InputState {
    pub fn new() -> Self {
        Self::default()
    }

    fn sync_current_typed_input_if_browsing_history(&mut self) {
        if self.game_history.at_bottom() && self.slash_history.at_bottom() {
            return;
        }

        self.current_typed_input.clone_from(&self.displayed_input);
        // Editing promotes the displayed line to the draft and stops browsing
        // in every ring; rings share one draft, so positions all reset.
        self.game_history.index = self.game_history.entries.len();
        self.slash_history.index = self.slash_history.entries.len();
    }

    fn insert_text(&mut self, text: &str) {
        if text.is_empty() {
            return;
        }

        self.sync_current_typed_input_if_browsing_history();
        self.displayed_input.insert_str(self.cursor_position, text);
        self.cursor_position += text.len();
        self.cursor_display_offset += text.graphemes(true).count() as u16;
    }

    /// Recompute the visible cursor offset from the current grapheme prefix.
    fn refresh_cursor_display_offset(&mut self) {
        self.cursor_display_offset = self.displayed_input[..self.cursor_position]
            .graphemes(true)
            .count() as u16;
    }

    pub fn insert_char(&mut self, c: char) {
        let mut encoded = [0; 4];
        self.insert_text(c.encode_utf8(&mut encoded));
    }

    pub fn insert_str(&mut self, text: &str) {
        self.insert_text(text);
    }

    pub fn backspace(&mut self) {
        if self.cursor_position == 0 {
            return;
        }

        let Some((index, _)) = self.displayed_input[..self.cursor_position]
            .grapheme_indices(true)
            .next_back()
        else {
            return;
        };

        self.sync_current_typed_input_if_browsing_history();
        self.displayed_input.drain(index..self.cursor_position);
        self.cursor_position = index;
        self.refresh_cursor_display_offset();
    }

    pub fn delete(&mut self) {
        if self.cursor_position >= self.displayed_input.len() {
            return;
        }

        let remainder = &self.displayed_input[self.cursor_position..];
        let Some((offset, grapheme)) = remainder.grapheme_indices(true).next() else {
            return;
        };

        let start = self.cursor_position + offset;
        let end = start + grapheme.len();
        self.sync_current_typed_input_if_browsing_history();
        self.displayed_input.drain(start..end);
        self.refresh_cursor_display_offset();
    }

    pub fn move_cursor_left(&mut self) {
        if let Some((index, _)) = self.displayed_input[..self.cursor_position]
            .grapheme_indices(true)
            .next_back()
        {
            self.cursor_position = index;
            self.refresh_cursor_display_offset();
        }
    }

    pub fn move_cursor_right(&mut self) {
        if self.cursor_position >= self.displayed_input.len() {
            return;
        }

        let remainder = &self.displayed_input[self.cursor_position..];
        if let Some((offset, grapheme)) = remainder.grapheme_indices(true).next() {
            self.cursor_position += offset + grapheme.len();
            self.refresh_cursor_display_offset();
        }
    }

    pub fn move_cursor_word_left(&mut self) {
        if self.cursor_position == 0 {
            return;
        }

        self.cursor_position = self.displayed_input[..self.cursor_position]
            .unicode_word_indices()
            .map(|(index, _)| index)
            .next_back()
            .unwrap_or(0);
        self.refresh_cursor_display_offset();
    }

    pub fn move_cursor_word_right(&mut self) {
        let Some((index, _)) = self
            .displayed_input
            .unicode_word_indices()
            .find(|(index, _)| *index > self.cursor_position)
        else {
            self.cursor_position = self.displayed_input.len();
            self.refresh_cursor_display_offset();
            return;
        };

        self.cursor_position = index;
        self.refresh_cursor_display_offset();
    }

    pub fn move_cursor_to_start(&mut self) {
        self.cursor_position = 0;
        self.cursor_display_offset = 0;
    }

    pub fn move_cursor_to_end(&mut self) {
        self.cursor_position = self.displayed_input.len();
        self.refresh_cursor_display_offset();
    }

    /// Browse one history ring. Both rings share a single typed-input draft,
    /// so descending to the bottom of either ring restores the same draft.
    pub fn move_history(&mut self, ring: HistoryRing, direction: HistoryDirection) {
        let (entries, index) = match ring {
            HistoryRing::Game => (&mut self.game_history.entries, &mut self.game_history.index),
            HistoryRing::Slash => (
                &mut self.slash_history.entries,
                &mut self.slash_history.index,
            ),
        };
        let previous_index = *index;

        match direction {
            HistoryDirection::Previous if *index > 0 => *index -= 1,
            HistoryDirection::Next if *index < entries.len() => *index += 1,
            _ => {}
        }

        if previous_index == *index {
            return;
        }

        if previous_index == entries.len() {
            self.current_typed_input.clone_from(&self.displayed_input);
        }
        if *index < entries.len() {
            self.displayed_input.clone_from(&entries[*index]);
        } else {
            self.displayed_input.clone_from(&self.current_typed_input);
        }
        self.cursor_position = self.displayed_input.len();
        self.refresh_cursor_display_offset();
    }

    pub fn cursor_offset(&self, hide_input: bool) -> u16 {
        if hide_input {
            1
        } else {
            self.cursor_display_offset + 1
        }
    }

    /// Render the prompt and visible input without cloning the current buffer.
    pub fn render_line(&self, hide_input: bool) -> Line<'_> {
        if hide_input {
            Line::from(vec![Span::raw(">")])
        } else {
            Line::from(vec![Span::raw(">"), Span::raw(self.displayed_input())])
        }
    }

    pub fn displayed_input(&self) -> &str {
        &self.displayed_input
    }

    pub fn take_displayed_input(&mut self) -> String {
        self.cursor_position = 0;
        self.cursor_display_offset = 0;
        mem::take(&mut self.displayed_input)
    }

    /// Record a submitted line in the ring that matches its kind: client slash
    /// commands go to the slash ring, everything else to the game ring. A submit
    /// is a fresh start in every ring, so all browse positions reset.
    pub fn push_history(&mut self, input: String) {
        if Self::is_slash_command(&input) {
            self.slash_history.push(input);
            self.game_history.index = self.game_history.entries.len();
        } else {
            self.game_history.push(input);
            self.slash_history.index = self.slash_history.entries.len();
        }
    }

    /// A client slash command line starts with `/` after leading whitespace.
    pub fn is_slash_command(line: &str) -> bool {
        line.trim_start().starts_with('/')
    }

    pub fn clear_all(&mut self) {
        self.displayed_input.clear();
        self.current_typed_input.clear();
        self.cursor_position = 0;
        self.cursor_display_offset = 0;
    }

    pub fn clear_current_typed_input(&mut self) {
        self.current_typed_input.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::{HistoryDirection, HistoryRing, InputState};

    #[test]
    fn history_moves_and_restores_typed_input() {
        let mut state = InputState::new();
        state.insert_char('h');
        state.insert_char('i');
        let history_entry = state.take_displayed_input();
        state.push_history(history_entry);

        state.insert_char('b');
        state.insert_char('y');
        state.insert_char('e');
        state.move_history(HistoryRing::Game, HistoryDirection::Previous);

        assert_eq!(state.displayed_input(), "hi");

        state.move_history(HistoryRing::Game, HistoryDirection::Next);
        assert_eq!(state.displayed_input(), "bye");
        assert_eq!(state.cursor_offset(false), 4);

        state.insert_char('!');
        assert_eq!(state.displayed_input(), "bye!");
    }

    #[test]
    fn history_skips_empty_entries_and_consecutive_duplicates() {
        let mut state = InputState::new();

        state.push_history(String::new());
        state.push_history("look".to_string());
        state.push_history("look".to_string());
        state.push_history("north".to_string());

        state.move_history(HistoryRing::Game, HistoryDirection::Previous);
        assert_eq!(state.displayed_input(), "north");

        state.move_history(HistoryRing::Game, HistoryDirection::Previous);
        assert_eq!(state.displayed_input(), "look");

        state.move_history(HistoryRing::Game, HistoryDirection::Previous);
        assert_eq!(state.displayed_input(), "look");
    }

    #[test]
    fn backspace_removes_last_grapheme() {
        let mut state = InputState::new();
        state.insert_char('h');
        state.insert_char('i');
        state.backspace();

        assert_eq!(state.displayed_input(), "h");
    }

    #[test]
    fn cursor_left_and_right_move_one_grapheme() {
        let mut state = InputState::new();
        state.insert_char('a');
        state.insert_char('é');
        state.insert_char('b');

        state.move_cursor_left();
        assert_eq!(state.cursor_offset(false), 3);

        state.move_cursor_left();
        assert_eq!(state.cursor_offset(false), 2);

        state.move_cursor_right();
        assert_eq!(state.cursor_offset(false), 3);
    }

    #[test]
    fn insert_and_backspace_work_in_middle_of_input() {
        let mut state = InputState::new();
        state.insert_char('h');
        state.insert_char('i');
        state.move_cursor_left();
        state.insert_char('!');

        assert_eq!(state.displayed_input(), "h!i");
        assert_eq!(state.cursor_offset(false), 3);

        state.backspace();
        assert_eq!(state.displayed_input(), "hi");
        assert_eq!(state.cursor_offset(false), 2);
    }

    #[test]
    fn delete_removes_grapheme_after_cursor() {
        let mut state = InputState::new();
        for character in "aéb".chars() {
            state.insert_char(character);
        }
        state.move_cursor_left();
        state.move_cursor_left();

        state.delete();

        assert_eq!(state.displayed_input(), "ab");
        assert_eq!(state.cursor_offset(false), 2);
    }

    #[test]
    fn insert_str_inserts_text_at_cursor_once() {
        let mut state = InputState::new();
        state.insert_str("hello");
        state.move_cursor_left();
        state.move_cursor_left();

        state.insert_str("yy");

        assert_eq!(state.displayed_input(), "helyylo");
        assert_eq!(state.cursor_offset(false), 6);
    }

    #[test]
    fn word_left_jumps_to_previous_word_start() {
        let mut state = InputState::new();
        for character in "look, north now".chars() {
            state.insert_char(character);
        }

        state.move_cursor_word_left();
        assert_eq!(state.cursor_offset(false), 13);

        state.move_cursor_word_left();
        assert_eq!(state.cursor_offset(false), 7);

        state.move_cursor_word_left();
        assert_eq!(state.cursor_offset(false), 1);
    }

    #[test]
    fn word_right_jumps_to_next_word_start_or_input_end() {
        let mut state = InputState::new();
        for character in "look, north now".chars() {
            state.insert_char(character);
        }
        state.move_cursor_word_left();
        state.move_cursor_word_left();
        state.move_cursor_word_left();

        state.move_cursor_word_right();
        assert_eq!(state.cursor_offset(false), 7);

        state.move_cursor_word_right();
        assert_eq!(state.cursor_offset(false), 13);

        state.move_cursor_word_right();
        assert_eq!(state.cursor_offset(false), 16);
    }

    #[test]
    fn home_and_end_move_to_input_boundaries() {
        let mut state = InputState::new();
        for character in "héllo".chars() {
            state.insert_char(character);
        }
        state.move_cursor_left();

        state.move_cursor_to_start();
        assert_eq!(state.cursor_offset(false), 1);

        state.insert_char('>');
        assert_eq!(state.displayed_input(), ">héllo");

        state.move_cursor_to_end();
        assert_eq!(state.cursor_offset(false), 7);

        state.insert_char('<');
        assert_eq!(state.displayed_input(), ">héllo<");
    }

    #[test]
    fn cursor_offset_starts_after_prompt() {
        let mut state = InputState::new();

        assert_eq!(state.cursor_offset(false), 1);

        state.insert_char('h');
        state.insert_char('i');

        assert_eq!(state.cursor_offset(false), 3);
    }

    #[test]
    fn history_navigation_returns_to_empty_input_after_submit() {
        // Regression: after submitting a command, navigating history up then
        // down must return an empty input, not the previously submitted command.
        let mut state = InputState::new();
        state.insert_char('l');
        state.insert_char('o');
        state.insert_char('o');
        state.insert_char('k');
        let history_entry = state.take_displayed_input();
        state.push_history(history_entry);
        state.clear_current_typed_input();

        state.move_history(HistoryRing::Game, HistoryDirection::Previous);
        assert_eq!(state.displayed_input(), "look");

        state.move_history(HistoryRing::Game, HistoryDirection::Next);
        assert_eq!(state.displayed_input(), "");
    }

    #[test]
    fn hidden_input_cursor_offset_starts_after_prompt() {
        let state = InputState::new();

        assert_eq!(state.cursor_offset(true), 1);
    }

    #[test]
    fn render_line_reuses_visible_input_without_cloning_text() {
        let mut state = InputState::new();
        state.insert_str("look");

        let rendered = state.render_line(false);

        assert_eq!(rendered.spans.len(), 2);
        assert_eq!(rendered.spans[0].content.as_ref(), ">");
        assert_eq!(rendered.spans[1].content.as_ref(), "look");
    }

    #[test]
    fn cursor_offset_stays_correct_after_history_and_clear_paths() {
        let mut state = InputState::new();
        state.insert_str("hé");
        let history_entry = state.take_displayed_input();
        state.push_history(history_entry);

        state.insert_str("🙂x");
        assert_eq!(state.cursor_offset(false), 3);

        state.move_history(HistoryRing::Game, HistoryDirection::Previous);
        assert_eq!(state.displayed_input(), "hé");
        assert_eq!(state.cursor_offset(false), 3);

        state.move_history(HistoryRing::Game, HistoryDirection::Next);
        assert_eq!(state.displayed_input(), "🙂x");
        assert_eq!(state.cursor_offset(false), 3);

        state.clear_all();
        assert_eq!(state.displayed_input(), "");
        assert_eq!(state.cursor_offset(false), 1);
    }

    #[test]
    fn editing_history_entry_promotes_it_to_current_typed_input() {
        let mut state = InputState::new();
        state.push_history("look".to_string());
        state.insert_str("say");

        state.move_history(HistoryRing::Game, HistoryDirection::Previous);
        assert_eq!(state.displayed_input(), "look");

        state.insert_char('!');
        assert_eq!(state.displayed_input(), "look!");

        state.move_history(HistoryRing::Game, HistoryDirection::Previous);
        assert_eq!(state.displayed_input(), "look");

        state.move_history(HistoryRing::Game, HistoryDirection::Next);
        assert_eq!(state.displayed_input(), "look!");
    }

    #[test]
    fn slash_commands_route_to_slash_ring_and_game_commands_to_game_ring() {
        let mut state = InputState::new();
        state.push_history("look".to_string());
        state.push_history("/clear".to_string());
        state.push_history("/help".to_string());

        state.move_history(HistoryRing::Slash, HistoryDirection::Previous);
        assert_eq!(state.displayed_input(), "/help");

        state.move_history(HistoryRing::Slash, HistoryDirection::Previous);
        assert_eq!(state.displayed_input(), "/clear");

        state.move_history(HistoryRing::Slash, HistoryDirection::Next);
        assert_eq!(state.displayed_input(), "/help");

        state.move_history(HistoryRing::Slash, HistoryDirection::Next);
        assert_eq!(state.displayed_input(), "");

        state.move_history(HistoryRing::Game, HistoryDirection::Previous);
        assert_eq!(state.displayed_input(), "look");
    }

    #[test]
    fn slash_routing_ignores_leading_whitespace() {
        let mut state = InputState::new();
        state.push_history("  /clear".to_string());

        state.move_history(HistoryRing::Game, HistoryDirection::Previous);
        assert_eq!(state.displayed_input(), "");

        state.move_history(HistoryRing::Slash, HistoryDirection::Previous);
        assert_eq!(state.displayed_input(), "  /clear");
    }

    #[test]
    fn rings_browse_independently() {
        let mut state = InputState::new();
        state.push_history("clear".to_string());
        state.push_history("/clear".to_string());
        state.push_history("/help".to_string());

        state.move_history(HistoryRing::Slash, HistoryDirection::Previous);
        assert_eq!(state.displayed_input(), "/help");
        state.move_history(HistoryRing::Slash, HistoryDirection::Previous);
        assert_eq!(state.displayed_input(), "/clear");

        state.move_history(HistoryRing::Game, HistoryDirection::Previous);
        assert_eq!(state.displayed_input(), "clear");

        // The slash ring index still sits on its first entry.
        state.move_history(HistoryRing::Slash, HistoryDirection::Next);
        assert_eq!(state.displayed_input(), "/help");
    }

    #[test]
    fn crossing_rings_overwrites_the_shared_draft() {
        // Accepted simplification (PRD): leaving the draft through a second
        // ring captures the first ring's displayed entry into the shared draft.
        let mut state = InputState::new();
        state.push_history("clear".to_string());
        state.push_history("/clear".to_string());

        state.move_history(HistoryRing::Slash, HistoryDirection::Previous);
        assert_eq!(state.displayed_input(), "/clear");

        state.move_history(HistoryRing::Game, HistoryDirection::Previous);
        assert_eq!(state.displayed_input(), "clear");

        state.move_history(HistoryRing::Game, HistoryDirection::Next);
        assert_eq!(state.displayed_input(), "/clear");
    }

    #[test]
    fn same_line_in_both_rings_is_not_a_duplicate() {
        let mut state = InputState::new();
        state.push_history("clear".to_string());
        state.push_history("/clear".to_string());
        state.push_history("/clear".to_string());

        // The slash duplicate is skipped; the game entry is kept separately.
        state.move_history(HistoryRing::Slash, HistoryDirection::Previous);
        assert_eq!(state.displayed_input(), "/clear");
        state.move_history(HistoryRing::Game, HistoryDirection::Previous);
        assert_eq!(state.displayed_input(), "clear");
    }

    #[test]
    fn submitting_a_line_resets_both_ring_positions() {
        let mut state = InputState::new();
        state.push_history("look".to_string());
        state.push_history("north".to_string());
        state.push_history("/clear".to_string());

        state.move_history(HistoryRing::Game, HistoryDirection::Previous);
        assert_eq!(state.displayed_input(), "north");
        state.push_history("/help".to_string());

        // A submit is a fresh start: Up recalls the newest game entry again.
        state.move_history(HistoryRing::Game, HistoryDirection::Previous);
        assert_eq!(state.displayed_input(), "north");
        state.move_history(HistoryRing::Game, HistoryDirection::Previous);
        assert_eq!(state.displayed_input(), "look");
    }

    #[test]
    fn slash_ring_records_unknown_commands() {
        let mut state = InputState::new();
        state.push_history("/ll".to_string());

        state.move_history(HistoryRing::Game, HistoryDirection::Previous);
        assert_eq!(state.displayed_input(), "");

        state.move_history(HistoryRing::Slash, HistoryDirection::Previous);
        assert_eq!(state.displayed_input(), "/ll");
    }

    #[test]
    fn editing_slash_history_entry_promotes_it_to_draft() {
        let mut state = InputState::new();
        state.push_history("/clear".to_string());

        state.move_history(HistoryRing::Slash, HistoryDirection::Previous);
        assert_eq!(state.displayed_input(), "/clear");

        state.insert_char('!');
        assert_eq!(state.displayed_input(), "/clear!");

        state.move_history(HistoryRing::Slash, HistoryDirection::Previous);
        assert_eq!(state.displayed_input(), "/clear");

        state.move_history(HistoryRing::Slash, HistoryDirection::Next);
        assert_eq!(state.displayed_input(), "/clear!");
    }

    #[test]
    fn slash_ring_browse_restores_game_ring_typed_draft() {
        let mut state = InputState::new();
        state.push_history("/kill".to_string());
        state.insert_str("hi");

        state.move_history(HistoryRing::Slash, HistoryDirection::Previous);
        assert_eq!(state.displayed_input(), "/kill");

        state.move_history(HistoryRing::Slash, HistoryDirection::Next);
        assert_eq!(state.displayed_input(), "hi");
    }
}
