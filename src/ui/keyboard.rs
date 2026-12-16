use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Command {
    Search,
    Palette,
    Toggle,
    Next,
    Previous,
    SeekForward,
    SeekBack,
    VolumeUp,
    VolumeDown,
    Mute,
    Like,
    Queue,
    Library,
    Back,
    Forward,
    Settings,
    Dismiss,
    Filter,
    Down,
    Up,
    Activate,
    Enqueue,
    PlayNext,
    Home,
    Liked,
    Albums,
    Playlists,
    Recent,
    Artists,
    Discover,
    Account,
    Appearance,
    Shortcuts,
    Diagnostics,
    Refresh,
    LoadMore,
    PlayList,
    ShuffleOnce,
    ClearQueue,
    Devices,
    Lyrics,
    NowPlaying,
    UpNext,
    NewPlaylist,
    Shuffle,
    Repeat,
    Undo,
    MoveUp,
    MoveDown,
    Remove,
    All,
    AddTo,
    Menu,
    Mini,
    Quit,
}

use Command::*;

pub(super) const COMMANDS: &[(Command, &str, &str)] = &[
    (Search, "Search music", "ctrl-k"),
    (Palette, "Command palette", "ctrl-shift-p"),
    (Toggle, "Play or pause", "space"),
    (Next, "Next track", "ctrl-right"),
    (Previous, "Previous track", "ctrl-left"),
    (SeekForward, "Seek forward 10 seconds", "right"),
    (SeekBack, "Seek back 10 seconds", "left"),
    (VolumeUp, "Volume up", "ctrl-up"),
    (VolumeDown, "Volume down", "ctrl-down"),
    (Mute, "Mute or unmute", "m"),
    (Like, "Like or unlike current track", "ctrl-l"),
    (Queue, "Toggle queue panel", "ctrl-q"),
    (Library, "Toggle library sidebar", "ctrl-b"),
    (Back, "Go back", "alt-left"),
    (Forward, "Go forward", "alt-right"),
    (Settings, "Open settings", "ctrl-,"),
    (Dismiss, "Dismiss or go back", "escape"),
    (Filter, "Filter current list", "/"),
    (Down, "Next row", "j down"),
    (Up, "Previous row", "k up"),
    (Activate, "Open or play selection", "enter"),
    (Enqueue, "Add selection to local queue", "shift-enter"),
    (PlayNext, "Put selection first in local queue", "ctrl-enter"),
    (Home, "Go home", "alt-1"),
    (Liked, "Liked Songs", "alt-2"),
    (Albums, "Albums", "alt-3"),
    (Playlists, "Playlists", "alt-4"),
    (Recent, "Recently played", "alt-5"),
    (Artists, "Artists", "alt-6"),
    (Discover, "Discover new albums", "alt-7"),
    (Account, "Account settings", ""),
    (Appearance, "Appearance and themes", ""),
    (Shortcuts, "Customize keyboard shortcuts", ""),
    (Diagnostics, "Performance diagnostics", ""),
    (Refresh, "Refresh current page", "f5"),
    (LoadMore, "Load more tracks or collections", "ctrl-end"),
    (PlayList, "Play current list", ""),
    (ShuffleOnce, "Shuffle current list once", ""),
    (ClearQueue, "Clear local queue", ""),
    (Devices, "Playback devices", "ctrl-d"),
    (Lyrics, "Show lyrics", "ctrl-y"),
    (NowPlaying, "Show now playing", ""),
    (UpNext, "Edit local queue", "alt-q"),
    (NewPlaylist, "Create playlist", "ctrl-n"),
    (Shuffle, "Toggle Spotify shuffle", "ctrl-s"),
    (Repeat, "Cycle repeat mode", "ctrl-r"),
    (Undo, "Undo last change", "ctrl-z"),
    (MoveUp, "Move selection up", "alt-up"),
    (MoveDown, "Move selection down", "alt-down"),
    (Remove, "Remove selection", "delete"),
    (All, "Select all rows", "ctrl-a"),
    (AddTo, "Add to playlist", "ctrl-shift-a"),
    (Menu, "Selection actions", "shift-f10"),
    (Mini, "Toggle mini player", "ctrl-m"),
    (Quit, "Close window", "ctrl-w"),
];

struct ShortcutHint {
    title: &'static str,
    keys: String,
    palette: style::Palette,
}

impl Render for ShortcutHint {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let p = self.palette;
        row()
            .gap_3()
            .rounded(px(8.))
            .px_3()
            .py_2()
            .shadow_md()
            .bg(p.raised)
            .border_1()
            .border_color(p.rule)
            .child(bold(self.title, 13., p.ink))
            .when(!self.keys.is_empty(), |v| {
                v.child(label(self.keys.clone(), 12., p.accent))
            })
    }
}

impl Command {
    pub fn hint(self, cx: &Context<Music>) -> impl Fn(&mut Window, &mut App) -> AnyView + use<> {
        let music = cx.entity().downgrade();
        move |_, cx| {
            let mut theme = Theme::default();
            let mut keys = String::new();
            let mut title = self.title();
            if let Some(view) = music.upgrade() {
                let view = view.read(cx);
                if self == Previous && !view.player.permits(&Control::Previous) {
                    title = if view.player.restart_target(&Control::Previous).is_some() {
                        "Restart track"
                    } else {
                        "Previous unavailable"
                    };
                }
                let prefs = &view.prefs;
                theme = prefs.theme;
                keys = self
                    .keys(prefs)
                    .split_whitespace()
                    .map(pretty)
                    .collect::<Vec<_>>()
                    .join("  /  ");
            }
            cx.new(|_| ShortcutHint {
                title,
                keys,
                palette: theme.colors(),
            })
            .into()
        }
    }

    fn id(self) -> String {
        format!("{self:?}")
    }
    pub fn title(self) -> &'static str {
        COMMANDS.iter().find(|(cmd, _, _)| *cmd == self).unwrap().1
    }
    pub fn keys(self, prefs: &Preferences) -> &str {
        prefs
            .bindings
            .get(&self.id())
            .map(String::as_str)
            .unwrap_or_else(|| COMMANDS.iter().find(|(cmd, _, _)| *cmd == self).unwrap().2)
    }
    fn bound(key: &str, prefs: &Preferences) -> Option<Self> {
        COMMANDS
            .iter()
            .find(|(cmd, _, _)| cmd.keys(prefs).split_whitespace().any(|s| s == key))
            .map(|r| r.0)
    }
    pub fn bind(self, key: &str, prefs: &mut Preferences, slot: Option<usize>) -> Result<(), Self> {
        if let Some(other) = Self::bound(key, prefs) {
            return if self == other { Ok(()) } else { Err(other) };
        }
        let mut keys = self.keys(prefs).split_whitespace().collect::<Vec<_>>();
        if let Some(existing) = slot.and_then(|index| keys.get_mut(index)) {
            *existing = key;
        } else {
            keys.push(key);
        }
        prefs.bindings.insert(self.id(), keys.join(" "));
        Ok(())
    }
    pub fn unbind(self, key: &str, prefs: &mut Preferences) {
        let keys = self
            .keys(prefs)
            .split_whitespace()
            .filter(|k| *k != key)
            .collect::<Vec<_>>()
            .join(" ");
        prefs.bindings.insert(self.id(), keys);
    }
}

pub(super) fn pretty(key: &str) -> String {
    key.split('-')
        .map(|s| match s {
            "right" => "→".into(),
            "left" => "←".into(),
            "up" => "↑".into(),
            "down" => "↓".into(),
            "escape" => "Esc".into(),
            v => {
                let mut c = v.chars();
                c.next().map_or("-".into(), |first| {
                    first.to_uppercase().collect::<String>() + c.as_str()
                })
            }
        })
        .collect::<Vec<_>>()
        .join(" + ")
}

impl Music {
    pub(super) fn command_list(&self) -> Vec<Command> {
        let q = self
            .query
            .trim_start()
            .trim_start_matches('>')
            .trim()
            .to_lowercase();
        COMMANDS
            .iter()
            .filter(|(_, name, _)| name.to_lowercase().contains(&q))
            .map(|c| c.0)
            .collect()
    }
    pub(super) fn palette(&self) -> bool {
        self.page == Page::Search && self.query.trim_start().starts_with('>')
    }
    pub(super) fn visible_count(&self) -> usize {
        if self.palette() {
            self.command_list().len()
        } else {
            self.rows.len()
        }
    }
    pub(super) fn key(&mut self, e: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let key = e.keystroke.unparse(OperatingSystem::Linux).to_lowercase();
        if let Some((cmd, slot)) = self.recording {
            if e.is_held {
                return;
            }
            if key != "escape" {
                if let Err(other) = cmd.bind(&key, &mut self.prefs, slot) {
                    self.notice(
                        format!("{} already uses {}", other.title(), pretty(&key)),
                        cx,
                    );
                    cx.stop_propagation();
                    return;
                }
                self.save();
            }
            self.recording = None;
            cx.stop_propagation();
            cx.notify();
            return;
        }
        if self.dialog.is_some() {
            match key.as_str() {
                "escape" => self.dismiss_dialog(window, cx),
                "enter" => self.submit_dialog(window, cx),
                "tab" | "shift-tab" => self.cycle_fields(window, cx),
                _ => return,
            }
            cx.stop_propagation();
            return;
        }
        let search =
            self.input.read(cx).focused(window) || self.filter_input.read(cx).focused(window);
        let signin = self.client_id.read(cx).focused(window);
        if signin && key == "enter" {
            self.focus.focus(window, cx);
            self.login(cx);
            cx.stop_propagation();
            return;
        }
        if (search || signin) && key == "escape" {
            self.focus.focus(window, cx);
            if self.filter.is_some() {
                self.clear_filter(cx);
            } else if self.palette() {
                self.back(false, cx);
            }
            cx.stop_propagation();
            return;
        }
        let Some(cmd) = Command::bound(&key, &self.prefs) else {
            return;
        };
        if (search || signin)
            && !(matches!(cmd, Search | Palette) && e.keystroke.modifiers.control
                || search
                    && matches!(
                        key.as_str(),
                        "up" | "down" | "enter" | "shift-enter" | "ctrl-enter"
                    ))
        {
            return;
        }
        if e.is_held
            && !matches!(
                cmd,
                Down | Up | SeekForward | SeekBack | VolumeUp | VolumeDown | MoveUp | MoveDown
            )
        {
            return;
        }
        cx.stop_propagation();
        self.perform(cmd, window, cx);
    }
    pub(super) fn perform(&mut self, cmd: Command, window: &mut Window, cx: &mut Context<Self>) {
        if self.lyrics.expanded
            && matches!(cmd, Dismiss | Lyrics | Mini | Search | Settings | Palette)
        {
            self.expand_lyrics(window, cx);
            if matches!(cmd, Dismiss | Lyrics) {
                return;
            }
        }
        if self.prefs.compact
            && matches!(
                cmd,
                Search
                    | Palette
                    | Library
                    | Home
                    | NewPlaylist
                    | Settings
                    | Devices
                    | Queue
                    | Lyrics
                    | NowPlaying
                    | UpNext
                    | Albums
                    | Liked
                    | Recent
                    | Playlists
                    | Artists
                    | Discover
                    | Account
                    | Appearance
                    | Shortcuts
                    | Diagnostics
            )
        {
            self.mini(window, cx);
        }
        match cmd {
            Search | Palette => self.search(cmd == Palette, window, cx),
            Toggle => self.control(Control::Toggle, cx),
            Next => self.control(Control::Next, cx),
            Previous => self.control(Control::Previous, cx),
            SeekForward => self.seek(10000, cx),
            SeekBack => self.seek(-10000, cx),
            VolumeUp => self.volume(5, cx),
            VolumeDown => self.volume(-5, cx),
            Mute => self.mute(cx),
            Like => {
                if let Some(item) = self.player.item.clone() {
                    self.like(item, cx)
                }
            }
            Queue => self.toggle(Panel::Queue, cx),
            Library => {
                self.prefs.sidebar = !self.prefs.sidebar;
                self.save();
            }
            Back | Forward => self.back(cmd == Forward, cx),
            Settings => self.go(Page::Settings, cx),
            Dismiss => {
                if self.filter.is_some() {
                    self.clear_filter(cx);
                } else if self.panel.is_some() {
                    self.close_panel();
                } else if !self.marked.is_empty() {
                    self.marked.clear();
                } else if self.prefs.compact {
                    self.mini(window, cx);
                } else {
                    self.back(false, cx);
                }
            }
            Filter => self.filter_list(window, cx),
            Up | Down => {
                let delta = if cmd == Up { -1 } else { 1 };
                self.selected = self
                    .selected
                    .saturating_add_signed(delta)
                    .min(self.visible_count().saturating_sub(1));
                self.anchor = self.selected;
                self.marked.clear();
                self.list
                    .scroll_to_item(self.selected, ScrollStrategy::Nearest);
            }
            Activate => {
                if self.palette() {
                    if let Some(command) = self.command_list().get(self.selected).copied() {
                        self.run_command(command, window, cx);
                    }
                } else if let Some(item) = self.rows.get(self.selected).cloned() {
                    self.focus.focus(window, cx);
                    self.open(item, cx);
                }
            }
            Enqueue | PlayNext => self.queue_selection(cmd == PlayNext, cx),
            Home => self.go(Page::Home, cx),
            Liked => self.go(Page::Liked, cx),
            Albums => self.go(Page::Albums, cx),
            Playlists => self.go(Page::Playlists, cx),
            Recent => self.go(Page::Recent, cx),
            Artists => self.go(Page::Artists, cx),
            Discover => self.go(Page::Discover, cx),
            Account | Appearance | Shortcuts | Diagnostics => {
                self.settings_tab = match cmd {
                    Appearance => 1,
                    Shortcuts => 2,
                    Diagnostics => 3,
                    _ => 0,
                };
                self.go(Page::Settings, cx)
            }
            Refresh => {
                if self.page == Page::Home || self.page == Page::Settings {
                    if self.connection.profile.is_some() {
                        self.refresh();
                    }
                } else if self.page == Page::Search {
                    self.start_search(cx);
                } else {
                    self.request(self.page.clone(), false, true);
                }
            }
            LoadMore => self.request(self.page.clone(), true, false),
            PlayList => self.play_list(false, cx),
            ShuffleOnce => self.play_list(true, cx),
            ClearQueue => self.clear_queue(cx),
            Devices => self.toggle(Panel::Devices, cx),
            Lyrics => self.toggle(Panel::Lyrics, cx),
            NowPlaying => self.toggle(Panel::NowPlaying, cx),
            UpNext => self.go(Page::Queue, cx),
            NewPlaylist => self.edit_dialog(None, vec![], window, cx),
            Shuffle => self.control(Control::Shuffle, cx),
            Repeat => self.control(Control::Repeat, cx),
            Undo => self.undo(cx),
            MoveUp | MoveDown => {
                let to = self
                    .selected
                    .saturating_add_signed(if cmd == MoveUp { -1 } else { 1 });
                self.move_row(self.selected, to, cx)
            }
            Remove => self.remove_selected(cx),
            All => self.marked = (0..self.rows.len()).collect(),
            AddTo => self.choose_playlist(self.selection(), cx),
            Menu => {
                if let Some(item) = self.rows.get(self.selected).cloned() {
                    self.item_menu(item, cx)
                }
            }
            Mini => self.mini(window, cx),
            Quit => window.remove_window(),
        }
        cx.notify()
    }
    pub(super) fn run_command(
        &mut self,
        cmd: Command,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.focus.focus(window, cx);
        if self.history.is_empty() {
            self.go(Page::Home, cx)
        } else {
            self.back(false, cx);
        }
        self.perform(cmd, window, cx)
    }
}

#[cfg(test)]
mod tests {
    use super::{COMMANDS, Command, Preferences};
    #[test]
    fn editing_a_single_shortcut_keeps_its_siblings_and_order() {
        let mut pref = Preferences::default();
        assert_eq!(Command::Down.keys(&pref), "j down");
        Command::Down.bind("n", &mut pref, Some(0)).unwrap();
        assert_eq!(Command::Down.keys(&pref), "n down");
        Command::Down.bind("down", &mut pref, Some(0)).unwrap();
        assert_eq!(Command::Down.keys(&pref), "n down");
        assert_eq!(
            Command::Down.bind("space", &mut pref, Some(1)),
            Err(Command::Toggle)
        );
        assert_eq!(Command::Down.keys(&pref), "n down");
    }
    #[test]
    fn default_shortcuts_are_unique_and_all_actions_are_rebindable() {
        let mut pref = Preferences::default();
        for (command, _, keys) in COMMANDS {
            for key in keys.split_whitespace() {
                assert_eq!(Command::bound(key, &pref), Some(*command));
            }
        }
        assert_eq!(
            Command::Next.bind("space", &mut pref, None),
            Err(Command::Toggle)
        );
        Command::Next.bind("n", &mut pref, None).unwrap();
        for key in ["n", "ctrl-right"] {
            assert_eq!(Command::bound(key, &pref), Some(Command::Next));
        }
        Command::Next.unbind("ctrl-right", &mut pref);
        assert!(Command::bound("ctrl-right", &pref).is_none());
        Command::Next.bind("ctrl-x", &mut pref, Some(0)).unwrap();
        assert!(Command::bound("n", &pref).is_none());
        pref.bindings.clear();
        assert_eq!(Command::bound("ctrl-right", &pref), Some(Command::Next));
    }
}
