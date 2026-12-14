mod dialogs;
mod input_state;
mod output_buffer;
mod player_logger;
mod raw_logger;
mod scrollback;
mod session_lifecycle;
mod session_state;
mod telnet_buffer;
mod util;

#[cfg(test)]
mod fake_connection_coordinator;

use crate::ansi::StyledLine;
use crate::automation::{Action, Automation};
use crate::combat_awareness::{CombatAwareness, CombatAwarenessEffect};
use crate::combat_damage::DamageCollector;
use crate::config::{ConfigManager, GenericCommandsConfig, UserSettings};
use crate::generic_commands::GenericCommands;
use crate::guilds::{
    Guild,
    catalog::{self, GuildKey, GuildSelection},
    grouping::{DEFAULT_GUILD_PRIMARY_KEYWORD, thematic_index_for_keyword},
};
use crate::player_profile::{self, PlayerRuntimeProfile};
use crate::secondary_status::SecondaryStatus;
use crate::stats::Stats;
use crate::ui::{Renderer, ViewModel};
use crate::{command, triggers};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use dialogs::{
    GenericCommandsDialog, GuildDialog, MonkDialog, SAVE_ERROR_CONFIG_UNAVAILABLE,
    SAVE_ERROR_PERSIST_FAILED, SettingsDialog, TriggersDialog, apply_guild_dialog_keystroke,
};
use input_state::InputState;
use libmudtelnet::events::TelnetEvents;
use log::{error, warn};
use player_logger::PlayerLogger;
use ratatui::Frame;
use ratatui::text::Line;
use raw_logger::RawLogger;
use std::sync::mpsc::Receiver;
use telnet_buffer::TelnetBuffer;
use tokio::sync::{mpsc::UnboundedSender, oneshot};
use util::show_clock;

use output_buffer::OutputBuffer;
use scrollback::Scrollback;
use session_lifecycle::{
    FreshSessionPlan, FreshSessionReset, OutputDisposition, SessionLifecycle, complete_connect,
    prepare_connect,
};
use session_state::{LoginState, SessionState};

pub type ConnectionId = u64;

pub const INITIAL_CONNECTION_ID: ConnectionId = 0;

pub enum AppEvent {
    RawInput {
        connection_id: ConnectionId,
        bytes: Vec<u8>,
    },
    Telnet {
        connection_id: ConnectionId,
        event: TelnetEvents,
    },
}

pub struct ConnectionChannels {
    pub event_receiver: Receiver<AppEvent>,
    pub command_sender: UnboundedSender<String>,
}

pub enum ReconnectResult {
    Connected(ConnectionChannels),
    Failed(String),
    Pending(oneshot::Receiver<Result<ConnectionChannels, String>>),
}

pub trait ConnectionCoordinator {
    /// Begin reconnecting; pending completion must wake the client event loop.
    fn reconnect(&mut self, connection_id: ConnectionId) -> ReconnectResult;
}

pub struct BatApp {
    output: OutputBuffer,
    input: InputState,
    session: SessionState,
    stats: Stats,
    secondary_status: SecondaryStatus,
    combat_awareness: CombatAwareness,
    damage_collector: DamageCollector,
    event_receiver: Receiver<AppEvent>,
    command_sender: UnboundedSender<String>,
    connection_coordinator: Box<dyn ConnectionCoordinator>,
    session_lifecycle: SessionLifecycle,
    pending_reconnect: Option<oneshot::Receiver<Result<ConnectionChannels, String>>>,
    telnet_buffer: TelnetBuffer,
    selected_guilds: Vec<Box<dyn Guild>>,
    selected_guild_triggers: Vec<triggers::Trigger>,
    guild_selection: GuildSelection,
    should_quit: bool,
    pending_terminal_clear: bool,
    redraw_needed: bool,
    automation: Automation,
    config_manager: Option<ConfigManager>,
    user_config_loaded: bool,
    player_profile: PlayerRuntimeProfile,
    guild_dialog: Option<GuildDialog>,
    generic_commands: GenericCommands,
    generic_commands_dialog: Option<GenericCommandsDialog>,
    triggers_dialog: Option<TriggersDialog>,
    monk_dialog: Option<MonkDialog>,
    settings_dialog: Option<SettingsDialog>,
    player_logger: Option<PlayerLogger>,
    raw_logger: Option<RawLogger>,
    scrollback: Scrollback,
}

impl BatApp {
    pub fn new(
        event_receiver: Receiver<AppEvent>,
        command_sender: UnboundedSender<String>,
        connection_coordinator: Box<dyn ConnectionCoordinator>,
        viewer_port: u16,
    ) -> Self {
        let config_manager = match ConfigManager::new() {
            Ok(mut manager) => {
                if let Err(e) = manager.init_base() {
                    error!("failed to initialize base config: {e}");
                }
                Some(manager)
            }
            Err(e) => {
                error!("failed to initialize config manager: {e}");
                None
            }
        };
        let damage_collector = match &config_manager {
            Some(manager) => {
                let db_path = manager.base_dir().join("combat_damage.db");
                match crate::combat_damage::open_db(&db_path) {
                    Ok(conn) => {
                        if let Err(error) = crate::combat_damage::run_backfills(&conn) {
                            warn!("failed to backfill combat damage database: {error}");
                        }
                        DamageCollector::new(conn)
                    }
                    Err(error) => {
                        warn!("failed to open combat damage database: {error}");
                        DamageCollector::inert()
                    }
                }
            }
            None => DamageCollector::inert(),
        };
        let _damage_viewer = config_manager.as_ref().map(|manager| {
            crate::combat_damage::spawn_server(
                manager.base_dir().join("combat_damage.db"),
                viewer_port,
            )
        });
        let mut app = BatApp {
            output: OutputBuffer::new(),
            input: InputState::new(),
            session: SessionState::new(),
            stats: Default::default(),
            secondary_status: SecondaryStatus::default(),
            combat_awareness: CombatAwareness::default(),
            damage_collector,
            event_receiver,
            command_sender,
            connection_coordinator,
            session_lifecycle: SessionLifecycle::new(),
            pending_reconnect: None,
            telnet_buffer: TelnetBuffer::new(),
            selected_guilds: Vec::new(),
            selected_guild_triggers: Vec::new(),
            guild_selection: GuildSelection::default(),
            should_quit: false,
            pending_terminal_clear: false,
            redraw_needed: true,
            automation: Automation::new(),
            config_manager,
            user_config_loaded: false,
            player_profile: PlayerRuntimeProfile::default(),
            guild_dialog: None,
            generic_commands: GenericCommands::default(),
            generic_commands_dialog: None,
            triggers_dialog: None,
            monk_dialog: None,
            settings_dialog: None,
            player_logger: PlayerLogger::new().ok(),
            raw_logger: RawLogger::new().ok(),
            scrollback: Scrollback::new(),
        };

        app.apply_guild_selection(app.guild_selection.clone());
        app.request_redraw();

        app
    }

    fn process_input_lines(&mut self, lines: Vec<String>) {
        let mut output_lines = Vec::new();
        let mut automation_lines = Vec::new();

        for line in lines {
            let mut styled_line = StyledLine::new(&line);
            let was_logged_in = self.session.is_logged_in();
            if self.session.update_login_state(&styled_line.plain_line) {
                self.input.clear_all();
            }
            if was_logged_in && !self.session.is_logged_in() {
                self.damage_collector.reset_buffer();
            }
            if !was_logged_in && self.session.is_logged_in() {
                if let Some(login_name) = self.session.login_name()
                    && let Some(disposition) =
                        self.session_lifecycle.on_post_connect_login(login_name)
                    && disposition == OutputDisposition::ClearOutput
                {
                    self.output.clear();
                    self.scrollback.follow_latest();
                }
                let nergal_was_selected = self.guild_selection.is_selected(GuildKey::Nergal);
                self.load_user_config();
                // Profile loading already refreshes a newly selected Nergal.
                if nergal_was_selected
                    && self.guild_selection.is_selected(GuildKey::Nergal)
                    && !self.send_command("nergal sc".to_string())
                {
                    warn!("failed to request Nergal score after login");
                }
                self.stats.set_recovery_bracket_defaults_for_login();
            }
            if let Some(player_name) = self.session.login_name()
                && let Some(logger) = self.player_logger.as_mut()
            {
                logger.set_player_name(player_name);
            }
            if let Some(logger) = self.player_logger.as_mut()
                && let Err(e) = logger.log_line(&styled_line.plain_line)
            {
                warn!("failed to log line: {e}");
            }

            if self.session.is_logged_in() {
                if let Some(player_name) = self.session.login_name() {
                    self.damage_collector
                        .handle_line(&styled_line.plain_line, player_name);
                }
                let ca_result = self
                    .combat_awareness
                    .handle_incoming_line(&styled_line.plain_line);
                self.apply_combat_awareness_effects(ca_result.effects);
                if ca_result.gag {
                    styled_line.gag = true;
                    output_lines.push(styled_line);
                    continue;
                }
                let trigger_context = triggers::TriggerContext::new(
                    self.automation.flags(),
                    self.automation.vars(),
                    self.player_profile.settings.rig_for_triggers(),
                    self.session.login_name(),
                    self.player_profile.monk_skills_config.clone(),
                );
                let result = triggers::process(
                    &trigger_context,
                    &self.selected_guild_triggers,
                    &styled_line.plain_line,
                    &self.player_profile.trigger_config,
                );
                self.apply_stats_effects(result.stats);
                self.apply_secondary_status_effects(result.secondary_status);
                self.apply_automation_actions(result.actions);
                let mut new_lines = result.lines;
                self.apply_original_line_effects(&mut styled_line, result.original);
                automation_lines.extend(new_lines.iter().map(|line| line.plain_line.clone()));
                automation_lines.push(styled_line.plain_line.clone());
                new_lines.push(styled_line);
                output_lines.extend(new_lines);
            } else {
                output_lines.push(styled_line);
            }
        }

        if self.session.is_logged_in() {
            for line in &automation_lines {
                self.run_automation(line);
            }
        }

        self.output.append_lines(output_lines);
        self.request_redraw();
    }

    fn reset_dialogs(&mut self) {
        self.guild_dialog = None;
        self.generic_commands_dialog = None;
        self.triggers_dialog = None;
        self.settings_dialog = None;
        self.monk_dialog = None;
        self.request_redraw();
    }

    pub fn read_input(&mut self) {
        self.poll_reconnect();
        while let Ok(event) = self.event_receiver.try_recv() {
            match event {
                AppEvent::RawInput {
                    connection_id,
                    bytes,
                } => {
                    if self.session_lifecycle.is_stale(connection_id) {
                        continue;
                    }
                    if let Some(logger) = self.raw_logger.as_mut()
                        && let Err(e) = logger.write_bytes(&bytes)
                    {
                        warn!("failed to write raw log: {e}");
                    }
                }
                AppEvent::Telnet {
                    connection_id,
                    event,
                } => {
                    if self.session_lifecycle.is_stale(connection_id) {
                        continue;
                    }
                    let lines = self.telnet_buffer.handle_event(&event);
                    if !lines.is_empty() {
                        self.process_input_lines(lines);
                    }
                }
            }
        }
    }

    pub fn should_quit(&self) -> bool {
        self.should_quit
    }

    pub fn take_pending_terminal_clear(&mut self) -> bool {
        let pending = self.pending_terminal_clear;
        self.pending_terminal_clear = false;
        pending
    }

    /// Consume the pending redraw flag set by visible state changes.
    pub fn take_redraw(&mut self) -> bool {
        let redraw_needed = self.redraw_needed;
        self.redraw_needed = false;
        redraw_needed
    }

    /// Mark the UI dirty so the next loop iteration redraws the terminal.
    pub fn request_redraw(&mut self) {
        self.redraw_needed = true;
    }

    pub fn handle_key_event(&mut self, event: KeyEvent) {
        self.request_redraw();
        if self.guild_dialog.is_some() {
            self.handle_guild_dialog_event(event);
            return;
        }
        if self.generic_commands_dialog.is_some() {
            self.handle_generic_commands_dialog_event(event);
            return;
        }
        if self.triggers_dialog.is_some() {
            self.handle_triggers_dialog_event(event);
            return;
        }
        if self.settings_dialog.is_some() {
            self.handle_settings_dialog_event(event);
            return;
        }
        if self.monk_dialog.is_some() {
            self.handle_monk_dialog_event(event);
            return;
        }
        match event.code {
            KeyCode::Enter => self.submit_input(),
            KeyCode::PageUp => self.scrollback.page_up(),
            KeyCode::PageDown => self.scrollback.page_down(),
            KeyCode::Backspace => self.input.backspace(),
            KeyCode::Delete => self.input.delete(),
            KeyCode::Home => self.input.move_cursor_to_start(),
            KeyCode::End => self.input.move_cursor_to_end(),
            KeyCode::Left if event.modifiers.contains(KeyModifiers::CONTROL) => {
                self.input.move_cursor_word_left();
            }
            KeyCode::Left => self.input.move_cursor_left(),
            KeyCode::Right if event.modifiers.contains(KeyModifiers::CONTROL) => {
                self.input.move_cursor_word_right();
            }
            KeyCode::Right => self.input.move_cursor_right(),
            KeyCode::Up if event.modifiers.contains(KeyModifiers::SHIFT) => {
                self.input.move_history(
                    input_state::HistoryRing::Slash,
                    input_state::HistoryDirection::Previous,
                );
            }
            KeyCode::Down if event.modifiers.contains(KeyModifiers::SHIFT) => {
                self.input.move_history(
                    input_state::HistoryRing::Slash,
                    input_state::HistoryDirection::Next,
                );
            }
            KeyCode::Up
                if self.session.is_logged_in()
                    && !event.modifiers.contains(KeyModifiers::SHIFT) =>
            {
                self.input.move_history(
                    input_state::HistoryRing::Game,
                    input_state::HistoryDirection::Previous,
                );
            }
            KeyCode::Down
                if self.session.is_logged_in()
                    && !event.modifiers.contains(KeyModifiers::SHIFT) =>
            {
                self.input.move_history(
                    input_state::HistoryRing::Game,
                    input_state::HistoryDirection::Next,
                );
            }
            KeyCode::Char(c)
                if !event.modifiers.contains(KeyModifiers::CONTROL)
                    && !event.modifiers.contains(KeyModifiers::ALT) =>
            {
                self.input.insert_char(c);
            }
            _ => {}
        }
    }

    pub fn handle_paste_event(&mut self, text: String) {
        self.request_redraw();
        if self.guild_dialog.is_some()
            || self.generic_commands_dialog.is_some()
            || self.triggers_dialog.is_some()
            || self.settings_dialog.is_some()
            || self.monk_dialog.is_some()
        {
            return;
        }

        let normalized = text.replace("\r\n", "\n").replace('\r', "\n");
        let mut lines = normalized.split('\n').peekable();
        while let Some(line) = lines.next() {
            self.input.insert_str(line);
            if lines.peek().is_some() {
                self.submit_input();
            }
        }
    }

    pub fn draw(&mut self, frame: &mut Frame<'_>) {
        let show_stats = self.session.is_logged_in();

        let combat_status_lines = if show_stats {
            crate::ui::render_combat_status_lines(
                self.combat_awareness.is_active(),
                self.combat_awareness.snapshot(),
                frame.area().width,
            )
        } else {
            Vec::new()
        };
        let secondary_status_lines = if show_stats {
            self.secondary_status
                .render_lines(frame.area().width, &self.guild_selection)
        } else {
            Vec::new()
        };

        let output_area = Renderer::layout(
            frame.area(),
            combat_status_lines.len(),
            secondary_status_lines.len(),
        )[0];
        let output_lines = self.prepare_output(output_area);
        let stats_line = if show_stats {
            self.stats.render_inline(&self.guild_selection)
        } else {
            Line::from("")
        };
        let hide_input = self.session.login_state() == LoginState::Password;
        let input_text = self.input.render_line(hide_input);
        let view = ViewModel {
            output_lines,
            show_stats,
            stats_line,
            combat_status_lines,
            secondary_status_lines,
            clock: show_clock(),
            input_text,
            cursor_offset: self.input.cursor_offset(hide_input),
            show_cursor: self.guild_dialog.is_none()
                && self.generic_commands_dialog.is_none()
                && self.triggers_dialog.is_none()
                && self.settings_dialog.is_none()
                && self.monk_dialog.is_none(),
            guild_dialog: self.guild_dialog.as_ref().map(|dialog| dialog.view_model()),
            generic_commands_dialog: self
                .generic_commands_dialog
                .as_ref()
                .map(|dialog| dialog.view_model()),
            triggers_dialog: self
                .triggers_dialog
                .as_ref()
                .map(|dialog| dialog.view_model()),
            monk_dialog: self.monk_dialog.as_ref().map(|dialog| dialog.view_model()),
            settings_dialog: self
                .settings_dialog
                .as_ref()
                .map(|dialog| dialog.view_model()),
        };

        Renderer::render(frame, &view);
    }

    /// Copy only selected wrapped rows; width/cache invalidation stays in OutputBuffer.
    fn prepare_output(&mut self, area: ratatui::layout::Rect) -> Vec<Line<'static>> {
        let rows = self.output.wrapped_lines(area.width);
        self.scrollback
            .update_viewport(rows.len(), usize::from(area.height));
        rows[self.scrollback.visible_range()].to_vec()
    }

    fn submit_input(&mut self) {
        if !self.session.is_logged_in() {
            let input = self.input.take_displayed_input();
            if input_state::InputState::is_slash_command(&input) {
                let effects = command::dispatch(
                    command::CommandDispatchInput::new(
                        &input,
                        false,
                        self.automation.flags().clone(),
                        self.automation.vars().clone(),
                        self.player_profile.monk_skills_config.clone(),
                        self.guild_selection.clone(),
                        self.player_profile.trigger_config.clone(),
                    ),
                    &self.selected_guilds,
                    &command::build_guild_command_lookup(&self.selected_guilds),
                    &self.generic_commands,
                );
                if self.apply_command_effects(effects) {
                    self.scrollback.follow_latest();
                }
                // Slash submits stay recallable before login, but nothing typed
                // at the password prompt is ever recalled.
                if self.session.login_state() != LoginState::Password {
                    self.input.push_history(input);
                }
            } else {
                if !input.is_empty() && self.session.login_state() == LoginState::Name {
                    self.session.set_login_name(input.clone());
                }
                if !input.is_empty() && self.session.login_state() == LoginState::Choice {
                    self.session.set_last_login_input(input.clone());
                }
                if self.send_command(input) {
                    self.scrollback.follow_latest();
                }
            }

            self.input.clear_current_typed_input();
            return;
        }

        let effects = command::dispatch(
            command::CommandDispatchInput::new(
                self.input.displayed_input(),
                true,
                self.automation.flags().clone(),
                self.automation.vars().clone(),
                self.player_profile.monk_skills_config.clone(),
                self.guild_selection.clone(),
                self.player_profile.trigger_config.clone(),
            ),
            &self.selected_guilds,
            &command::build_guild_command_lookup(&self.selected_guilds),
            &self.generic_commands,
        );

        if self.apply_user_command_effects(effects) {
            self.scrollback.follow_latest();
        }

        let input = self.input.take_displayed_input();
        self.input.push_history(input);
        self.input.clear_current_typed_input();
    }

    fn run_automation(&mut self, line: &str) {
        for cmd in self.automation.process_line(line) {
            self.send_command(cmd);
        }
    }

    fn apply_command_effects(&mut self, effects: Vec<command::CommandEffect>) -> bool {
        self.apply_command_effects_inner(effects, false)
    }

    fn apply_user_command_effects(&mut self, effects: Vec<command::CommandEffect>) -> bool {
        self.apply_command_effects_inner(effects, true)
    }

    fn apply_command_effects_inner(
        &mut self,
        effects: Vec<command::CommandEffect>,
        count_user_game_sends: bool,
    ) -> bool {
        let mut sent_command = false;
        for effect in effects {
            match effect {
                command::CommandEffect::Send(command) => {
                    let count_for_probe = count_user_game_sends && !command.trim().is_empty();
                    if self.send_command(command) {
                        sent_command = true;
                        if count_for_probe
                            && let Some(effect) = self.combat_awareness.observe_user_game_command()
                        {
                            sent_command |= self.apply_combat_awareness_effects(vec![effect]);
                        }
                    }
                }
                command::CommandEffect::Automation(action) => {
                    sent_command |= self.apply_automation_actions(vec![action]);
                }
                command::CommandEffect::Output(line) => {
                    self.output.append_lines(vec![line]);
                    self.request_redraw();
                }
                command::CommandEffect::OpenDialog(kind) => match kind {
                    command::DialogKind::Guilds => self.open_guilds_dialog(),
                    command::DialogKind::GenericCommands => self.open_generic_commands_dialog(),
                    command::DialogKind::Triggers => self.open_triggers_dialog(),
                    command::DialogKind::Settings => self.open_settings_dialog(),
                    command::DialogKind::Monk => self.open_monk_dialog(),
                },
                command::CommandEffect::Reconnect => self.start_reconnect(),
                command::CommandEffect::ToggleRawLogs => self.toggle_raw_logs(),
                command::CommandEffect::Quit => {
                    self.should_quit = true;
                    self.request_redraw();
                }
                command::CommandEffect::Redraw => {
                    self.pending_terminal_clear = true;
                    self.request_redraw();
                }
            }
        }
        sent_command
    }

    fn start_reconnect(&mut self) {
        let pre_connect_login_name = self.session.login_name().map(str::to_string);
        let plan = match prepare_connect(&mut self.session_lifecycle, pre_connect_login_name) {
            Ok(plan) => plan,
            Err(()) => {
                self.output
                    .append_lines(vec![StyledLine::new("Reconnect already in progress.")]);
                self.request_redraw();
                return;
            }
        };

        self.apply_fresh_session_plan(plan);
        // Disconnect the old writer immediately, including when the new attempt fails.
        self.command_sender = tokio::sync::mpsc::unbounded_channel().0;
        self.output
            .append_lines(vec![StyledLine::new("Reconnect started.")]);
        self.request_redraw();

        let result = complete_connect(
            &mut self.session_lifecycle,
            self.connection_coordinator.as_mut(),
            plan,
        );
        self.apply_reconnect_result(result);
    }

    /// Install completed socket setup without waiting; a dropped task permits retry.
    fn poll_reconnect(&mut self) {
        let Some(receiver) = self.pending_reconnect.as_mut() else {
            return;
        };
        let result = match receiver.try_recv() {
            Ok(result) => result,
            Err(oneshot::error::TryRecvError::Empty) => return,
            Err(oneshot::error::TryRecvError::Closed) => Err("connection task stopped".into()),
        };
        self.pending_reconnect = None;
        self.session_lifecycle.set_reconnect_in_progress(false);
        let result = match result {
            Ok(channels) => ReconnectResult::Connected(channels),
            Err(error) => ReconnectResult::Failed(error),
        };
        self.apply_reconnect_result(result);
    }

    /// Apply either immediate or asynchronously completed connection setup.
    fn apply_reconnect_result(&mut self, result: ReconnectResult) {
        match result {
            ReconnectResult::Pending(receiver) => self.pending_reconnect = Some(receiver),
            ReconnectResult::Connected(channels) => self.install_connection(channels),
            ReconnectResult::Failed(error) => {
                self.output
                    .append_lines(vec![StyledLine::new(&format!("Reconnect failed: {error}"))]);
                self.request_redraw();
            }
        }
    }

    fn apply_fresh_session_plan(&mut self, plan: FreshSessionPlan) {
        for reset in plan.resets() {
            match reset {
                FreshSessionReset::Session => {
                    self.session.reset();
                    self.request_redraw();
                }
                FreshSessionReset::Stats => {
                    self.stats = Stats::default();
                    self.request_redraw();
                }
                FreshSessionReset::SecondaryStatus => {
                    self.secondary_status = SecondaryStatus::default();
                    self.request_redraw();
                }
                FreshSessionReset::CombatAwareness => {
                    self.combat_awareness = CombatAwareness::default();
                    self.request_redraw();
                }
                FreshSessionReset::DamageCollector => self.damage_collector.reset_buffer(),
                FreshSessionReset::TelnetBuffer => self.telnet_buffer = TelnetBuffer::new(),
                FreshSessionReset::GuildSelection => {
                    self.selected_guilds.clear();
                    self.selected_guild_triggers.clear();
                    self.guild_selection = GuildSelection::default();
                    self.request_redraw();
                }
                FreshSessionReset::Automation => {
                    self.automation = Automation::new();
                    self.automation.set_flag("in_battle", false);
                }
                FreshSessionReset::UserConfigLoaded => self.user_config_loaded = false,
                FreshSessionReset::PlayerProfile => {
                    self.player_profile = PlayerRuntimeProfile::default();
                    self.request_redraw();
                }
                FreshSessionReset::GenericCommands => {
                    self.generic_commands = GenericCommands::default();
                }
                FreshSessionReset::Dialogs => self.reset_dialogs(),
            }
        }
    }

    fn install_connection(&mut self, channels: ConnectionChannels) {
        self.event_receiver = channels.event_receiver;
        self.command_sender = channels.command_sender;
        self.request_redraw();
    }

    fn apply_automation_actions(&mut self, actions: Vec<Action>) -> bool {
        let mut sent_command = false;
        for cmd in self.automation.apply_actions(actions) {
            sent_command |= self.send_command(cmd);
        }
        sent_command
    }

    fn apply_stats_effects(&mut self, effects: Vec<crate::stats::StatsEffect>) {
        if effects.is_empty() {
            return;
        }
        for effect in effects {
            self.stats.apply_effect(effect);
        }
        self.request_redraw();
    }

    fn apply_secondary_status_effects(
        &mut self,
        effects: Vec<crate::secondary_status::SecondaryStatusEffect>,
    ) {
        if effects.is_empty() {
            return;
        }
        for effect in effects {
            self.secondary_status.apply_effect(effect);
        }
        self.request_redraw();
    }

    fn apply_combat_awareness_effects(&mut self, effects: Vec<CombatAwarenessEffect>) -> bool {
        let mut sent_command = false;
        for effect in effects {
            match effect {
                CombatAwarenessEffect::RoundStarted => {
                    self.stats
                        .apply_effect(crate::stats::StatsEffect::StartCombatRound);
                    self.automation.set_flag("in_battle", true);
                }
                CombatAwarenessEffect::CombatEnded => {
                    self.stats
                        .apply_effect(crate::stats::StatsEffect::EndCombat);
                    self.automation.set_flag("in_battle", false);
                }
                CombatAwarenessEffect::SendProbe => {
                    sent_command |=
                        self.send_command(crate::combat_awareness::PROBE_COMMAND.to_string());
                }
                CombatAwarenessEffect::SendShortScore => {
                    sent_command |= self.send_command("@sc".to_string());
                }
            }
        }
        sent_command
    }

    fn apply_original_line_effects(
        &mut self,
        styled_line: &mut StyledLine,
        effects: triggers::OriginalLineEffects,
    ) {
        for edit in effects.edits {
            edit.apply_to(styled_line);
        }
        if effects.gag {
            styled_line.gag = true;
        }
    }

    fn apply_player_runtime_profile(
        &mut self,
        profile: PlayerRuntimeProfile,
        apply_selected_guilds: bool,
    ) {
        let guild_selection = profile.guild_selection.clone();
        self.player_profile = profile;
        if apply_selected_guilds {
            self.apply_guild_selection(guild_selection);
        } else {
            self.apply_player_profile_to_automation();
            self.request_redraw();
        }
        self.clamp_monk_rotation_vars();
        self.apply_player_profile_to_generic_commands();
    }

    fn apply_player_profile_to_automation(&mut self) {
        for (key, value) in &self.player_profile.automation_vars {
            self.automation.set_var(key, value.clone());
        }
        for (key, value) in &self.player_profile.automation_flags {
            self.automation.set_flag(key, *value);
        }
    }

    fn apply_player_profile_to_generic_commands(&mut self) {
        let config = &self.player_profile.generic_commands_config;
        self.generic_commands
            .apply_config(&config.enabled_groups, &config.disabled_commands);
    }

    fn player_profile_from_config(&mut self) -> Option<PlayerRuntimeProfile> {
        let manager = self.config_manager.as_mut()?;
        match manager.player_runtime_profile() {
            Ok(profile) => Some(profile),
            Err(e) => {
                error!("failed to normalize player config: {e}");
                std::process::exit(1);
            }
        }
    }

    fn refresh_player_profile_from_config(&mut self, apply_selected_guilds: bool) {
        if let Some(profile) = self.player_profile_from_config() {
            self.apply_player_runtime_profile(profile, apply_selected_guilds);
        }
    }

    fn apply_user_settings(&mut self, settings: UserSettings) {
        let Some(manager) = self.config_manager.as_mut() else {
            return;
        };
        if let Err(e) = manager.save_user_settings(&settings) {
            warn!("failed to save user settings: {e}");
            return;
        }
        self.refresh_player_profile_from_config(false);
    }

    fn apply_guild_selection(&mut self, selection: GuildSelection) {
        let nergal_newly_selected = selection.is_selected(GuildKey::Nergal)
            && !self.guild_selection.is_selected(GuildKey::Nergal);
        self.selected_guilds = selection.build_guilds();
        self.selected_guild_triggers = self
            .selected_guilds
            .iter()
            .flat_map(|guild| guild.triggers())
            .collect();
        self.guild_selection = selection.clone();
        self.secondary_status.sync_guild_selection(&selection);
        self.automation = Automation::new();
        for guild in &self.selected_guilds {
            guild.register_automation(&mut self.automation);
        }
        self.automation.set_flag("in_battle", false);
        self.apply_player_profile_to_automation();
        if self.session.is_logged_in()
            && nergal_newly_selected
            && !self.send_command("nergal sc".to_string())
        {
            warn!("failed to request Nergal score after selection");
        }
        self.request_redraw();
    }

    fn open_guilds_dialog(&mut self) {
        if !self.session.is_logged_in() {
            return;
        }
        if !self.user_config_loaded {
            self.load_user_config();
        }

        let defaults = &self.player_profile.guild_dialog_defaults;
        let primary_kw = if thematic_index_for_keyword(&defaults.primary_background).is_some() {
            defaults.primary_background.as_str()
        } else {
            DEFAULT_GUILD_PRIMARY_KEYWORD
        };

        let entries = catalog::playable_entries_list();
        let selected = entries
            .iter()
            .map(|entry| self.guild_selection.is_selected(entry.key))
            .collect();

        self.guild_dialog = Some(GuildDialog::new(
            entries,
            selected,
            primary_kw,
            defaults.tzarakk_mount.clone(),
            defaults.sabre_weapon.clone(),
            defaults.riftwalker_entity_labels.clone(),
        ));
        self.request_redraw();
    }

    fn open_settings_dialog(&mut self) {
        if !self.session.is_logged_in() {
            return;
        }
        if !self.user_config_loaded {
            self.load_user_config();
        }
        let Some(manager) = self.config_manager.as_mut() else {
            return;
        };
        let entries = match manager.user_settings_entries() {
            Ok(entries) => entries,
            Err(e) => {
                warn!("failed to load settings entries: {e}");
                return;
            }
        };
        self.settings_dialog = Some(SettingsDialog::new(entries));
        self.request_redraw();
    }

    fn handle_guild_dialog_event(&mut self, event: KeyEvent) {
        let Some(dialog) = self.guild_dialog.as_mut() else {
            return;
        };
        match event.code {
            KeyCode::Esc => {
                if dialog.is_browsing_backgrounds() {
                    self.guild_dialog = None;
                } else {
                    dialog.back_to_browse();
                }
                self.request_redraw();
            }
            KeyCode::Enter => {
                if dialog.is_browsing_backgrounds() {
                    dialog.open_drill_from_browse_cursor();
                    return;
                }
                let guild_selection = dialog.guild_selection();
                let mount_name = dialog.mount_name();
                let sabre_weapon = dialog.sabre_weapon();
                let riftwalker_entities = dialog.riftwalker_entity_labels();
                self.guild_dialog = None;
                self.request_redraw();
                self.apply_guild_selection(guild_selection.clone());
                self.save_selected_guilds_with_auxiliary(
                    guild_selection,
                    mount_name,
                    sabre_weapon,
                    riftwalker_entities,
                );
            }
            _ => {
                apply_guild_dialog_keystroke(dialog, event);
            }
        }
    }

    fn handle_settings_dialog_event(&mut self, event: KeyEvent) {
        let Some(dialog) = self.settings_dialog.as_mut() else {
            return;
        };
        match event.code {
            KeyCode::Up => dialog.move_cursor(-1),
            KeyCode::Down => dialog.move_cursor(1),
            KeyCode::Backspace => dialog.backspace(),
            KeyCode::Delete => dialog.backspace(),
            KeyCode::Char(c)
                if !event.modifiers.contains(KeyModifiers::CONTROL)
                    && !event.modifiers.contains(KeyModifiers::ALT) =>
            {
                dialog.insert_char(c);
            }
            KeyCode::Esc => {
                self.settings_dialog = None;
                self.request_redraw();
            }
            KeyCode::Enter => {
                let entries = dialog.entries();
                self.settings_dialog = None;
                self.request_redraw();
                self.apply_user_settings(UserSettings { entries });
            }
            _ => {}
        }
    }

    fn open_generic_commands_dialog(&mut self) {
        if !self.session.is_logged_in() {
            return;
        }
        if !self.user_config_loaded {
            self.load_user_config();
        }

        self.generic_commands_dialog = Some(GenericCommandsDialog::new(&self.generic_commands));
        self.request_redraw();
    }

    fn handle_generic_commands_dialog_event(&mut self, event: KeyEvent) {
        let Some(dialog) = self.generic_commands_dialog.as_mut() else {
            return;
        };
        match event.code {
            KeyCode::Up => dialog.move_cursor(-1),
            KeyCode::Down => dialog.move_cursor(1),
            KeyCode::Char(' ') => dialog.toggle_selected(),
            KeyCode::Esc => {
                self.generic_commands_dialog = None;
                self.request_redraw();
            }
            KeyCode::Enter => {
                let (enabled_groups, disabled_commands) = dialog.to_config();
                self.generic_commands_dialog = None;
                self.request_redraw();
                self.save_generic_commands(enabled_groups, disabled_commands);
            }
            _ => {}
        }
    }

    fn save_generic_commands(
        &mut self,
        enabled_groups: Vec<String>,
        disabled_commands: Vec<String>,
    ) {
        if !self.user_config_loaded {
            self.load_user_config();
        }
        let Some(manager) = self.config_manager.as_mut() else {
            return;
        };

        let config = GenericCommandsConfig {
            enabled_groups,
            disabled_commands,
        };

        if let Err(e) = manager.save_generic_commands(&config) {
            warn!("failed to save generic commands config: {e}");
        }
        self.refresh_player_profile_from_config(false);
    }

    fn open_triggers_dialog(&mut self) {
        if !self.session.is_logged_in() {
            return;
        }
        if !self.user_config_loaded {
            self.load_user_config();
        }

        self.triggers_dialog = Some(TriggersDialog::new(&self.player_profile.trigger_config));
        self.request_redraw();
    }

    fn handle_triggers_dialog_event(&mut self, event: KeyEvent) {
        let Some(dialog) = self.triggers_dialog.as_mut() else {
            return;
        };
        match event.code {
            KeyCode::Up => dialog.move_cursor(-1),
            KeyCode::Down => dialog.move_cursor(1),
            KeyCode::Char(' ') => dialog.toggle_selected(),
            KeyCode::Esc => {
                self.triggers_dialog = None;
                self.request_redraw();
            }
            KeyCode::Enter => {
                if dialog.draft_equals_saved() {
                    self.triggers_dialog = None;
                    self.request_redraw();
                    return;
                }
                let draft = dialog.draft().clone();
                match self.save_trigger_config(draft) {
                    Ok(saved) => {
                        if let Some(dialog) = self.triggers_dialog.as_mut() {
                            dialog.commit_saved(saved.clone());
                        }
                        self.player_profile.trigger_config = saved;
                        self.triggers_dialog = None;
                        self.request_redraw();
                    }
                    Err(message) => {
                        if let Some(dialog) = self.triggers_dialog.as_mut() {
                            dialog.set_footer_error(message);
                        }
                    }
                }
            }
            _ => {}
        }
    }

    fn save_trigger_config(
        &mut self,
        config: triggers::TriggerConfig,
    ) -> Result<triggers::TriggerConfig, &'static str> {
        if !self.user_config_loaded {
            self.load_user_config();
        }
        let Some(manager) = self.config_manager.as_mut() else {
            return Err(SAVE_ERROR_CONFIG_UNAVAILABLE);
        };

        manager
            .save_trigger_config(&config)
            .map_err(|_| SAVE_ERROR_PERSIST_FAILED)?;
        Ok(config)
    }

    fn open_monk_dialog(&mut self) {
        if !self.session.is_logged_in() {
            return;
        }
        if !self.user_config_loaded {
            self.load_user_config();
        }
        if !self.guild_selection.is_selected(GuildKey::Monk) {
            self.output
                .append_lines(vec![StyledLine::new("Enable monk in /guilds first.")]);
            return;
        }

        self.monk_dialog = Some(MonkDialog::new(&self.player_profile.monk_skills_config));
        self.request_redraw();
    }

    fn handle_monk_dialog_event(&mut self, event: KeyEvent) {
        let Some(dialog) = self.monk_dialog.as_mut() else {
            return;
        };
        match event.code {
            KeyCode::Up => dialog.move_cursor(-1),
            KeyCode::Down => dialog.move_cursor(1),
            KeyCode::Char(' ') => dialog.toggle_selected(),
            KeyCode::Esc => {
                self.monk_dialog = None;
                self.request_redraw();
            }
            KeyCode::Enter => {
                if dialog.draft_equals_saved() {
                    self.monk_dialog = None;
                    self.request_redraw();
                    return;
                }
                let draft = dialog.draft().clone();
                match self.save_monk_skills_config(draft) {
                    Ok(saved) => {
                        if let Some(dialog) = self.monk_dialog.as_mut() {
                            dialog.commit_saved(saved.clone());
                        }
                        self.player_profile.monk_skills_config = saved;
                        self.clamp_monk_rotation_vars();
                        self.monk_dialog = None;
                        self.request_redraw();
                    }
                    Err(message) => {
                        if let Some(dialog) = self.monk_dialog.as_mut() {
                            dialog.set_footer_error(message);
                        }
                    }
                }
            }
            _ => {}
        }
    }

    fn save_monk_skills_config(
        &mut self,
        config: crate::guilds::MonkSkillsConfig,
    ) -> Result<crate::guilds::MonkSkillsConfig, &'static str> {
        if !self.user_config_loaded {
            self.load_user_config();
        }
        let Some(manager) = self.config_manager.as_mut() else {
            return Err(SAVE_ERROR_CONFIG_UNAVAILABLE);
        };

        manager
            .save_monk_skills_config(&config)
            .map_err(|_| SAVE_ERROR_PERSIST_FAILED)?;
        Ok(config)
    }

    fn clamp_monk_rotation_vars(&mut self) {
        let config = self.player_profile.monk_skills_config.clone();
        let vars = self.automation.vars().clone();
        for (key, value) in config.clamp_rotation_vars(&vars) {
            self.automation.set_var(&key, value);
        }
    }

    fn save_selected_guilds_with_auxiliary(
        &mut self,
        guild_selection: GuildSelection,
        mount_name: String,
        sabre_weapon: String,
        riftwalker_entity_labels: [String; 4],
    ) {
        if !self.user_config_loaded {
            self.load_user_config();
        }
        let Some(manager) = self.config_manager.as_mut() else {
            return;
        };

        let keys = guild_selection.persisted_keys();
        if let Err(e) =
            manager.save_user_guilds(&keys, guild_selection.primary_background_keyword())
        {
            warn!("failed to save user guilds: {e}");
        }

        if let Err(e) = manager.save_user_setting(player_profile::TZARAKK_MOUNT_KEY, &mount_name) {
            warn!("failed to save tzarakk mount name: {e}");
        }

        if let Err(e) = manager.save_user_setting(player_profile::SABRE_WEAPON_KEY, &sabre_weapon) {
            warn!("failed to save sabre_weapon: {e}");
        }

        for (label_key, raw) in player_profile::RIFTWALKER_ENTITY_LABEL_KEYS
            .iter()
            .zip(riftwalker_entity_labels.iter())
        {
            if let Err(err) = manager.save_user_setting(label_key, raw) {
                warn!("failed to save {label_key}: {err}");
            }
        }

        self.refresh_player_profile_from_config(true);
    }

    fn send_command(&mut self, command: String) -> bool {
        if self.pending_reconnect.is_some() {
            return false;
        }
        match self.command_sender.send(command) {
            Ok(()) => true,
            Err(e) => {
                error!("failed to send data: {e}");
                false
            }
        }
    }

    fn toggle_raw_logs(&mut self) {
        let Some(logger) = self.raw_logger.as_mut() else {
            self.output.append_lines(vec![StyledLine::new(
                "Raw logging unavailable: HOME is not set.",
            )]);
            self.request_redraw();
            return;
        };

        if logger.is_enabled() {
            logger.disable();
            self.output
                .append_lines(vec![StyledLine::new("Raw logging disabled.")]);
            self.request_redraw();
            return;
        }

        match logger.enable(self.session.login_name()) {
            Ok(path) => {
                self.output.append_lines(vec![StyledLine::new(&format!(
                    "Raw logging enabled: {}",
                    path.display()
                ))]);
                self.request_redraw();
            }
            Err(e) => {
                self.output
                    .append_lines(vec![StyledLine::new(&format!("Raw logging failed: {e}"))]);
                self.request_redraw();
            }
        }
    }

    fn load_user_config(&mut self) {
        if self.user_config_loaded {
            return;
        }
        self.user_config_loaded = true;
        let Some(player_name) = self.session.login_name() else {
            warn!("logged in without a known player name; skipping user config");
            return;
        };
        let Some(manager) = self.config_manager.as_mut() else {
            return;
        };
        if let Err(e) = manager.load_user(player_name) {
            warn!("failed to load user config for {player_name}: {e}");
            return;
        }

        self.refresh_player_profile_from_config(true);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::fake_connection_coordinator::{FakeConnectionCoordinator, connection_channels};
    use crate::automation::Waiter;
    use crate::guilds::catalog::GuildKey;
    use crate::stats::StatsEffect;
    use ratatui::Terminal;
    use ratatui::backend::{Backend, TestBackend};
    use regex::Regex;
    use std::sync::mpsc;

    fn test_app() -> (BatApp, tokio::sync::mpsc::UnboundedReceiver<String>) {
        let (app, command_receiver, _event_sender) =
            test_app_with_coordinator(Box::new(FakeConnectionCoordinator::default()));
        (app, command_receiver)
    }

    /// Measure real output preparation and drawing against synthetic history, without I/O.
    /// Run with `cargo test --release benchmark_output_history -- --nocapture --test-threads=1`.
    #[test]
    fn benchmark_output_history() {
        use std::hint::black_box;
        use std::time::Instant;

        fn median_ms(mut samples: Vec<f64>) -> f64 {
            samples.sort_by(f64::total_cmp);
            samples[samples.len() / 2]
        }

        const WIDTH: u16 = 80;
        const HEIGHT: u16 = 24;
        const SAMPLES: usize = 5;
        const TEXT: &str =
            "\x1b[32mA goblin hits you hard.\x1b[0m You brace yourself for the next attack.";
        let line = StyledLine::new(TEXT);
        let rows_per_line = line.to_wrapped_lines(WIDTH).len();
        println!(
            "history,cache_hit_ms,append_cache_update_ms,viewport_prepare_ms,cached_draw_ms,append_draw_ms,append_cache_update_max_ms"
        );
        for history in [100, 1_000, 10_000] {
            let (mut app, _commands) = test_app();
            app.output.append_lines(vec![line.clone(); history]);
            let mut terminal = Terminal::new(TestBackend::new(WIDTH, HEIGHT)).unwrap();
            terminal.draw(|frame| app.draw(frame)).unwrap();
            let mut cache_hits = Vec::new();
            let mut cache_updates = Vec::new();
            let mut preparations = Vec::new();
            let mut cached_draws = Vec::new();
            let mut append_draws = Vec::new();
            for sample in 0..SAMPLES {
                let start = Instant::now();
                black_box(app.output.wrapped_lines(WIDTH));
                cache_hits.push(start.elapsed().as_secs_f64() * 1_000.0);

                app.output.append_lines(vec![line.clone()]);
                let start = Instant::now();
                let wrapped = app.output.wrapped_lines(WIDTH);
                cache_updates.push(start.elapsed().as_secs_f64() * 1_000.0);
                assert_eq!(wrapped.len(), (history + sample * 2 + 1) * rows_per_line);

                let start = Instant::now();
                let output_area =
                    Renderer::layout(ratatui::layout::Rect::new(0, 0, WIDTH, HEIGHT), 0, 0)[0];
                let view_lines = black_box(app.prepare_output(output_area));
                let paragraph = ratatui::widgets::Paragraph::new(ratatui::text::Text::from(
                    black_box(&view_lines).clone(),
                ));
                drop(black_box(paragraph));
                drop(black_box(view_lines));
                preparations.push(start.elapsed().as_secs_f64() * 1_000.0);

                let start = Instant::now();
                terminal.draw(|frame| app.draw(frame)).unwrap();
                cached_draws.push(start.elapsed().as_secs_f64() * 1_000.0);

                let start = Instant::now();
                app.process_input_lines(vec![TEXT.to_string()]);
                terminal.draw(|frame| app.draw(frame)).unwrap();
                append_draws.push(start.elapsed().as_secs_f64() * 1_000.0);
                assert_eq!(
                    app.output.wrapped_lines(WIDTH).len(),
                    (history + (sample + 1) * 2) * rows_per_line
                );
                assert_eq!(terminal.backend().buffer().area.width, WIDTH);
                assert_eq!(terminal.backend().buffer().area.height, HEIGHT);
            }
            let max_cache_update = cache_updates.iter().copied().fold(0.0, f64::max);
            println!(
                "{history},{:.6},{:.6},{:.3},{:.3},{:.3},{:.6}",
                median_ms(cache_hits),
                median_ms(cache_updates),
                median_ms(preparations),
                median_ms(cached_draws),
                median_ms(append_draws),
                max_cache_update,
            );
        }

        // Separate long-run extension outliers from the five-sample steady-state medians.
        let mut output = OutputBuffer::new();
        output.append_lines(vec![line.clone(); 10_000]);
        black_box(output.wrapped_lines(WIDTH));
        let mut extensions = Vec::new();
        for _ in 0..10_000 {
            output.append_lines(vec![line.clone()]);
            let start = Instant::now();
            black_box(output.wrapped_lines(WIDTH));
            extensions.push(start.elapsed().as_secs_f64() * 1_000.0);
        }
        assert_eq!(output.wrapped_lines(WIDTH).len(), 20_000 * rows_per_line);
        let (slowest_index, slowest_ms) = extensions
            .iter()
            .enumerate()
            .max_by(|(_, a), (_, b)| a.total_cmp(b))
            .unwrap();
        println!(
            "extension_probe: initial=10000,appends=10000,first_half_median_ms={:.6},second_half_median_ms={:.6},max_ms={:.6},max_at_append={}",
            median_ms(extensions[..5_000].to_vec()),
            median_ms(extensions[5_000..].to_vec()),
            slowest_ms,
            slowest_index + 1,
        );
    }

    fn log_in(app: &mut BatApp) {
        app.session.set_login_name("tester".to_string());
        app.session
            .update_login_state("Hp:1/2 Sp:3/4 Ep:5/6 Exp:7 >");
    }

    fn drain_commands(
        command_receiver: &mut tokio::sync::mpsc::UnboundedReceiver<String>,
    ) -> Vec<String> {
        let mut commands = Vec::new();
        while let Ok(command) = command_receiver.try_recv() {
            commands.push(command);
        }
        commands
    }

    fn test_app_with_coordinator(
        connection_coordinator: Box<dyn ConnectionCoordinator>,
    ) -> (
        BatApp,
        tokio::sync::mpsc::UnboundedReceiver<String>,
        mpsc::Sender<AppEvent>,
    ) {
        let (channels, command_receiver, event_sender) = connection_channels();
        let app = BatApp {
            output: OutputBuffer::new(),
            input: InputState::new(),
            session: SessionState::new(),
            stats: Default::default(),
            secondary_status: SecondaryStatus::default(),
            combat_awareness: CombatAwareness::default(),
            damage_collector: DamageCollector::inert(),
            event_receiver: channels.event_receiver,
            command_sender: channels.command_sender,
            connection_coordinator,
            session_lifecycle: SessionLifecycle::new(),
            pending_reconnect: None,
            telnet_buffer: TelnetBuffer::new(),
            selected_guilds: Vec::new(),
            selected_guild_triggers: Vec::new(),
            guild_selection: GuildSelection::default(),
            should_quit: false,
            pending_terminal_clear: false,
            redraw_needed: false,
            automation: Automation::new(),
            config_manager: None,
            user_config_loaded: true,
            player_profile: PlayerRuntimeProfile::default(),
            guild_dialog: None,
            generic_commands: GenericCommands::default(),
            generic_commands_dialog: None,
            triggers_dialog: None,
            monk_dialog: None,
            settings_dialog: None,
            player_logger: None,
            raw_logger: None,
            scrollback: Scrollback::new(),
        };
        (app, command_receiver, event_sender)
    }

    #[test]
    fn nergal_score_is_sent_once_per_login() {
        for login_line in [
            "Hp:1/2 Sp:3/4 Ep:5/6 Exp:7 >",
            "H:1/2 [0] S:3/4 [0] E:5/6 [0] $:0 [0] exp:7 [0]",
        ] {
            for selected in [false, true] {
                let (mut app, mut receiver) = test_app();
                app.session.set_login_name("tester".to_string());
                if selected {
                    app.apply_guild_selection(GuildSelection::from_playable_keys(
                        [GuildKey::Nergal],
                        Some("evil_religious"),
                    ));
                }
                app.process_input_lines(vec![
                    "Password:".into(),
                    "You entered a wrong password!".into(),
                    "Random text".into(),
                ]);
                app.session.set_login_name("tester".to_string());
                assert!(drain_commands(&mut receiver).is_empty());
                app.process_input_lines(vec![login_line.into(), login_line.into()]);
                let expected = if selected { vec!["nergal sc"] } else { vec![] };
                assert_eq!(drain_commands(&mut receiver), expected);
                assert_eq!(
                    app.stats
                        .render_inline(&app.guild_selection)
                        .spans
                        .iter()
                        .any(|span| span.content == "d"),
                    selected
                );
                app.process_input_lines(vec!["Please enter your choice or name:".into()]);
                app.session.set_login_name("tester".to_string());
                app.process_input_lines(vec![login_line.into()]);
                assert_eq!(drain_commands(&mut receiver), expected);
            }
        }
    }

    #[test]
    fn nergal_score_profile_load_and_reconnect_do_not_duplicate_sends() {
        let base_dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("target")
            .join(format!("nergal-login-test-{}", std::process::id()));
        let mut manager = ConfigManager::with_test_base_dir(base_dir.clone());
        manager.load_user("tester").unwrap();
        manager
            .save_user_guilds(&["nergal".to_string()], "evil_religious")
            .unwrap();
        let (channels, mut new_receiver, _events) = connection_channels();
        let (coordinator, _calls, _results) =
            FakeConnectionCoordinator::new(vec![ReconnectResult::Connected(channels)]);
        let (mut app, mut receiver, _events) = test_app_with_coordinator(Box::new(coordinator));
        app.config_manager = Some(manager);
        app.user_config_loaded = false;
        app.session.set_login_name("tester".to_string());
        app.process_input_lines(vec!["Hp:1/2 Sp:3/4 Ep:5/6 Exp:7 >".into()]);
        assert!(app.guild_selection.is_selected(GuildKey::Nergal));
        assert_eq!(drain_commands(&mut receiver), vec!["nergal sc"]);
        app.apply_command_effects(vec![command::CommandEffect::Reconnect]);
        assert!(!app.guild_selection.is_selected(GuildKey::Nergal));
        assert!(drain_commands(&mut new_receiver).is_empty());
        app.session.set_login_name("tester".to_string());
        app.process_input_lines(vec![
            "Hp:1/2 Sp:3/4 Ep:5/6 Exp:7 >".into(),
            "Hp:1/2 Sp:3/4 Ep:5/6 Exp:7 >".into(),
        ]);
        assert_eq!(drain_commands(&mut new_receiver), vec!["nergal sc"]);
        app.apply_fresh_session_plan(FreshSessionPlan::new(2));
        // A different player's empty profile must replace the prior guild selection.
        app.session.set_login_name("other".to_string());
        app.process_input_lines(vec!["Hp:1/2 Sp:3/4 Ep:5/6 Exp:7 >".into()]);
        assert!(!app.guild_selection.is_selected(GuildKey::Nergal));
        assert!(drain_commands(&mut new_receiver).is_empty());
        std::fs::remove_dir_all(base_dir).unwrap();
    }

    #[test]
    fn recovery_skills_share_readiness() {
        let (mut app, _receiver) = test_app();
        log_in(&mut app);
        app.stats.set_recovery_bracket_defaults_for_login();
        let selection = GuildSelection::from_playable_keys(
            [GuildKey::Nergal, GuildKey::Tzarakk],
            Some("evil_religious"),
        );
        app.apply_guild_selection(selection.clone());
        let bracket = |app: &BatApp| -> String {
            app.stats
                .render_inline(&app.guild_selection)
                .spans
                .iter()
                .map(|span| span.content.as_ref())
                .collect()
        };
        let harmony = "You feel in harmony with yourself, the universe and life in general.";
        for start in [
            "You sit down and start meditating.",
            "Dark mist floods the area around you as twisted, rotting roots spew forth from it, enveloping you in a cocoon.",
        ] {
            app.process_input_lines(vec![format!("  {harmony}\r")]);
            assert!(bracket(&app).ends_with("  [cmd]"));
            app.process_input_lines(vec![format!("  {start}\r")]);
            assert!(bracket(&app).ends_with("  [c]"), "{start}");
            app.apply_guild_selection(GuildSelection::default());
            app.apply_guild_selection(selection.clone());
            assert!(bracket(&app).ends_with("  [c]"));
            app.process_input_lines(vec![harmony.into()]);
            assert!(bracket(&app).ends_with("  [cmd]"));
        }
    }

    #[test]
    fn dreary_hibernation_readiness_tracks_messages_and_selection_lifecycle() {
        let (mut app, mut receiver) = test_app();
        log_in(&mut app);
        app.stats.set_recovery_bracket_defaults_for_login();
        let selection = GuildSelection::from_playable_keys(
            [GuildKey::Nergal, GuildKey::Tzarakk],
            Some("evil_religious"),
        );
        let bracket = |app: &BatApp| -> String {
            app.stats
                .render_inline(&app.guild_selection)
                .spans
                .iter()
                .map(|span| span.content.as_ref())
                .collect()
        };
        let start = "Dark mist floods the area around you as twisted, rotting roots spew forth from it, enveloping you in a cocoon.";
        let harmony = "You feel in harmony with yourself, the universe and life in general.";
        assert!(bracket(&app).ends_with("  [c]"));
        app.process_input_lines(vec![harmony.into()]);
        assert!(bracket(&app).ends_with("  [c]"));
        app.apply_guild_selection(selection.clone());
        drain_commands(&mut receiver);
        assert!(bracket(&app).ends_with("  [cmd]"));
        app.process_input_lines(vec![
            start.into(),
            "You sit down and start meditating.".into(),
        ]);
        assert!(bracket(&app).ends_with("  [c]"));
        app.apply_guild_selection(selection.clone());
        assert!(bracket(&app).ends_with("  [c]"));
        app.process_input_lines(vec![harmony.into()]);
        assert!(bracket(&app).ends_with("  [cmd]"));
        let output = app.output.plain_lines();
        assert!(output.contains(&start));
        assert!(output.contains(&harmony));
        assert!(drain_commands(&mut receiver).is_empty());
        app.apply_guild_selection(GuildSelection::default());
        assert!(bracket(&app).ends_with("  [c]"));
        assert!(
            app.stats
                .render_inline(&selection)
                .spans
                .iter()
                .any(|span| span.content == "d")
        );
        app.process_input_lines(vec![start.into()]);
        app.apply_guild_selection(selection.clone());
        assert!(bracket(&app).ends_with("  [cmd]"));
        app.apply_fresh_session_plan(FreshSessionPlan::new(1));
        assert!(
            app.stats
                .render_inline(&selection)
                .spans
                .iter()
                .all(|span| span.content != "d")
        );
    }

    #[test]
    fn shared_recovery_readiness_respects_message_trigger_switches() {
        let start = "Dark mist floods the area around you as twisted, rotting roots spew forth from it, enveloping you in a cocoon.";
        let harmony = "You feel in harmony with yourself, the universe and life in general.";
        for guild_triggers in [false, true] {
            for core_triggers in [false, true] {
                let (mut app, _receiver) = test_app();
                log_in(&mut app);
                app.apply_guild_selection(GuildSelection::from_playable_keys(
                    [GuildKey::Nergal, GuildKey::Tzarakk],
                    Some("evil_religious"),
                ));
                app.stats
                    .apply_effect(StatsEffect::SetRecoveryBracketDrearyHibernation(false));
                app.stats
                    .apply_effect(StatsEffect::SetRecoveryBracketMeditation(false));
                app.player_profile.trigger_config.guild_triggers = guild_triggers;
                app.player_profile.trigger_config.core_triggers = core_triggers;
                app.process_input_lines(vec![harmony.into()]);
                let rendered = app.stats.render_inline(&app.guild_selection);
                assert_eq!(
                    rendered.spans.iter().any(|span| span.content == "d"),
                    guild_triggers || core_triggers
                );
                assert_eq!(
                    rendered.spans.iter().any(|span| span.content == "m"),
                    guild_triggers || core_triggers
                );
                for (message, enabled) in [
                    (start, guild_triggers),
                    ("You sit down and start meditating.", core_triggers),
                ] {
                    app.stats
                        .apply_effect(StatsEffect::SetRecoveryBracketDrearyHibernation(true));
                    app.process_input_lines(vec![message.into()]);
                    let rendered = app.stats.render_inline(&app.guild_selection);
                    for marker in ["m", "d"] {
                        assert_eq!(
                            rendered.spans.iter().any(|span| span.content == marker),
                            !enabled,
                            "{message}: {marker}, guild={guild_triggers}, core={core_triggers}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn meditation_selection_changes_preserve_readiness() {
        let (mut app, _receiver) = test_app();
        log_in(&mut app);
        app.stats.set_recovery_bracket_defaults_for_login();
        let curate = GuildSelection::from_playable_keys([GuildKey::Curate], None);
        let tzarakk = GuildSelection::from_playable_keys([GuildKey::Tzarakk], None);
        let visible = |app: &BatApp| {
            app.stats
                .render_inline(&app.guild_selection)
                .spans
                .iter()
                .any(|span| span.content == "m")
        };
        assert!(!visible(&app));
        app.apply_guild_selection(curate.clone());
        assert!(visible(&app));
        app.process_input_lines(vec!["You sit down and start meditating.".into()]);
        assert!(!visible(&app));
        app.apply_guild_selection(GuildSelection::default());
        app.apply_guild_selection(tzarakk);
        assert!(!visible(&app));
        app.process_input_lines(vec![
            "You feel in harmony with yourself, the universe and life in general.".into(),
        ]);
        assert!(visible(&app));
        app.apply_guild_selection(GuildSelection::default());
        assert!(!visible(&app));
        app.apply_guild_selection(curate);
        assert!(visible(&app));
        app.apply_fresh_session_plan(FreshSessionPlan::new(1));
        assert!(!visible(&app));
    }

    #[test]
    fn nergal_score_is_sent_only_when_newly_selected_while_logged_in() {
        let (mut app, mut receiver) = test_app();
        log_in(&mut app);
        let selection =
            GuildSelection::from_playable_keys([GuildKey::Nergal], Some("evil_religious"));
        app.apply_guild_selection(selection.clone());
        assert_eq!(drain_commands(&mut receiver), vec!["nergal sc"]);
        app.apply_guild_selection(selection.clone());
        assert!(drain_commands(&mut receiver).is_empty());
        app.apply_guild_selection(GuildSelection::default());
        assert!(drain_commands(&mut receiver).is_empty());
        app.apply_guild_selection(selection);
        assert_eq!(drain_commands(&mut receiver), vec!["nergal sc"]);
    }

    #[test]
    fn fresh_session_reset_damage_collector_clears_buffer() {
        let (mut app, _command_receiver) = test_app();
        log_in(&mut app);
        app.damage_collector
            .handle_line("Holy man bitchslaps you.", "tester");
        app.damage_collector
            .handle_line("Holy man misses.", "tester");
        assert_eq!(app.damage_collector.buffer_len(), 1);
        assert_eq!(app.damage_collector.context_window_len(), 2);
        app.apply_fresh_session_plan(FreshSessionPlan::new(1));
        assert_eq!(app.damage_collector.buffer_len(), 0);
        assert_eq!(app.damage_collector.context_window_len(), 0);
    }

    #[test]
    fn logout_transition_clears_damage_collector_buffer() {
        let (mut app, _command_receiver) = test_app();
        log_in(&mut app);
        app.damage_collector
            .handle_line("Holy man bitchslaps you.", "tester");
        assert_eq!(app.damage_collector.buffer_len(), 1);
        assert_eq!(app.damage_collector.context_window_len(), 1);
        app.process_input_lines(vec!["Please enter your choice or name:".to_string()]);
        assert_eq!(app.damage_collector.buffer_len(), 0);
        assert_eq!(app.damage_collector.context_window_len(), 0);
    }

    #[test]
    fn combat_round_starts_correlated_probe_before_short_score() {
        let (mut app, mut command_receiver) = test_app();
        log_in(&mut app);

        app.process_input_lines(vec!["*** Round 1 ***".to_string()]);

        assert_eq!(
            drain_commands(&mut command_receiver),
            vec!["@sc", "#scan all"]
        );
        assert_eq!(
            app.stats.start_combat_round_invocations(),
            1,
            "round header lifecycle fan-out must apply StartCombatRound once per line"
        );
        assert!(app.combat_awareness.is_active());
        assert!(app.automation.flag_is_set("in_battle"));
    }

    #[test]
    fn correlated_scan_rows_are_gagged_and_kept_out_of_automation() {
        let (mut app, mut command_receiver) = test_app();
        log_in(&mut app);
        app.automation.add_waiter(Waiter {
            pattern: Regex::new("Guard").unwrap(),
            actions: vec![Action::Send("waiter fired".to_string())],
            consume: true,
        });
        app.process_input_lines(vec!["*** Round 1 ***".to_string()]);
        drain_commands(&mut command_receiver);

        app.process_input_lines(vec![
            "scan all".to_string(),
            "Guard is noticeably hurt (50%).".to_string(),
            "The rain falls.".to_string(),
        ]);

        assert_eq!(drain_commands(&mut command_receiver), Vec::<String>::new());
        assert_eq!(
            app.output.plain_lines(),
            vec!["*** Round 1 ***", "The rain falls."]
        );
        assert_eq!(app.combat_awareness.snapshot().len(), 1);
    }

    #[test]
    fn nergal_resource_status_line_is_gagged_and_updates_secondary_status() {
        let (mut app, _command_receiver) = test_app();
        log_in(&mut app);
        app.apply_guild_selection(GuildSelection::from_playable_keys(
            [GuildKey::Nergal],
            Some("evil_religious"),
        ));

        app.process_input_lines(vec![
            "::..:. [Vitae: 22/1000  Potentia: 752/1000, Evolution points: 0]".to_string(),
        ]);

        let rendered_status: String = app
            .secondary_status
            .render_nergal_status_lines(200)
            .into_iter()
            .flat_map(|line| line.spans.into_iter())
            .map(|span| span.content.to_string())
            .collect();
        assert!(app.output.plain_lines().is_empty());
        assert_eq!(
            rendered_status,
            "Vitae: 22/1000 Potentia: 752/1000, Evolution points: 0"
        );
    }

    #[test]
    fn nergal_resource_status_line_is_not_gagged_without_selected_nergal_guild() {
        let (mut app, _command_receiver) = test_app();
        log_in(&mut app);
        let line = "::..:. [Vitae: 22/1000  Potentia: 752/1000, Evolution points: 0]";

        app.process_input_lines(vec![line.to_string()]);

        let rendered_status: String = app
            .secondary_status
            .render_nergal_status_lines(200)
            .into_iter()
            .flat_map(|line| line.spans.into_iter())
            .map(|span| span.content.to_string())
            .collect();
        assert_eq!(app.output.plain_lines(), vec![line]);
        assert!(rendered_status.is_empty());
        assert!(!app.secondary_status.has_nergal_resource_status());
    }

    #[test]
    fn guild_trigger_cache_refreshes_on_guild_selection_change() {
        let (mut app, _command_receiver) = test_app();
        log_in(&mut app);

        app.apply_guild_selection(GuildSelection::from_playable_keys(
            [GuildKey::Animist],
            Some("nature"),
        ));
        app.process_input_lines(vec![
            "Your soul companion: exc (88%) guarding you".to_string(),
        ]);
        assert!(app.secondary_status.has_soul_companion_status());

        app.apply_guild_selection(GuildSelection::from_playable_keys(
            [GuildKey::Monk],
            Some("evil_religious"),
        ));
        app.secondary_status = SecondaryStatus::default();
        app.process_input_lines(vec![
            "Your soul companion: exc (88%) guarding you".to_string(),
        ]);
        assert!(!app.secondary_status.has_soul_companion_status());
    }

    #[test]
    fn prompt_and_short_score_updates_preserve_secondary_status() {
        let (mut app, _command_receiver) = test_app();
        log_in(&mut app);
        app.apply_guild_selection(GuildSelection::from_playable_keys(
            [GuildKey::Animist],
            Some("nature"),
        ));

        app.process_input_lines(vec![
            "Your soul companion: exc (88%) guarding you".to_string(),
        ]);
        assert!(app.secondary_status.has_soul_companion_status());

        app.process_input_lines(vec!["Hp:1/2 Sp:3/4 Ep:5/6 Exp:7 >".to_string()]);
        assert!(app.secondary_status.has_soul_companion_status());

        app.process_input_lines(vec![
            "H:571/802 [+20] S:635/635 [] E:311/311 [] $:2786 [] exp:21657 []".to_string(),
        ]);
        assert!(app.secondary_status.has_soul_companion_status());
    }

    #[test]
    fn deselecting_animist_clears_soul_companion_status() {
        let (mut app, _command_receiver) = test_app();
        log_in(&mut app);
        app.apply_guild_selection(GuildSelection::from_playable_keys(
            [GuildKey::Animist],
            Some("nature"),
        ));
        app.process_input_lines(vec![
            "Your soul companion: exc (88%) guarding you".to_string(),
        ]);
        assert!(app.secondary_status.has_soul_companion_status());

        app.apply_guild_selection(GuildSelection::from_playable_keys(
            [GuildKey::Nergal],
            Some("evil_religious"),
        ));

        assert!(!app.secondary_status.has_soul_companion_status());
        assert!(
            app.secondary_status
                .render_lines(200, &app.guild_selection)
                .is_empty()
        );
    }

    #[test]
    fn deselecting_nergal_clears_resource_status_and_minions() {
        use crate::secondary_status::NergalMinion;

        let (mut app, _command_receiver) = test_app();
        log_in(&mut app);
        app.apply_guild_selection(GuildSelection::from_playable_keys(
            [GuildKey::Nergal],
            Some("evil_religious"),
        ));

        app.process_input_lines(vec![
            "::..:. [Vitae: 22/1000  Potentia: 752/1000, Evolution points: 0]".to_string(),
        ]);
        app.secondary_status.upsert_nergal_minion(NergalMinion {
            name: "Weeping pixie".into(),
            hp: 364,
            max_hp: 425,
            sp: 447,
            max_sp: 467,
            ep: 138,
            max_ep: 155,
        });
        assert!(app.secondary_status.has_nergal_resource_status());
        assert!(app.secondary_status.has_nergal_minions());

        app.apply_guild_selection(GuildSelection::from_playable_keys(
            [GuildKey::Animist],
            Some("nature"),
        ));

        assert!(!app.secondary_status.has_nergal_resource_status());
        assert!(!app.secondary_status.has_nergal_minions());
        assert!(
            app.secondary_status
                .render_nergal_status_lines(200)
                .is_empty()
        );
        assert!(
            app.secondary_status
                .render_nergal_minion_lines(200)
                .is_empty()
        );
    }

    #[test]
    fn nergal_unsummon_clears_minion_status_with_selected_nergal_guild() {
        use crate::secondary_status::NergalMinion;

        let (mut app, _command_receiver) = test_app();
        log_in(&mut app);
        app.apply_guild_selection(GuildSelection::from_playable_keys(
            [GuildKey::Nergal],
            Some("evil_religious"),
        ));
        app.secondary_status.upsert_nergal_minion(NergalMinion {
            name: "Weeping pixie".into(),
            hp: 364,
            max_hp: 425,
            sp: 447,
            max_sp: 467,
            ep: 138,
            max_ep: 155,
        });
        assert!(
            !app.secondary_status
                .render_nergal_minion_lines(200)
                .is_empty()
        );

        app.process_input_lines(vec![
            "More thoughts infiltrate your mind. As you are evaluating your minions, one of them seems sub optimal for the servitude of the lord Nergal. You 'release' the host from the parasites influence. The host jerks violently couple of times as if regaining its free will but without the parasite the host is too weak to survive and collapses.".to_string(),
        ]);

        assert!(!app.secondary_status.has_nergal_minions());
        assert!(
            app.secondary_status
                .render_nergal_minion_lines(200)
                .is_empty()
        );
    }

    #[test]
    fn scan_capture_completes_when_next_round_header_arrives() {
        let (mut app, mut command_receiver) = test_app();
        log_in(&mut app);

        app.process_input_lines(vec![
            "********************** Round 1 **********************".to_string(),
            "Guard misses.".to_string(),
            "scan all".to_string(),
            "Guard is slightly hurt (70%).".to_string(),
            "********************** Round 2 **********************".to_string(),
        ]);
        assert_eq!(
            drain_commands(&mut command_receiver),
            vec!["@sc", "#scan all", "@sc", "#scan all"]
        );

        let rendered_scan: String = crate::ui::render_combat_status_lines(
            app.combat_awareness.is_active(),
            app.combat_awareness.snapshot(),
            120,
        )
        .into_iter()
        .flat_map(|line| line.spans.into_iter())
        .map(|span| span.content.to_string())
        .collect();
        assert_eq!(
            rendered_scan, "Guard is slightly hurt (70%).",
            "scan row should remain visible in the combat panel after the next round header"
        );
        assert_eq!(
            app.output.plain_lines(),
            vec![
                "********************** Round 1 **********************",
                "Guard misses.",
                "********************** Round 2 **********************"
            ]
        );
    }

    #[test]
    fn gagged_prompt_before_scan_echo_does_not_cancel_probe() {
        let (mut app, mut command_receiver) = test_app();
        log_in(&mut app);

        app.process_input_lines(vec![
            "********************** Round 1 **********************".to_string(),
            "Hp:1/2 Sp:3/4 Ep:5/6 Exp:7 >".to_string(),
            "scan all".to_string(),
            "Guard is slightly hurt (70%).".to_string(),
            "********************** Round 2 **********************".to_string(),
        ]);
        assert_eq!(
            drain_commands(&mut command_receiver),
            vec!["@sc", "#scan all", "@sc", "#scan all"]
        );

        let rendered_scan: String = crate::ui::render_combat_status_lines(
            app.combat_awareness.is_active(),
            app.combat_awareness.snapshot(),
            120,
        )
        .into_iter()
        .flat_map(|line| line.spans.into_iter())
        .map(|span| span.content.to_string())
        .collect();
        assert_eq!(rendered_scan, "Guard is slightly hurt (70%).");
        assert_eq!(
            app.output.plain_lines(),
            vec![
                "********************** Round 1 **********************",
                "********************** Round 2 **********************"
            ],
            "prompt, scan echo, and captured scan row should stay gagged"
        );
    }

    #[test]
    fn scan_row_before_echo_stays_out_of_game_output() {
        let (mut app, mut command_receiver) = test_app();
        log_in(&mut app);

        app.process_input_lines(vec![
            "*** Round 1 ***".to_string(),
            "Guard is slightly hurt (70%).".to_string(),
            "scan all".to_string(),
            "The rain falls.".to_string(),
        ]);
        drain_commands(&mut command_receiver);

        assert_eq!(
            app.output.plain_lines(),
            vec!["*** Round 1 ***", "The rain falls."]
        );
        assert_eq!(app.combat_awareness.snapshot().len(), 1);
    }

    #[test]
    fn late_probe_response_after_echo_timeout_stays_out_of_game_output() {
        let (mut app, mut command_receiver) = test_app();
        log_in(&mut app);

        app.process_input_lines(vec!["*** Round 1 ***".to_string()]);
        drain_commands(&mut command_receiver);

        let filler = vec!["filler".to_string(); 30];
        app.process_input_lines(filler);
        app.process_input_lines(vec![
            "scan all".to_string(),
            "Guard is slightly hurt (70%).".to_string(),
            "The rain falls.".to_string(),
        ]);

        let output = app.output.plain_lines();
        assert!(
            !output.iter().any(|line| line.contains("scan all")),
            "probe echo must not reach game output"
        );
        assert!(
            !output
                .iter()
                .any(|line| line.contains("Guard is slightly hurt")),
            "probe rows must not reach game output"
        );
        assert!(output.contains(&"The rain falls."));
        assert_eq!(app.combat_awareness.snapshot().len(), 1);
    }

    #[test]
    fn round_header_before_probe_echo_stays_out_of_game_output() {
        let (mut app, mut command_receiver) = test_app();
        log_in(&mut app);

        app.process_input_lines(vec![
            "*** Round 1 ***".to_string(),
            "*** Round 2 ***".to_string(),
            "scan all".to_string(),
            "Guard is slightly hurt (70%).".to_string(),
            "Guard swings.".to_string(),
        ]);
        assert_eq!(
            drain_commands(&mut command_receiver),
            vec!["@sc", "#scan all", "@sc", "#scan all"]
        );
        assert_eq!(
            app.output.plain_lines(),
            vec!["*** Round 1 ***", "*** Round 2 ***", "Guard swings."]
        );
    }

    #[test]
    fn user_game_commands_probe_every_other_send_after_user_command() {
        let (mut app, mut command_receiver) = test_app();
        log_in(&mut app);
        app.process_input_lines(vec!["*** Round 1 ***".to_string()]);
        app.process_input_lines(vec![
            "scan all".to_string(),
            "Guard is noticeably hurt (50%).".to_string(),
            "The rain falls.".to_string(),
        ]);
        drain_commands(&mut command_receiver);

        app.input.insert_str("look");
        app.handle_key_event(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
        app.input.insert_str("north");
        app.handle_key_event(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));

        assert_eq!(
            drain_commands(&mut command_receiver),
            vec!["look", "north", "#scan all"]
        );
    }

    #[test]
    fn second_combat_round_clears_accumulated_short_score_diffs() {
        let (mut app, mut command_receiver) = test_app();
        log_in(&mut app);
        app.process_input_lines(vec!["*** Round 1 ***".to_string()]);
        app.process_input_lines(vec![
            "H:1/2 [+10] S:3/4 [-5] E:5/6 [] $:7 [-5] exp:8 [+9]".to_string(),
        ]);
        drain_commands(&mut command_receiver);

        let line_with_diffs: String = app
            .stats
            .render_inline(&app.guild_selection)
            .spans
            .iter()
            .map(|span| span.content.as_ref())
            .collect();
        assert!(
            line_with_diffs.contains("+10"),
            "first round short score should accumulate diffs; got {line_with_diffs:?}"
        );

        app.process_input_lines(vec!["*** Round 2 ***".to_string()]);
        drain_commands(&mut command_receiver);

        let line_after_round: String = app
            .stats
            .render_inline(&app.guild_selection)
            .spans
            .iter()
            .map(|span| span.content.as_ref())
            .collect();
        assert!(
            !line_after_round.contains("+10")
                && !line_after_round.contains("-5")
                && !line_after_round.contains("+9"),
            "new combat round should clear previous diffs via CA fan-out; got {line_after_round:?}"
        );
    }

    #[test]
    fn global_not_in_combat_clears_scan_state_and_stops_diff_accumulation() {
        let (mut app, mut command_receiver) = test_app();
        log_in(&mut app);
        app.automation.set_flag("is_lich", true);
        app.process_input_lines(vec!["*** Round 1 ***".to_string()]);
        app.process_input_lines(vec![
            "H:1/2 [+10] S:3/4 [] E:5/6 [] $:7 [] exp:8 []".to_string(),
            crate::combat_awareness::NOT_IN_COMBAT_LINE.to_string(),
            "H:1/2 [] S:3/4 [] E:5/6 [] $:7 [] exp:8 []".to_string(),
        ]);
        drain_commands(&mut command_receiver);

        let rendered: String = app
            .stats
            .render_inline(&app.guild_selection)
            .spans
            .iter()
            .map(|span| span.content.as_ref())
            .collect();
        assert!(!app.combat_awareness.is_active());
        assert!(!app.automation.flag_is_set("in_battle"));
        assert!(app.combat_awareness.snapshot().is_empty());
        assert_eq!(
            app.stats.end_combat_invocations(),
            1,
            "gagged probe combat-end must still fan out EndCombat exactly once"
        );
        assert!(
            !app.output
                .plain_lines()
                .contains(&crate::combat_awareness::NOT_IN_COMBAT_LINE),
            "probe-returned combat-end should stay gagged while probe is in flight"
        );
        assert!(
            drain_commands(&mut command_receiver).is_empty(),
            "gagged combat-end must not reach trigger pipeline"
        );
        assert!(
            !rendered.contains("+10"),
            "post-combat short score should replace accumulated diffs; got {rendered:?}"
        );
    }

    #[test]
    fn capturing_probe_combat_end_gags_line_and_clears_snapshot() {
        let (mut app, mut command_receiver) = test_app();
        log_in(&mut app);
        app.automation.set_flag("is_lich", true);
        app.process_input_lines(vec!["*** Round 1 ***".to_string()]);
        drain_commands(&mut command_receiver);

        app.process_input_lines(vec![
            "scan all".to_string(),
            "Guard is noticeably hurt (50%).".to_string(),
            crate::combat_awareness::NOT_IN_COMBAT_LINE.to_string(),
        ]);
        drain_commands(&mut command_receiver);

        assert!(!app.combat_awareness.is_active());
        assert!(!app.automation.flag_is_set("in_battle"));
        assert!(app.combat_awareness.snapshot().is_empty());
        assert_eq!(
            app.stats.end_combat_invocations(),
            1,
            "capturing-probe combat-end must fan out EndCombat exactly once"
        );
        assert!(
            !app.output
                .plain_lines()
                .contains(&crate::combat_awareness::NOT_IN_COMBAT_LINE)
        );
        assert!(drain_commands(&mut command_receiver).is_empty());
    }

    #[test]
    fn combat_end_fan_out_runs_once_per_line() {
        let (mut app, mut command_receiver) = test_app();
        log_in(&mut app);
        app.automation.set_flag("is_lich", true);
        app.process_input_lines(vec!["*** Round 1 ***".to_string()]);
        app.process_input_lines(vec![
            "scan all".to_string(),
            "Guard is noticeably hurt (50%).".to_string(),
            "done".to_string(),
        ]);
        drain_commands(&mut command_receiver);
        assert_eq!(app.combat_awareness.snapshot().len(), 1);
        app.process_input_lines(vec![
            "H:1/2 [+10] S:3/4 [] E:5/6 [] $:7 [] exp:8 []".to_string(),
        ]);
        drain_commands(&mut command_receiver);

        app.process_input_lines(vec![
            crate::combat_awareness::NOT_IN_COMBAT_LINE.to_string(),
            "H:1/2 [] S:3/4 [] E:5/6 [] $:7 [] exp:8 []".to_string(),
        ]);

        assert_eq!(
            drain_commands(&mut command_receiver),
            vec!["@lich drain"],
            "organic combat-end reaches triggers; lifecycle fans out once via CA"
        );
        assert!(!app.combat_awareness.is_active());
        assert!(!app.automation.flag_is_set("in_battle"));
        assert!(app.combat_awareness.snapshot().is_empty());
        assert_eq!(
            app.stats.end_combat_invocations(),
            1,
            "organic combat-end must fan out EndCombat exactly once per line"
        );

        let rendered: String = app
            .stats
            .render_inline(&app.guild_selection)
            .spans
            .iter()
            .map(|span| span.content.as_ref())
            .collect();
        assert!(
            !rendered.contains("+10"),
            "post-combat short score must not retain in-round diffs after single EndCombat fan-out; got {rendered:?}"
        );
    }

    #[test]
    fn second_combat_end_line_increments_end_combat_fan_out_once_per_line() {
        let (mut app, mut command_receiver) = test_app();
        log_in(&mut app);
        app.process_input_lines(vec!["*** Round 1 ***".to_string()]);
        drain_commands(&mut command_receiver);

        app.process_input_lines(vec![
            crate::combat_awareness::NOT_IN_COMBAT_LINE.to_string(),
            crate::combat_awareness::NOT_IN_COMBAT_LINE.to_string(),
        ]);
        drain_commands(&mut command_receiver);

        assert_eq!(
            app.stats.end_combat_invocations(),
            2,
            "each combat-end line must fan out EndCombat once, not reuse a prior path"
        );
    }

    #[test]
    fn monk_not_in_combat_resets_skill_vars_through_trigger_pipeline() {
        const ARMOUR_VAR: &str = "monk_current_armour_skill";
        const DISRUPT_VAR: &str = "monk_current_disrupt_skill";
        const AREA_VAR: &str = "monk_current_area_skill";
        const AVOID_VAR: &str = "monk_current_avoid_skill";

        let (mut app, mut command_receiver) = test_app();
        log_in(&mut app);
        app.apply_guild_selection(GuildSelection::from_playable_keys(
            [GuildKey::Monk],
            Some("evil_religious"),
        ));
        app.automation
            .set_var(ARMOUR_VAR, "earthquake kick".to_string());
        app.automation
            .set_var(DISRUPT_VAR, "geyser force kick".to_string());
        app.automation
            .set_var(AREA_VAR, "winged horse kick".to_string());
        app.automation
            .set_var(AVOID_VAR, "elder cobra kick".to_string());

        app.process_input_lines(vec!["*** Round 1 ***".to_string()]);
        app.process_input_lines(vec![
            "scan all".to_string(),
            "Guard is noticeably hurt (50%).".to_string(),
            "done".to_string(),
        ]);
        drain_commands(&mut command_receiver);

        app.process_input_lines(vec![
            crate::combat_awareness::NOT_IN_COMBAT_LINE.to_string(),
        ]);

        assert_eq!(
            app.automation.get_var(ARMOUR_VAR),
            Some(&"falling boulder strike".to_string())
        );
        assert_eq!(
            app.automation.get_var(DISRUPT_VAR),
            Some(&"wave crest strike".to_string())
        );
        assert_eq!(
            app.automation.get_var(AREA_VAR),
            Some(&"hydra fang strike".to_string())
        );
        assert_eq!(
            app.automation.get_var(AVOID_VAR),
            Some(&"falcon talon strike".to_string())
        );
    }

    #[test]
    fn command_effect_send_writes_to_command_sender() {
        let (mut app, mut command_receiver) = test_app();

        let followed = app.apply_command_effects(vec![command::CommandEffect::Send("look".into())]);

        assert!(followed);
        assert_eq!(command_receiver.try_recv().as_deref(), Ok("look"));
    }

    #[test]
    fn enter_on_empty_logged_in_input_sends_empty_command() {
        let (mut app, mut command_receiver) = test_app();
        app.session.set_login_name("tester".to_string());
        app.session
            .update_login_state("Hp:1/2 Sp:3/4 Ep:5/6 Exp:7 >");

        app.handle_key_event(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));

        assert_eq!(command_receiver.try_recv().as_deref(), Ok(""));
    }

    #[test]
    fn enter_on_empty_pre_login_input_sends_empty_command() {
        let (mut app, mut command_receiver) = test_app();

        app.handle_key_event(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));

        assert_eq!(command_receiver.try_recv().as_deref(), Ok(""));
    }

    #[test]
    fn delete_removes_character_after_command_input_cursor() {
        let (mut app, _command_receiver) = test_app();
        app.input.insert_str("look");
        app.input.move_cursor_left();

        app.handle_key_event(KeyEvent::new(KeyCode::Delete, KeyModifiers::NONE));

        assert_eq!(app.input.displayed_input(), "loo");
    }

    #[test]
    fn damn_armament_settings_save_cancel_and_reload() {
        let base_dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("target")
            .join(format!(
                "damn-armament-settings-test-{}",
                std::process::id()
            ));
        let mut manager = ConfigManager::with_test_base_dir(base_dir.clone());
        manager.load_user("tester").unwrap();
        manager
            .save_user_setting(player_profile::DAMN_ARMAMENT_TARGET_KEY, "")
            .unwrap();
        let (mut app, mut receiver) = test_app();
        log_in(&mut app);
        app.config_manager = Some(manager);
        app.refresh_player_profile_from_config(false);
        app.apply_guild_selection(GuildSelection::from_playable_keys(
            [GuildKey::Triad],
            Some("evil_religious"),
        ));
        app.input.insert_str("cda");
        app.submit_input();
        assert!(drain_commands(&mut receiver).is_empty());

        app.open_settings_dialog();
        let entries = app.settings_dialog.as_ref().unwrap().entries();
        let index = entries
            .iter()
            .position(|entry| entry.key == player_profile::DAMN_ARMAMENT_TARGET_KEY)
            .unwrap();
        let dialog = app.settings_dialog.as_mut().unwrap();
        dialog.move_cursor(index as i32);
        for c in "weapon1".chars() {
            dialog.insert_char(c);
        }
        app.handle_settings_dialog_event(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
        app.input.insert_str("cda");
        app.submit_input();
        assert_eq!(
            drain_commands(&mut receiver),
            vec!["@cast 'damn armament' weapon1"]
        );

        app.open_settings_dialog();
        let dialog = app.settings_dialog.as_mut().unwrap();
        dialog.move_cursor(index as i32);
        dialog.insert_char('2');
        app.handle_settings_dialog_event(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
        app.input.insert_str("cda");
        app.submit_input();
        assert_eq!(
            drain_commands(&mut receiver),
            vec!["@cast 'damn armament' weapon1"]
        );

        app.config_manager
            .as_mut()
            .unwrap()
            .load_user("tester")
            .unwrap();
        app.refresh_player_profile_from_config(false);
        assert_eq!(app.player_profile.settings.damn_armament_target, "weapon1");
        app.input.insert_str("cda");
        app.submit_input();
        assert_eq!(
            drain_commands(&mut receiver),
            vec!["@cast 'damn armament' weapon1"]
        );

        let path = base_dir.join("tester").join("tester.toml");
        std::fs::remove_file(&path).unwrap();
        std::fs::create_dir(&path).unwrap();
        app.apply_user_settings(UserSettings {
            entries: vec![crate::config::SettingEntry {
                key: player_profile::DAMN_ARMAMENT_TARGET_KEY.to_string(),
                value: "weapon2".to_string(),
            }],
        });
        assert_eq!(app.player_profile.settings.damn_armament_target, "weapon1");
        // A later profile refresh must not activate the rejected disk write.
        app.refresh_player_profile_from_config(false);
        assert_eq!(app.player_profile.settings.damn_armament_target, "weapon1");
        app.input.insert_str("cda");
        app.submit_input();
        assert_eq!(
            drain_commands(&mut receiver),
            vec!["@cast 'damn armament' weapon1"]
        );
        std::fs::remove_dir_all(base_dir).unwrap();
    }

    #[test]
    fn delete_removes_character_from_settings_dialog_value() {
        let (mut app, _command_receiver) = test_app();
        app.settings_dialog = Some(SettingsDialog::new(vec![crate::config::SettingEntry {
            key: "mount".to_string(),
            value: "wolf".to_string(),
        }]));

        app.handle_key_event(KeyEvent::new(KeyCode::Delete, KeyModifiers::NONE));

        let dialog = app.settings_dialog.as_ref().expect("settings dialog");
        assert_eq!(dialog.entries()[0].value, "wol");
    }

    #[test]
    fn command_effect_automation_expands_vars_and_sends() {
        let (mut app, mut command_receiver) = test_app();
        app.automation.set_var("rig", "satchel".to_string());

        let followed = app.apply_command_effects(vec![command::CommandEffect::Automation(
            Action::Send("put all essence in {rig}".to_string()),
        )]);

        assert!(followed);
        assert_eq!(
            command_receiver.try_recv().as_deref(),
            Ok("put all essence in satchel")
        );
    }

    #[test]
    fn command_effect_output_appends_to_output_buffer() {
        let (mut app, _command_receiver) = test_app();

        let followed = app.apply_command_effects(vec![command::CommandEffect::Output(
            StyledLine::new("hello"),
        )]);

        assert!(!followed);
        assert_eq!(app.output.plain_lines(), vec!["hello"]);
    }

    #[test]
    fn command_effect_open_dialog_opens_selected_dialog() {
        let (mut app, _command_receiver) = test_app();
        app.session.set_login_name("tester".to_string());
        app.session
            .update_login_state("Hp:1/2 Sp:3/4 Ep:5/6 Exp:7 >");

        app.apply_command_effects(vec![command::CommandEffect::OpenDialog(
            command::DialogKind::Guilds,
        )]);

        assert!(app.guild_dialog.is_some());
    }

    #[test]
    fn command_effect_toggle_raw_logs_reports_unavailable_logger() {
        let (mut app, _command_receiver) = test_app();

        let followed = app.apply_command_effects(vec![command::CommandEffect::ToggleRawLogs]);

        assert!(!followed);
        assert_eq!(
            app.output.plain_lines(),
            vec!["Raw logging unavailable: HOME is not set."]
        );
    }

    #[test]
    fn command_effect_quit_sets_app_quit_flag() {
        let (mut app, _command_receiver) = test_app();

        app.apply_command_effects(vec![command::CommandEffect::Quit]);

        assert!(app.should_quit());
    }

    #[test]
    fn command_effect_redraw_sets_pending_terminal_clear_without_mutating_output_or_scrollback() {
        let (mut app, _command_receiver) = test_app();
        for index in 0..100 {
            app.output
                .append_lines(vec![StyledLine::new(&format!("line {index}"))]);
        }
        app.scrollback.update_viewport(100, 20);
        app.scrollback.page_up();
        let line_count_before = app.output.plain_lines().len();
        let scroll_offset_before = app.scrollback.offset();

        let followed = app.apply_command_effects(vec![command::CommandEffect::Redraw]);

        assert!(!followed);
        assert!(app.take_pending_terminal_clear());
        assert!(!app.take_pending_terminal_clear());
        assert!(app.take_redraw());
        assert!(!app.take_redraw());
        assert_eq!(app.output.plain_lines().len(), line_count_before);
        assert_eq!(app.scrollback.offset(), scroll_offset_before);
    }

    fn wrapped_text(output: &mut OutputBuffer, width: u16) -> Vec<String> {
        output
            .wrapped_lines(width)
            .iter()
            .map(ToString::to_string)
            .collect()
    }

    #[test]
    fn output_buffer_extends_pending_batches_in_order() {
        let mut output = OutputBuffer::new();
        output.append_lines(vec![StyledLine::new("abcdefgh")]);
        assert_eq!(wrapped_text(&mut output, 4), ["abcd", "efgh"]);
        assert_eq!(wrapped_text(&mut output, 4), ["abcd", "efgh"]);

        let mut gagged = StyledLine::new("hidden");
        gagged.gag = true;
        output.append_lines(Vec::new());
        output.append_lines(vec![gagged.clone()]);
        assert_eq!(wrapped_text(&mut output, 4), ["abcd", "efgh"]);
        output.append_lines(vec![StyledLine::new("ijklmnop"), gagged]);
        output.append_lines(vec![
            StyledLine::new(""),
            StyledLine::new("\x1b[32mhé界\x1b[0m"),
        ]);
        for _ in 0..2 {
            assert_eq!(
                wrapped_text(&mut output, 4),
                ["abcd", "efgh", "ijkl", "mnop", "", "hé界"]
            );
            let unicode = &output.wrapped_lines(4)[5];
            assert!(
                unicode
                    .spans
                    .iter()
                    .all(|span| span.style.fg == Some(crate::ansi::palette::GREEN))
            );
        }
    }

    #[test]
    fn output_buffer_rewraps_when_width_changes() {
        let mut output = OutputBuffer::new();
        output.append_lines(vec![StyledLine::new("abcdefgh")]);
        assert_eq!(wrapped_text(&mut output, 8), ["abcdefgh"]);
        output.append_lines(vec![StyledLine::new("ijklmnop")]);
        assert_eq!(
            wrapped_text(&mut output, 4),
            ["abcd", "efgh", "ijkl", "mnop"]
        );
        output.append_lines(vec![StyledLine::new("qrst")]);
        assert_eq!(
            wrapped_text(&mut output, 8),
            ["abcdefgh", "ijklmnop", "qrst"]
        );
    }

    #[test]
    fn output_buffer_clear_resets_progress_before_refill() {
        for refill in [
            Vec::new(),
            vec!["new"],
            vec!["new", "more"],
            vec!["a", "b", "c"],
        ] {
            let mut output = OutputBuffer::new();
            output.append_lines(vec![StyledLine::new("old"), StyledLine::new("stale")]);
            assert_eq!(wrapped_text(&mut output, 8), ["old", "stale"]);
            output.append_lines(vec![StyledLine::new("pending")]);
            output.clear();
            output.append_lines(refill.iter().map(|line| StyledLine::new(line)).collect());
            assert_eq!(wrapped_text(&mut output, 8), refill);
            output.clear();
            assert!(output.wrapped_lines(8).is_empty());
            output.clear();
            output.append_lines(vec![StyledLine::new("fresh")]);
            assert_eq!(wrapped_text(&mut output, 8), ["fresh"]);
        }
    }

    #[test]
    fn output_buffer_zero_width_preserves_pending_content_and_clear() {
        let mut output = OutputBuffer::new();
        output.append_lines(vec![StyledLine::new("abcdefgh")]);
        assert!(output.wrapped_lines(0).is_empty());
        assert_eq!(wrapped_text(&mut output, 4), ["abcd", "efgh"]);
        output.append_lines(vec![StyledLine::new("ijkl")]);
        assert!(output.wrapped_lines(0).is_empty());
        output.append_lines(vec![StyledLine::new("mnop")]);
        assert_eq!(
            wrapped_text(&mut output, 4),
            ["abcd", "efgh", "ijkl", "mnop"]
        );
        output.append_lines(vec![StyledLine::new("pending")]);
        assert!(output.wrapped_lines(0).is_empty());
        output.clear();
        output.append_lines(vec![StyledLine::new("fresh"), StyledLine::new("text")]);
        assert!(output.wrapped_lines(0).is_empty());
        output.append_lines(vec![StyledLine::new("new")]);
        assert_eq!(wrapped_text(&mut output, 8), ["fresh", "text", "new"]);
        assert_eq!(wrapped_text(&mut output, 4), ["fres", "h", "text", "new"]);
    }

    #[test]
    fn draw_uses_input_cursor_offset_for_visible_input() {
        let (mut app, _command_receiver) = test_app();
        log_in(&mut app);
        app.input.insert_str("hé");

        let backend = TestBackend::new(20, 3);
        let mut terminal = Terminal::new(backend).unwrap();
        terminal.draw(|frame| app.draw(frame)).unwrap();

        assert_eq!(
            terminal.backend_mut().get_cursor_position().unwrap(),
            (3, 2).into()
        );
    }

    #[test]
    fn draw_hides_input_cursor_while_dialog_is_open() {
        let (mut app, _command_receiver) = test_app();
        log_in(&mut app);
        app.open_guilds_dialog();

        assert!(!app.guild_dialog.is_none());

        let hide_input = app.session.login_state() == LoginState::Password;
        let view = ViewModel {
            output_lines: app.prepare_output(ratatui::layout::Rect::new(0, 0, 20, 1)),
            show_stats: true,
            stats_line: app.stats.render_inline(&app.guild_selection),
            combat_status_lines: Vec::new(),
            secondary_status_lines: app.secondary_status.render_lines(20, &app.guild_selection),
            clock: show_clock(),
            input_text: app.input.render_line(hide_input),
            cursor_offset: app.input.cursor_offset(hide_input),
            show_cursor: app.guild_dialog.is_none()
                && app.generic_commands_dialog.is_none()
                && app.triggers_dialog.is_none()
                && app.settings_dialog.is_none()
                && app.monk_dialog.is_none(),
            guild_dialog: app.guild_dialog.as_ref().map(|dialog| dialog.view_model()),
            generic_commands_dialog: None,
            triggers_dialog: None,
            monk_dialog: None,
            settings_dialog: None,
        };

        assert!(!view.show_cursor);
    }

    /// Read displayed symbols, skipping cells covered by a wide grapheme.
    fn screen_row(terminal: &Terminal<TestBackend>, y: u16) -> String {
        let buffer = terminal.backend().buffer();
        let mut row = String::new();
        let mut x = 0;
        while x < usize::from(buffer.area.width) {
            let symbol = buffer[(x as u16, y)].symbol();
            row.push_str(symbol);
            x += unicode_width::UnicodeWidthStr::width(symbol).max(1);
        }
        row.trim_end().to_string()
    }

    #[test]
    fn viewport_reaches_long_history_and_preserves_paging_and_following() {
        let (mut app, mut commands) = test_app();
        app.output.append_lines(vec![StyledLine::new("x"); 69_988]);
        app.output.append_lines(
            (69_988..70_000)
                .map(|index| StyledLine::new(&format!("line {index}")))
                .collect(),
        );
        let mut terminal = Terminal::new(TestBackend::new(12, 6)).unwrap();
        terminal.draw(|frame| app.draw(frame)).unwrap();
        assert_eq!(screen_row(&terminal, 0), "line 69996");
        assert_eq!(screen_row(&terminal, 3), "line 69999");

        app.handle_key_event(KeyEvent::new(KeyCode::PageUp, KeyModifiers::NONE));
        terminal.draw(|frame| app.draw(frame)).unwrap();
        assert_eq!(screen_row(&terminal, 0), "line 69992");
        assert_eq!(screen_row(&terminal, 3), "line 69995");
        app.process_input_lines(vec!["incoming".to_string()]);
        terminal.draw(|frame| app.draw(frame)).unwrap();
        assert_eq!(screen_row(&terminal, 0), "line 69992");
        assert_eq!(screen_row(&terminal, 3), "line 69995");

        for _ in 0..2 {
            app.handle_key_event(KeyEvent::new(KeyCode::PageDown, KeyModifiers::NONE));
            terminal.draw(|frame| app.draw(frame)).unwrap();
        }
        assert_eq!(screen_row(&terminal, 0), "line 69997");
        assert_eq!(screen_row(&terminal, 3), "incoming");
        app.process_input_lines(vec!["following".to_string()]);
        terminal.draw(|frame| app.draw(frame)).unwrap();
        assert_eq!(screen_row(&terminal, 3), "following");

        app.handle_key_event(KeyEvent::new(KeyCode::PageUp, KeyModifiers::NONE));
        terminal.draw(|frame| app.draw(frame)).unwrap();
        let selected = screen_row(&terminal, 0);
        app.input.insert_str("/clear");
        app.handle_key_event(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
        assert!(app.take_pending_terminal_clear());
        terminal.draw(|frame| app.draw(frame)).unwrap();
        assert_eq!(screen_row(&terminal, 0), selected);
        app.input.insert_str("look");
        app.handle_key_event(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
        assert_eq!(commands.try_recv().unwrap(), "look");
        terminal.draw(|frame| app.draw(frame)).unwrap();
        assert_eq!(screen_row(&terminal, 3), "following");
    }

    #[test]
    fn append_and_draw_batches_preserve_selected_rows_and_follow_latest() {
        let (mut app, _commands) = test_app();
        app.process_input_lines((0..8).map(|index| format!("old{index}")).collect());
        let mut terminal = Terminal::new(TestBackend::new(8, 6)).unwrap();
        terminal.draw(|frame| app.draw(frame)).unwrap();
        assert_eq!(screen_row(&terminal, 0), "old4");
        assert_eq!(app.scrollback.offset(), 4);
        app.handle_key_event(KeyEvent::new(KeyCode::PageUp, KeyModifiers::NONE));
        terminal.draw(|frame| app.draw(frame)).unwrap();
        assert_eq!(app.scrollback.offset(), 0);

        app.process_input_lines(vec!["".into(), "\x1b[32mhé界\x1b[0m".into()]);
        app.process_input_lines(vec!["abcdefghijk".into()]);
        for _ in 0..2 {
            terminal.draw(|frame| app.draw(frame)).unwrap();
            assert_eq!(app.scrollback.offset(), 0);
            assert_eq!(screen_row(&terminal, 0), "old0");
            assert_eq!(screen_row(&terminal, 3), "old3");
        }
        for _ in 0..2 {
            app.handle_key_event(KeyEvent::new(KeyCode::PageDown, KeyModifiers::NONE));
            terminal.draw(|frame| app.draw(frame)).unwrap();
        }
        assert_eq!(app.scrollback.offset(), 8);
        assert_eq!(screen_row(&terminal, 0), "");
        assert_eq!(screen_row(&terminal, 1), "hé界");
        assert_eq!(
            terminal.backend().buffer()[(0, 1)].fg,
            crate::ansi::palette::GREEN
        );
        assert_eq!(screen_row(&terminal, 2), "abcdefgh");
        assert_eq!(screen_row(&terminal, 3), "ijk");
        app.process_input_lines(Vec::new());
        terminal.draw(|frame| app.draw(frame)).unwrap();
        assert_eq!(app.scrollback.offset(), 8);
        app.process_input_lines(vec!["latest1".into()]);
        app.process_input_lines(vec!["latest2".into()]);
        terminal.draw(|frame| app.draw(frame)).unwrap();
        assert_eq!(app.scrollback.offset(), 10);
        assert_eq!(screen_row(&terminal, 0), "abcdefgh");
        assert_eq!(screen_row(&terminal, 2), "latest1");
        assert_eq!(screen_row(&terminal, 3), "latest2");
    }

    #[test]
    fn viewport_preserves_styles_blank_unicode_and_resize_wrapping() {
        let (mut app, _commands) = test_app();
        app.output.append_lines(vec![
            StyledLine::new("abcdefgh"),
            StyledLine::new(""),
            StyledLine::new("\x1b[32mhé界\x1b[0m"),
        ]);
        let mut terminal = Terminal::new(TestBackend::new(4, 6)).unwrap();
        terminal.draw(|frame| app.draw(frame)).unwrap();
        assert_eq!(screen_row(&terminal, 0), "abcd");
        assert_eq!(screen_row(&terminal, 1), "efgh");
        assert_eq!(screen_row(&terminal, 2), "");
        assert_eq!(screen_row(&terminal, 3), "hé界");
        assert_eq!(
            terminal.backend().buffer()[(0, 3)].fg,
            crate::ansi::palette::GREEN
        );
        let cached = app.output.wrapped_lines(4).to_vec();
        terminal.backend_mut().resize(4, 4);
        terminal.autoresize().unwrap();
        terminal.draw(|frame| app.draw(frame)).unwrap();
        assert_eq!(screen_row(&terminal, 0), "");
        assert_eq!(screen_row(&terminal, 1), "hé界");
        assert_eq!(app.output.wrapped_lines(4), cached);
        terminal.backend_mut().resize(8, 6);
        terminal.autoresize().unwrap();
        terminal.draw(|frame| app.draw(frame)).unwrap();
        assert_eq!(screen_row(&terminal, 0), "abcdefgh");
        assert_eq!(screen_row(&terminal, 1), "");
        assert_eq!(screen_row(&terminal, 2), "hé界");
        assert_eq!(screen_row(&terminal, 3), "");
    }

    #[test]
    fn viewport_selection_handles_empty_and_zero_geometry() {
        let (mut app, _commands) = test_app();
        let area = ratatui::layout::Rect::new(0, 0, 10, 4);
        assert!(app.prepare_output(area).is_empty());
        app.output.append_lines(vec![StyledLine::new("one")]);
        assert_eq!(
            app.prepare_output(area),
            vec![app.output.wrapped_lines(10)[0].clone()]
        );
        assert!(
            app.prepare_output(ratatui::layout::Rect::new(0, 0, 0, 4))
                .is_empty()
        );
        assert!(
            app.prepare_output(ratatui::layout::Rect::new(0, 0, 10, 0))
                .is_empty()
        );
        assert_eq!(app.prepare_output(area).len(), 1);
    }

    #[test]
    fn viewport_matches_hud_geometry_and_keeps_dialog_and_cursor() {
        let (mut app, _commands) = test_app();
        log_in(&mut app);
        app.apply_guild_selection(GuildSelection::from_playable_keys(
            [GuildKey::Animist],
            Some("nature"),
        ));
        app.secondary_status
            .set_soul_companion(75, "resting".to_string());
        for line in [
            "*** Round 1 ***",
            "scan all",
            "Guard is slightly hurt (70%).",
            "done",
        ] {
            app.combat_awareness.handle_incoming_line(line);
        }
        app.output.append_lines(
            (0..20)
                .map(|i| StyledLine::new(&format!("line {i}")))
                .collect(),
        );
        app.input.insert_str("hé");
        let mut terminal = Terminal::new(TestBackend::new(40, 8)).unwrap();
        terminal.draw(|frame| app.draw(frame)).unwrap();
        assert_eq!(screen_row(&terminal, 0), "line 16");
        assert_eq!(screen_row(&terminal, 3), "line 19");
        assert_eq!(screen_row(&terminal, 4), "Guard is slightly hurt (70%).");
        assert_eq!(screen_row(&terminal, 6), "Soul: 75% resting");
        assert_eq!(screen_row(&terminal, 7), ">hé");
        assert_eq!(
            terminal.backend_mut().get_cursor_position().unwrap(),
            (3, 7).into()
        );
        app.open_guilds_dialog();
        terminal.draw(|frame| app.draw(frame)).unwrap();
        assert!(
            terminal
                .backend()
                .buffer()
                .content
                .iter()
                .any(|cell| cell.symbol() == "┌")
        );
        assert_eq!(screen_row(&terminal, 7), ">hé");
        app.guild_dialog = None;

        // Exercise ratatui's constrained HUD layout, not a guessed height subtraction.
        for (width, height) in [(40, 4), (20, 3), (1, 1), (0, 0), (40, 8)] {
            terminal.backend_mut().resize(width, height);
            terminal.autoresize().unwrap();
            terminal.draw(|frame| app.draw(frame)).unwrap();
            let combat = crate::ui::render_combat_status_lines(
                app.combat_awareness.is_active(),
                app.combat_awareness.snapshot(),
                width,
            );
            let secondary = app
                .secondary_status
                .render_lines(width, &app.guild_selection);
            let area = Renderer::layout(
                ratatui::layout::Rect::new(0, 0, width, height),
                combat.len(),
                secondary.len(),
            )[0];
            if area.width > 0 && area.height > 0 {
                assert_eq!(
                    screen_row(&terminal, area.y + area.height - 1),
                    if width == 1 { "9" } else { "line 19" }
                );
            }
        }
        app.combat_awareness = CombatAwareness::default();
        app.apply_guild_selection(GuildSelection::default());
        terminal.draw(|frame| app.draw(frame)).unwrap();
        assert_eq!(screen_row(&terminal, 0), "line 14");
        assert_eq!(screen_row(&terminal, 5), "line 19");
    }

    #[test]
    fn draw_preserves_scrollback_offset() {
        let (mut app, _command_receiver) = test_app();
        for index in 0..50 {
            app.output
                .append_lines(vec![StyledLine::new(&format!("line {index}"))]);
        }
        app.scrollback.update_viewport(50, 5);
        app.scrollback.page_up();
        let scroll_offset_before = app.scrollback.offset();

        let backend = TestBackend::new(20, 7);
        let mut terminal = Terminal::new(backend).unwrap();
        terminal.draw(|frame| app.draw(frame)).unwrap();

        assert_eq!(app.scrollback.offset(), scroll_offset_before);
    }

    #[test]
    fn reconnect_effect_starts_fresh_connection_and_replaces_command_sender() {
        let (new_channels, mut new_command_receiver, _new_event_sender) = connection_channels();
        let (coordinator, calls, _results) =
            FakeConnectionCoordinator::new(vec![ReconnectResult::Connected(new_channels)]);
        let (mut app, mut old_command_receiver, _event_sender) =
            test_app_with_coordinator(Box::new(coordinator));
        app.session.set_login_name("tester".to_string());
        app.session
            .update_login_state("Hp:1/2 Sp:3/4 Ep:5/6 Exp:7 >");

        app.apply_command_effects(vec![command::CommandEffect::Reconnect]);
        app.apply_command_effects(vec![command::CommandEffect::Send("look".into())]);

        assert_eq!(*calls.borrow(), vec![1]);
        assert_eq!(app.output.plain_lines(), vec!["Reconnect started."]);
        assert!(!app.session.is_logged_in());
        assert!(old_command_receiver.try_recv().is_err());
        assert_eq!(new_command_receiver.try_recv().as_deref(), Ok("look"));
    }

    #[test]
    fn reconnect_failure_reports_error_keeps_fresh_state_and_allows_retry() {
        let (new_channels, _new_command_receiver, _new_event_sender) = connection_channels();
        let (coordinator, calls, _results) = FakeConnectionCoordinator::new(vec![
            ReconnectResult::Failed("socket refused".to_string()),
            ReconnectResult::Connected(new_channels),
        ]);
        let (mut app, _command_receiver, _event_sender) =
            test_app_with_coordinator(Box::new(coordinator));
        app.session.set_login_name("tester".to_string());
        app.session
            .update_login_state("Hp:1/2 Sp:3/4 Ep:5/6 Exp:7 >");

        app.apply_command_effects(vec![command::CommandEffect::Reconnect]);
        app.apply_command_effects(vec![command::CommandEffect::Reconnect]);

        assert_eq!(*calls.borrow(), vec![1, 2]);
        assert_eq!(
            app.output.plain_lines(),
            vec![
                "Reconnect started.",
                "Reconnect failed: socket refused",
                "Reconnect started."
            ]
        );
        assert!(!app.session.is_logged_in());
    }

    #[test]
    fn pending_reconnect_keeps_client_responsive_and_installs_completion() {
        let (sender, receiver) = oneshot::channel();
        let (coordinator, calls, _results) =
            FakeConnectionCoordinator::new(vec![ReconnectResult::Pending(receiver)]);
        let (mut app, mut old_commands, _old_events) =
            test_app_with_coordinator(Box::new(coordinator));
        app.handle_paste_event("/connect\n/connect\nlook\n/help\n".into());
        assert_eq!(*calls.borrow(), vec![1]);
        assert!(old_commands.try_recv().is_err());
        assert!(
            app.output
                .plain_lines()
                .contains(&"Reconnect already in progress.")
        );
        assert!(
            app.output
                .plain_lines()
                .iter()
                .any(|line| line.contains("/help"))
        );
        app.read_input();
        assert!(app.pending_reconnect.is_some());

        let (channels, mut new_commands, new_events) = connection_channels();
        assert!(sender.send(Ok(channels)).is_ok());
        app.read_input();
        app.handle_paste_event("look\n".into());
        assert_eq!(new_commands.try_recv().as_deref(), Ok("look"));
        assert!(old_commands.try_recv().is_err());
        new_events
            .send(AppEvent::RawInput {
                connection_id: 1,
                bytes: b"hello".to_vec(),
            })
            .unwrap();
        app.read_input();
        assert!(app.pending_reconnect.is_none());
        assert!(prepare_connect(&mut app.session_lifecycle, None).is_ok());
    }

    #[test]
    fn pending_reconnect_failure_and_dropped_task_allow_retry() {
        for drop_task in [false, true] {
            let (sender, receiver) = oneshot::channel();
            let (coordinator, calls, _results) = FakeConnectionCoordinator::new(vec![
                ReconnectResult::Pending(receiver),
                ReconnectResult::Failed("retry".into()),
            ]);
            let (mut app, _commands, _events) = test_app_with_coordinator(Box::new(coordinator));
            app.handle_paste_event("/connect\n".into());
            if drop_task {
                drop(sender);
            } else {
                assert!(sender.send(Err("refused".into())).is_ok());
            }
            app.read_input();
            let error = if drop_task {
                "connection task stopped"
            } else {
                "refused"
            };
            assert!(
                app.output
                    .plain_lines()
                    .contains(&format!("Reconnect failed: {error}").as_str())
            );
            assert!(app.take_redraw());
            app.handle_paste_event("/connect\n".into());
            assert_eq!(*calls.borrow(), vec![1, 2]);
        }
    }

    #[test]
    fn reconnect_rejects_duplicate_attempt_while_pending() {
        let (coordinator, calls, _results) = FakeConnectionCoordinator::new(Vec::new());
        let (mut app, _command_receiver, _event_sender) =
            test_app_with_coordinator(Box::new(coordinator));
        app.session_lifecycle.set_reconnect_in_progress(true);

        app.apply_command_effects(vec![command::CommandEffect::Reconnect]);

        assert!(calls.borrow().is_empty());
        assert_eq!(
            app.output.plain_lines(),
            vec!["Reconnect already in progress."]
        );
    }

    #[test]
    fn reconnect_completion_clears_duplicate_guard() {
        let (new_channels, _new_command_receiver, _new_event_sender) = connection_channels();
        let (coordinator, calls, _results) =
            FakeConnectionCoordinator::new(vec![ReconnectResult::Connected(new_channels)]);
        let (mut app, _command_receiver, _event_sender) =
            test_app_with_coordinator(Box::new(coordinator));

        app.apply_command_effects(vec![command::CommandEffect::Reconnect]);
        app.apply_command_effects(vec![command::CommandEffect::Reconnect]);

        assert_eq!(*calls.borrow(), vec![1, 2]);
    }

    #[test]
    fn reconnect_resets_login_dependent_runtime_state_but_keeps_visible_history() {
        let (new_channels, _new_command_receiver, _new_event_sender) = connection_channels();
        let (coordinator, _calls, _results) =
            FakeConnectionCoordinator::new(vec![ReconnectResult::Connected(new_channels)]);
        let (mut app, _command_receiver, _event_sender) =
            test_app_with_coordinator(Box::new(coordinator));
        app.output.append_lines(vec![StyledLine::new("old output")]);
        app.input.push_history("look".to_string());
        app.session.set_login_name("tester".to_string());
        app.session
            .update_login_state("Hp:1/2 Sp:3/4 Ep:5/6 Exp:7 >");
        app.apply_guild_selection(GuildSelection::from_playable_keys(
            [GuildKey::Disciple],
            Some("magical"),
        ));
        app.generic_commands
            .apply_config(&["cure_spells".to_string()], &["clw".to_string()]);
        app.automation.set_var("rig", "satchel".to_string());
        app.automation.set_flag("in_battle", true);
        app.secondary_status.apply_effect(
            crate::secondary_status::SecondaryStatusEffect::SetTzarakkMountStatus {
                name: "horse".to_string(),
                percent: 100,
                description: "healthy".to_string(),
            },
        );
        app.guild_dialog = Some(GuildDialog::new(
            catalog::playable_entries_list(),
            Vec::new(),
            DEFAULT_GUILD_PRIMARY_KEYWORD,
            String::new(),
            String::new(),
            Default::default(),
        ));

        app.apply_command_effects(vec![command::CommandEffect::Reconnect]);

        assert_eq!(
            app.output.plain_lines(),
            vec!["old output", "Reconnect started."]
        );
        app.input.move_history(
            input_state::HistoryRing::Game,
            input_state::HistoryDirection::Previous,
        );
        assert_eq!(app.input.displayed_input(), "look");
        assert_eq!(app.session.login_state(), LoginState::Choice);
        assert!(app.selected_guilds.is_empty());
        assert_eq!(
            app.generic_commands.render_command("clw", ""),
            Some("@cast 'cure light wounds' me".to_string())
        );
        assert!(app.automation.get_var("rig").is_none());
        assert!(!app.automation.flag_is_set("in_battle"));
        assert!(!app.secondary_status.has_tzarakk_mount_status());
        assert!(app.guild_dialog.is_none());
    }

    #[test]
    fn reconnect_defers_profile_reload_until_next_login() {
        let (new_channels, _new_command_receiver, _new_event_sender) = connection_channels();
        let (coordinator, _calls, _results) =
            FakeConnectionCoordinator::new(vec![ReconnectResult::Connected(new_channels)]);
        let (mut app, _command_receiver, _event_sender) =
            test_app_with_coordinator(Box::new(coordinator));
        app.user_config_loaded = true;
        app.session.set_login_name("tester".to_string());
        app.session
            .update_login_state("Hp:1/2 Sp:3/4 Ep:5/6 Exp:7 >");

        app.apply_command_effects(vec![command::CommandEffect::Reconnect]);

        assert!(!app.user_config_loaded);

        app.session.set_login_name("tester".to_string());
        app.process_input_lines(vec!["Hp:1/2 Sp:3/4 Ep:5/6 Exp:7 >".to_string()]);

        assert!(app.user_config_loaded);
    }

    #[test]
    fn reconnect_ignores_stale_connection_events() {
        let (coordinator, _calls, _results) =
            FakeConnectionCoordinator::new(vec![ReconnectResult::Failed("offline".to_string())]);
        let (mut app, _command_receiver, event_sender) =
            test_app_with_coordinator(Box::new(coordinator));

        app.apply_command_effects(vec![command::CommandEffect::Reconnect]);
        event_sender
            .send(AppEvent::Telnet {
                connection_id: INITIAL_CONNECTION_ID,
                event: TelnetEvents::DataReceive(bytes::Bytes::from_static(b"stale output\r\n")),
            })
            .unwrap();
        event_sender
            .send(AppEvent::Telnet {
                connection_id: 1,
                event: TelnetEvents::DataReceive(bytes::Bytes::from_static(b"fresh output\r\n")),
            })
            .unwrap();

        app.read_input();

        assert_eq!(
            app.output.plain_lines(),
            vec![
                "Reconnect started.",
                "Reconnect failed: offline",
                "fresh output"
            ]
        );
    }

    #[test]
    fn reconnect_same_character_preserves_output_and_scrollback_on_login() {
        let (new_channels, _new_command_receiver, _new_event_sender) = connection_channels();
        let (coordinator, _calls, _results) =
            FakeConnectionCoordinator::new(vec![ReconnectResult::Connected(new_channels)]);
        let (mut app, _command_receiver, _event_sender) =
            test_app_with_coordinator(Box::new(coordinator));
        for index in 0..100 {
            app.output
                .append_lines(vec![StyledLine::new(&format!("line {index}"))]);
        }
        app.scrollback.update_viewport(100, 20);
        app.scrollback.page_up();
        let scroll_offset_before = app.scrollback.offset();
        log_in(&mut app);
        let mut terminal = Terminal::new(TestBackend::new(40, 22)).unwrap();
        terminal.draw(|frame| app.draw(frame)).unwrap();
        assert_eq!(screen_row(&terminal, 0), "line 60");

        app.apply_command_effects(vec![command::CommandEffect::Reconnect]);

        app.session.set_login_name("tester".to_string());
        app.process_input_lines(vec!["Hp:1/2 Sp:3/4 Ep:5/6 Exp:7 >".to_string()]);

        assert!(
            app.output
                .plain_lines()
                .iter()
                .any(|line| line.starts_with("line "))
        );
        assert_eq!(app.scrollback.offset(), scroll_offset_before);
        terminal.draw(|frame| app.draw(frame)).unwrap();
        assert_eq!(screen_row(&terminal, 0), "line 60");
        assert_eq!(screen_row(&terminal, 19), "line 79");
    }

    #[test]
    fn reconnect_different_character_clears_output_and_resets_scrollback_on_login() {
        let (new_channels, _new_command_receiver, _new_event_sender) = connection_channels();
        let (coordinator, _calls, _results) =
            FakeConnectionCoordinator::new(vec![ReconnectResult::Connected(new_channels)]);
        let (mut app, _command_receiver, _event_sender) =
            test_app_with_coordinator(Box::new(coordinator));
        app.output.append_lines(vec![StyledLine::new("old output")]);
        let mut terminal = Terminal::new(TestBackend::new(40, 22)).unwrap();
        terminal.draw(|frame| app.draw(frame)).unwrap();
        assert_eq!(screen_row(&terminal, 0), "old output");
        app.scrollback.update_viewport(1, 20);
        app.scrollback.page_up();
        log_in(&mut app);

        app.apply_command_effects(vec![command::CommandEffect::Reconnect]);

        app.session.set_login_name("other".to_string());
        app.process_input_lines(vec!["Hp:1/2 Sp:3/4 Ep:5/6 Exp:7 >".to_string()]);

        assert!(app.output.plain_lines().is_empty());
        assert_eq!(app.scrollback.offset(), 0);
        terminal.draw(|frame| app.draw(frame)).unwrap();
        assert_eq!(screen_row(&terminal, 0), "");
    }

    #[test]
    fn reconnect_before_login_clears_output_on_first_login() {
        let (new_channels, _new_command_receiver, _new_event_sender) = connection_channels();
        let (coordinator, _calls, _results) =
            FakeConnectionCoordinator::new(vec![ReconnectResult::Connected(new_channels)]);
        let (mut app, _command_receiver, _event_sender) =
            test_app_with_coordinator(Box::new(coordinator));
        app.output
            .append_lines(vec![StyledLine::new("pre-connect output")]);
        let mut terminal = Terminal::new(TestBackend::new(40, 22)).unwrap();
        terminal.draw(|frame| app.draw(frame)).unwrap();
        assert_eq!(screen_row(&terminal, 0), "pre-connect output");

        app.apply_command_effects(vec![command::CommandEffect::Reconnect]);

        app.session.set_login_name("tester".to_string());
        app.process_input_lines(vec!["Hp:1/2 Sp:3/4 Ep:5/6 Exp:7 >".to_string()]);

        assert!(app.output.plain_lines().is_empty());
        assert_eq!(app.scrollback.offset(), 0);
        terminal.draw(|frame| app.draw(frame)).unwrap();
        assert_eq!(screen_row(&terminal, 0), "");
    }

    #[test]
    fn reconnect_retry_after_failure_preserves_output_for_same_character_login() {
        let (new_channels, _new_command_receiver, _new_event_sender) = connection_channels();
        let (coordinator, _calls, _results) = FakeConnectionCoordinator::new(vec![
            ReconnectResult::Failed("socket refused".to_string()),
            ReconnectResult::Connected(new_channels),
        ]);
        let (mut app, _command_receiver, _event_sender) =
            test_app_with_coordinator(Box::new(coordinator));
        app.output.append_lines(vec![StyledLine::new("old output")]);
        log_in(&mut app);

        app.apply_command_effects(vec![command::CommandEffect::Reconnect]);
        app.apply_command_effects(vec![command::CommandEffect::Reconnect]);

        app.session.set_login_name("tester".to_string());
        app.process_input_lines(vec!["Hp:1/2 Sp:3/4 Ep:5/6 Exp:7 >".to_string()]);

        assert!(app.output.plain_lines().contains(&"old output"));
    }

    #[test]
    fn paste_inserts_text_into_current_input() {
        let (mut app, _command_receiver) = test_app();

        app.handle_paste_event("look very carefully".to_string());

        assert_eq!(app.input.displayed_input(), "look very carefully");
    }

    #[test]
    fn multiline_paste_submits_completed_lines_and_keeps_remainder() {
        let (mut app, mut command_receiver) = test_app();
        app.session.set_login_name("tester".to_string());
        app.session
            .update_login_state("Hp:1/2 Sp:3/4 Ep:5/6 Exp:7 >");

        app.handle_paste_event("look\r\nsay hello\nnorth".to_string());

        assert_eq!(command_receiver.try_recv().as_deref(), Ok("look"));
        assert_eq!(command_receiver.try_recv().as_deref(), Ok("say hello"));
        assert_eq!(app.input.displayed_input(), "north");
    }

    #[test]
    fn shift_arrows_recall_slash_commands_and_plain_arrows_game_commands() {
        let (mut app, _command_receiver) = test_app();
        log_in(&mut app);
        app.input.insert_str("look");
        app.handle_key_event(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
        app.input.insert_str("north");
        app.handle_key_event(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
        app.input.insert_str("/clear");
        app.handle_key_event(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
        app.input.insert_str("/help");
        app.handle_key_event(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));

        app.handle_key_event(KeyEvent::new(KeyCode::Up, KeyModifiers::SHIFT));
        assert_eq!(app.input.displayed_input(), "/help");
        app.handle_key_event(KeyEvent::new(KeyCode::Up, KeyModifiers::SHIFT));
        assert_eq!(app.input.displayed_input(), "/clear");
        app.handle_key_event(KeyEvent::new(KeyCode::Down, KeyModifiers::SHIFT));
        assert_eq!(app.input.displayed_input(), "/help");
        app.handle_key_event(KeyEvent::new(KeyCode::Down, KeyModifiers::SHIFT));
        assert_eq!(app.input.displayed_input(), "");

        app.handle_key_event(KeyEvent::new(KeyCode::Up, KeyModifiers::NONE));
        assert_eq!(app.input.displayed_input(), "north");
        app.handle_key_event(KeyEvent::new(KeyCode::Up, KeyModifiers::NONE));
        assert_eq!(app.input.displayed_input(), "look");
        app.handle_key_event(KeyEvent::new(KeyCode::Down, KeyModifiers::NONE));
        assert_eq!(app.input.displayed_input(), "north");
        app.handle_key_event(KeyEvent::new(KeyCode::Down, KeyModifiers::NONE));
        assert_eq!(app.input.displayed_input(), "");
    }

    #[test]
    fn shift_up_browses_slash_ring_before_login() {
        let (mut app, _command_receiver) = test_app();
        app.input.push_history("/clear".to_string());

        app.handle_key_event(KeyEvent::new(KeyCode::Up, KeyModifiers::SHIFT));

        assert_eq!(app.input.displayed_input(), "/clear");
    }

    #[test]
    fn submitting_unknown_slash_command_records_it_for_recall() {
        let (mut app, _command_receiver) = test_app();
        log_in(&mut app);
        app.input.insert_str("/ll");
        app.handle_key_event(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));

        app.handle_key_event(KeyEvent::new(KeyCode::Up, KeyModifiers::SHIFT));

        assert_eq!(app.input.displayed_input(), "/ll");
    }

    #[test]
    fn pasted_mixed_lines_route_to_matching_rings() {
        let (mut app, _command_receiver) = test_app();
        log_in(&mut app);

        app.handle_paste_event("look\n/clear\n".to_string());

        app.handle_key_event(KeyEvent::new(KeyCode::Up, KeyModifiers::NONE));
        assert_eq!(app.input.displayed_input(), "look");
        app.handle_key_event(KeyEvent::new(KeyCode::Up, KeyModifiers::SHIFT));
        assert_eq!(app.input.displayed_input(), "/clear");
    }

    #[test]
    fn shift_up_browses_slash_ring_not_game_ring() {
        let (mut app, _command_receiver) = test_app();
        log_in(&mut app);
        app.input.insert_str("look");
        app.handle_key_event(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
        app.input.insert_str("/clear");
        app.handle_key_event(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));

        app.handle_key_event(KeyEvent::new(KeyCode::Up, KeyModifiers::SHIFT));
        assert_eq!(app.input.displayed_input(), "/clear");

        app.handle_key_event(KeyEvent::new(KeyCode::Up, KeyModifiers::NONE));
        assert_eq!(app.input.displayed_input(), "look");
    }

    #[test]
    fn plain_up_does_not_browse_history_before_login() {
        let (mut app, _command_receiver) = test_app();
        app.input.insert_str("look");

        app.handle_key_event(KeyEvent::new(KeyCode::Up, KeyModifiers::NONE));

        assert_eq!(app.input.displayed_input(), "look");
    }

    #[test]
    fn slash_commands_submitted_before_login_are_recalled_with_shift_arrows() {
        let (mut app, _command_receiver) = test_app();
        app.input.insert_str("/help");
        app.handle_key_event(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
        app.input.insert_str("/clear");
        app.handle_key_event(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));

        app.handle_key_event(KeyEvent::new(KeyCode::Up, KeyModifiers::SHIFT));
        assert_eq!(app.input.displayed_input(), "/clear");

        app.handle_key_event(KeyEvent::new(KeyCode::Up, KeyModifiers::SHIFT));
        assert_eq!(app.input.displayed_input(), "/help");

        app.handle_key_event(KeyEvent::new(KeyCode::Down, KeyModifiers::SHIFT));
        assert_eq!(app.input.displayed_input(), "/clear");

        app.handle_key_event(KeyEvent::new(KeyCode::Down, KeyModifiers::SHIFT));
        assert_eq!(app.input.displayed_input(), "");
    }

    #[test]
    fn pre_login_browse_does_not_mix_login_input_into_any_ring() {
        let (mut app, _command_receiver) = test_app();
        app.input.insert_str("tester");
        app.handle_key_event(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
        app.input.insert_str("/clear");
        app.handle_key_event(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));

        app.handle_key_event(KeyEvent::new(KeyCode::Up, KeyModifiers::NONE));
        assert_eq!(app.input.displayed_input(), "");

        app.handle_key_event(KeyEvent::new(KeyCode::Up, KeyModifiers::SHIFT));
        assert_eq!(app.input.displayed_input(), "/clear");
        app.handle_key_event(KeyEvent::new(KeyCode::Down, KeyModifiers::SHIFT));
        assert_eq!(app.input.displayed_input(), "");

        // The login name never leaked into the game ring, visible after login.
        log_in(&mut app);
        app.handle_key_event(KeyEvent::new(KeyCode::Up, KeyModifiers::NONE));
        assert_eq!(app.input.displayed_input(), "");
    }

    #[test]
    fn pre_login_choice_input_is_never_recorded() {
        let (mut app, _command_receiver) = test_app();
        app.session
            .update_login_state("Please enter your choice or name:");
        app.input.insert_str("3");
        app.handle_key_event(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
        app.input.insert_str("/help");
        app.handle_key_event(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));

        app.handle_key_event(KeyEvent::new(KeyCode::Up, KeyModifiers::SHIFT));
        assert_eq!(app.input.displayed_input(), "/help");
        app.handle_key_event(KeyEvent::new(KeyCode::Down, KeyModifiers::SHIFT));
        assert_eq!(app.input.displayed_input(), "");

        // The choice input never leaked into the game ring, visible after login.
        log_in(&mut app);
        app.handle_key_event(KeyEvent::new(KeyCode::Up, KeyModifiers::NONE));
        assert_eq!(app.input.displayed_input(), "");
    }

    #[test]
    fn pre_login_password_submit_is_never_recorded() {
        let (mut app, _command_receiver) = test_app();
        app.session.update_login_state("Password:");
        app.input.insert_str("hunter2");
        app.handle_key_event(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));

        app.handle_key_event(KeyEvent::new(KeyCode::Up, KeyModifiers::SHIFT));
        assert_eq!(app.input.displayed_input(), "");

        // Even a slash-prefixed line typed at the password prompt is not recalled.
        app.input.insert_str("/clear");
        app.handle_key_event(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
        app.handle_key_event(KeyEvent::new(KeyCode::Up, KeyModifiers::SHIFT));
        assert_eq!(app.input.displayed_input(), "");

        // The password never leaked into the game ring, visible after login.
        log_in(&mut app);
        app.handle_key_event(KeyEvent::new(KeyCode::Up, KeyModifiers::NONE));
        assert_eq!(app.input.displayed_input(), "");
    }
}
