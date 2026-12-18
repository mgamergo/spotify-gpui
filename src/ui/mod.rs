mod benchmark;
mod lyrics;
use crate::shell::{Launch, Shell};
mod collection;
mod connection;
mod controls;
mod edits;
mod frame;
mod keyboard;
mod navigation;
mod panels;
mod playback;
mod settings;
use crate::{
    api::Edit,
    runtime::Job,
    storage::{InitialState, Preferences, Session},
};
use connection::Connection;
use edits::{Dialog, Undo};
use input::TextInput;
use keyboard::Command;
use navigation::{Sort, Visit};
use std::{collections::BTreeSet, sync::Arc};
mod input;
pub use style::Theme;
mod art;
mod style;
mod views;

use crate::{
    catalog::{self, Catalog, Kind, Media, Page},
    demo,
    player::{Backend, Control, Playback},
};
use art::Artwork;
use gpui::{prelude::*, *};
use std::time::{Duration, Instant};
use style::*;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Normal,
    Demo(Theme),
    Benchmark,
}

pub fn run(mode: Mode) {
    let start = Instant::now();
    let launch = if mode == Mode::Normal {
        Shell::launch()
    } else {
        Launch::Unavailable
    };
    if matches!(launch, Launch::Existing) {
        return;
    }
    // Read and index the cache while GPUI initializes the display. Join before
    // drawing so a late restore can never overwrite user input or fresh pages.
    let restore = (mode == Mode::Normal).then(|| std::thread::spawn(InitialState::load));
    gpui_platform::application().run(move |cx| {
        input::register(cx);
        cx.on_window_closed(|cx, _| {
            if cx.windows().is_empty() {
                cx.quit()
            }
        })
        .detach();
        let bounds = Bounds::centered(None, size(px(1260.), px(826.)), cx);
        let window = cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                app_id: Some(
                    if mode == Mode::Normal {
                        "spotify-gpui"
                    } else {
                        "spotify-gpui-demo"
                    }
                    .into(),
                ),
                window_min_size: Some(size(px(360.), px(160.))),
                titlebar: None,
                ..Default::default()
            },
            move |window, cx| {
                window.set_window_title("spotify-gpui");
                let initial = restore
                    .and_then(|task| task.join().ok())
                    .unwrap_or_default();
                cx.new(|cx| Music::new(mode, start, launch, initial, window, cx))
            },
        );
        if let Err(e) = window {
            crate::launch::window_failed(e);
        }
        cx.activate(true);
    });
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Panel {
    Queue,
    NowPlaying,
    Lyrics,
    Devices,
}

struct Music {
    focus: FocusHandle,
    mode: Mode,
    prefs: Preferences,
    lyrics: lyrics::Lyrics,
    db: Option<crate::storage_writer::Writer>,
    connection: Connection,
    shell: Option<Shell>,
    input: Entity<TextInput>,
    filter_input: Entity<TextInput>,
    client_id: Entity<TextInput>,
    title_input: Entity<TextInput>,
    details_input: Entity<TextInput>,
    query: String,
    filter: Option<String>,
    sort: Sort,
    debounce: Option<Task<()>>,
    remote_results: Vec<Media>,
    clock: Option<Task<()>>,
    last_poll: Instant,
    recording: Option<(Command, Option<usize>)>,
    toast: Option<String>,
    toast_timer: Option<Task<()>>,
    undo: Option<Undo>,
    dialog: Option<Dialog>,
    marked: BTreeSet<usize>,
    anchor: usize,
    previous: Vec<Media>,
    home_scroll: ScrollHandle,
    startup: Option<Duration>,
    search_time: Option<Duration>,
    settings_tab: usize,
    frame_sample: Option<String>,

    catalog: Catalog,
    art: Artwork,
    player: Playback,
    page: Page,
    rows: Arc<Vec<Media>>,
    selected: usize,
    history: Vec<Visit>,
    forward: Vec<Visit>,
    panel: Option<Panel>,

    before_mini: Option<Size<Pixels>>,
    retile: bool,
    switching: bool,
    width: f32,
    drag: Option<controls::Slide>,
    list: UniformListScrollHandle,
    queue: Vec<Media>,
    started: Instant,
    first_frame: bool,
    frame_count: usize,
    bench_started: Option<Instant>,
}

impl Music {
    fn new(
        mode: Mode,
        started: Instant,
        launch: Launch,
        initial: InitialState,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        let normal = mode == Mode::Normal;
        let InitialState {
            db,
            prefs,
            session,
            catalog,
        } = initial;
        let input = cx.new(|cx| TextInput::new("Search music or paste a Spotify link", cx));
        let filter_input = cx.new(|cx| TextInput::new("Filter this list", cx));
        let client_id = cx.new(|cx| TextInput::new("Spotify client ID", cx));
        if normal
            && let Ok(id) = std::env::var("SPOTIFY_CLIENT_ID")
            && id.len() == 32
            && id.bytes().all(|b| b.is_ascii_hexdigit())
        {
            client_id.update(cx, |field, cx| field.set(&id, cx));
        }
        cx.subscribe(&input, |this, field, _: &input::Changed, cx| {
            this.query = field.read(cx).value().to_owned();
            this.selected = 0;
            this.list.scroll_to_item(0, ScrollStrategy::Top);
            this.start_search(cx);
        })
        .detach();
        cx.subscribe(&filter_input, |this, field, _: &input::Changed, cx| {
            this.filter = Some(field.read(cx).value().to_owned());
            this.selected = 0;
            this.update_rows();
            this.list.scroll_to_item(0, ScrollStrategy::Top);
            cx.notify();
        })
        .detach();
        let mut this = Self {
            focus,
            mode,
            catalog,
            prefs,
            lyrics: if normal {
                lyrics::Lyrics::default()
            } else {
                lyrics::Lyrics::demo()
            },
            db: db.map(crate::storage_writer::Writer::start),
            connection: Connection::default(),
            shell: None,
            input,
            filter_input,
            client_id,
            title_input: cx.new(|cx| TextInput::new("Playlist name", cx)),
            details_input: cx.new(|cx| TextInput::new("Description (optional)", cx)),
            query: String::new(),
            filter: None,
            sort: Sort::Original,
            debounce: None,
            remote_results: vec![],
            clock: None,
            last_poll: Instant::now(),
            recording: None,
            toast: None,
            toast_timer: None,
            undo: None,
            dialog: None,
            marked: BTreeSet::new(),
            anchor: 0,
            previous: vec![],
            home_scroll: ScrollHandle::new(),
            startup: None,
            search_time: None,
            settings_tab: 0,
            frame_sample: None,
            art: Artwork::default(),
            player: Playback::default(),
            page: Page::Home,
            rows: Arc::default(),
            selected: 0,
            history: vec![],
            forward: vec![],
            panel: None,
            before_mini: None,
            retile: false,
            switching: false,
            width: 1260.,
            drag: None,
            list: UniformListScrollHandle::new(),
            queue: session.lineup,
            started,
            first_frame: true,
            frame_count: 0,
            bench_started: None,
        };
        if normal {
            if let Launch::Primary(shell, requests) = launch {
                this.shell = Some(shell);
                cx.spawn_in(window, async move |this, cx| {
                    while let Ok(action) = requests.recv().await {
                        if this
                            .update_in(cx, |this, window, cx| this.shell_action(action, window, cx))
                            .is_err()
                        {
                            break;
                        }
                    }
                })
                .detach();
            }
            this.attach(cx);
            if this.db.is_none() {
                this.notice(
                    "Local storage unavailable. Settings will last for this session.",
                    cx,
                );
            }
            if this.prefs.remember_session {
                this.show(
                    Visit {
                        page: session.page,
                        selected: session.selected,
                        offset: session.offset,
                        query: session.query,
                        ..Default::default()
                    },
                    cx,
                )
            }
        } else {
            if let Mode::Demo(theme) = mode {
                this.prefs.theme = theme;
            }
            this.catalog = demo::collection();
            this.art = Artwork::demo();
            this.queue = this.catalog.list(&Page::Recent).to_vec();
            this.prefs.pins = vec![
                "demo:playlist:0".into(),
                "demo:playlist:1".into(),
                "demo:playlist:2".into(),
            ];
            this.player = Playback {
                backend: Backend::Demo,
                item: Some(this.queue.remove(0)),
                device: "Demo player".into(),
                volume: Some(65),
                progress: 49000,
                ..Default::default()
            };
        }
        cx.on_release(|this, _| this.persist()).detach();
        this
    }

    fn save(&self) {
        if let Some(db) = &self.db
            && db.save(&self.prefs).is_err()
        {
            eprintln!("Could not save preferences.");
        }
    }

    fn persist(&self) {
        self.save();
        if self
            .connection
            .profile
            .as_ref()
            .is_some_and(|profile| !profile.saved)
        {
            if let Some(db) = &self.db {
                let _ = db.clear();
            }
            return;
        }
        if let Some(db) = &self.db
            && self.prefs.remember_session
            && !self.connection.logging_out
        {
            let visit = self.visit();
            let state = Session {
                page: visit.page,
                selected: visit.selected,
                query: visit.query,
                offset: visit.offset,
                lineup: self.queue.clone(),
                collection: self.collection_item(),
            };
            if db.save_session(&state).is_err() {
                eprintln!("Could not save navigation.");
            }
        }
    }

    fn notice(&mut self, message: impl Into<String>, cx: &mut Context<Self>) {
        self.toast = Some(message.into());
        self.toast_timer = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_secs(6)).await;
            let _ = this.update(cx, |this, cx| {
                this.toast = None;
                cx.notify();
            });
        }));
        cx.notify();
    }

    fn left_width(&self) -> f32 {
        if self.prefs.sidebar && self.width > 820. && (self.panel.is_none() || self.width > 1050.) {
            self.prefs.left_width.clamp(178., 332.)
        } else {
            62.
        }
    }
    fn right_width(&self) -> f32 {
        if self.width < 740. {
            self.width - 16.
        } else {
            self.prefs
                .right_width
                .clamp(226., 420.)
                .min(self.width - self.left_width() - 360.)
        }
    }
    fn center_width(&self) -> f32 {
        self.width
            - self.left_width()
            - 22.
            - if self.panel.is_some() && self.width >= 740. {
                self.right_width() + 6.
            } else {
                0.
            }
    }
    fn measure(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.mode != Mode::Benchmark
            && let Some(start) = self.bench_started
        {
            self.frame_count += 1;
            if start.elapsed() < Duration::from_secs(2) {
                window.request_animation_frame();
            } else {
                let fps = self.frame_count as f64 / start.elapsed().as_secs_f64();
                self.frame_sample = Some(format!("{fps:.1} FPS · {:.2} ms/frame", 1000. / fps));
                self.bench_started = None;
            }
        }
        if self.first_frame {
            self.first_frame = false;
            let start = self.started;
            let this = cx.entity().downgrade();
            window.on_next_frame(move |win, cx| {
                let _ = this.update(cx, |this, cx| {
                    let elapsed = start.elapsed();
                    this.startup = Some(elapsed);
                    if std::env::var_os("SPOTIFY_GPUI_TIMING").is_some() {
                        println!("first_frame_callback_us={}", elapsed.as_micros());
                    }
                    if this.prefs.compact && this.before_mini.is_none() {
                        this.prefs.compact = false;
                        this.mini(win, cx);
                    }
                    if this.mode == Mode::Benchmark {
                        benchmark::start(this, win, cx);
                    }
                });
            });
        }
    }
}

impl Render for Music {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.measure(window, cx);
        self.width = window.viewport_size().width.into();
        let p = self.prefs.theme.colors();
        let side = self.left_width();
        let wide = side > 62.;
        let narrow = self.width < 740. && self.panel.is_some();
        let content = self.center_width();
        let tiling = frame::client_frame(window);
        let framed = tiling.is_some();
        let root = col()
            .id("app")
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key))
            .on_mouse_move(cx.listener(Self::drag_move))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::drag_end))
            .size_full()
            .overflow_hidden()
            .font_family("Noto Sans")
            .text_color(p.ink)
            .bg(p.base);
        let root = if self.lyrics.expanded {
            root.child(self.lyrics_view(true, window, p, cx))
                .child(self.footer(p, cx))
        } else if self.prefs.compact {
            root.child(self.mini_view(window, p, cx))
        } else {
            root.child(self.header(framed, p, cx))
                .child(
                    row()
                        .flex_1()
                        .min_h_0()
                        .items_stretch()
                        .px(px(8.))
                        .when(!narrow, |v| {
                            v.child(self.sidebar_view(wide, side, p, cx))
                                .when(wide, |v| v.child(self.resize_bar(false, p, cx)))
                                .when(!wide, |v| v.child(div().w(px(6.)).flex_shrink_0()))
                                .child(
                                    col()
                                        .flex_1()
                                        .rounded(px(11.))
                                        .overflow_hidden()
                                        .bg(p.panel)
                                        .child(match self.page {
                                            Page::Home => {
                                                self.home(content, p, cx).into_any_element()
                                            }
                                            Page::Settings => {
                                                self.settings(p, cx).into_any_element()
                                            }
                                            _ => self.collection(p, cx).into_any_element(),
                                        }),
                                )
                        })
                        .when_some(self.panel, |v, panel| {
                            v.when(!narrow, |v| v.child(self.resize_bar(true, p, cx)))
                                .child(self.panel_view(panel, window, p, cx))
                        }),
                )
                .child(self.footer(p, cx))
        };
        root.when_some(self.toast.as_ref(), |v, message| {
            v.child(
                row()
                    .absolute()
                    .bottom(px(92.))
                    .left(px(24.))
                    .max_w(px((self.width - 48.).min(810.)))
                    .p_3()
                    .gap_3()
                    .rounded(px(10.))
                    .shadow_lg()
                    .bg(p.ink)
                    .child(label(message.clone(), 14., p.base).min_w_0())
                    .when(self.undo.is_some(), |v| {
                        v.child(
                            button("undo", "Undo", p, true)
                                .on_click(cx.listener(|this, _, _, cx| this.undo(cx))),
                        )
                    })
                    .child(
                        icon_button("dismiss-toast", "close", p.base).on_click(cx.listener(
                            |this, _, _, cx| {
                                this.toast = None;
                                cx.notify()
                            },
                        )),
                    ),
            )
        })
        .when_some(self.dialog.as_ref(), |v, dialog| {
            v.child(self.dialog_view(dialog, p, cx))
        })
        // The full view has a header to drag; the mini player and expanded
        // lyrics get a thin strip along the top instead.
        .when(
            framed && (self.lyrics.expanded || self.prefs.compact),
            |v| {
                v.child(frame::title_bar(
                    div().absolute().top_0().left_0().w_full().h(px(18.)),
                ))
            },
        )
        .when_some(tiling, |v, tiling| v.children(frame::resize_grips(tiling)))
    }
}
