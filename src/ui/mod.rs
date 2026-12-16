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
    Demo,
    Benchmark,
}

pub fn run(mode: Mode) {
    let start = Instant::now();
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
                cx.new(|cx| Music::new(mode, start, window, cx))
            },
        );
        if let Err(e) = window {
            eprintln!("Could not open window: {e}");
            cx.quit();
        }
        cx.activate(true);
    });
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Panel {
    Queue,
    NowPlaying,
    Lyrics,
}

struct Music {
    focus: FocusHandle,
    mode: Mode,
    theme: Theme,
    catalog: Catalog,
    art: Artwork,
    player: Playback,
    page: Page,
    rows: Vec<Media>,
    selected: usize,
    history: Vec<Page>,
    forward: Vec<Page>,
    panel: Option<Panel>,
    sidebar: bool,
    width: f32,
    list: UniformListScrollHandle,
    queue: Vec<Media>,
    started: Instant,
    first_frame: bool,
    frame_count: usize,
    bench_started: Option<Instant>,
}

impl Music {
    fn new(mode: Mode, started: Instant, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        let (catalog, art, player, queue) = if mode != Mode::Normal {
            let catalog = demo::collection();
            let mut queue = catalog.list(&Page::Recent).to_vec();
            let item = queue.remove(0);
            (
                catalog,
                Artwork::demo(),
                Playback {
                    backend: Backend::Demo,
                    item: Some(item),
                    device: "Demo player".into(),
                    volume: Some(65),
                    progress: 49000,
                    ..Default::default()
                },
                queue,
            )
        } else {
            (
                Catalog::default(),
                Artwork::default(),
                Playback::default(),
                vec![],
            )
        };
        Self {
            focus,
            mode,
            theme: Theme::default(),
            catalog,
            art,
            player,
            page: Page::Home,
            rows: vec![],
            selected: 0,
            history: vec![],
            forward: vec![],
            panel: None,
            sidebar: true,
            width: 1260.,
            list: UniformListScrollHandle::new(),
            queue,
            started,
            first_frame: true,
            frame_count: 0,
            bench_started: None,
        }
    }

    fn go(&mut self, page: Page, cx: &mut Context<Self>) {
        if self.page != page {
            self.history.push(self.page.clone());
            self.forward.clear();
            self.show(page);
        }
        cx.notify();
    }
    fn show(&mut self, page: Page) {
        self.rows = if page == Page::Queue {
            self.queue.clone()
        } else {
            self.catalog.list(&page).to_vec()
        };
        self.selected = 0;
        self.page = page;
        self.list = UniformListScrollHandle::new();
    }
    fn back(&mut self, reverse: bool, cx: &mut Context<Self>) {
        let dest = if reverse {
            self.forward.pop()
        } else {
            self.history.pop()
        };
        if let Some(page) = dest {
            if reverse {
                self.history.push(self.page.clone())
            } else {
                self.forward.push(self.page.clone())
            }
            self.show(page);
            cx.notify();
        }
    }
    fn open(&mut self, item: Media, cx: &mut Context<Self>) {
        if item.kind == Kind::Track {
            self.control(Control::Play(item), cx)
        } else {
            self.go(Page::Open(item.uri.clone()), cx)
        }
    }
    fn control(&mut self, action: Control, cx: &mut Context<Self>) {
        if self.mode == Mode::Normal {
            self.go(Page::Settings, cx);
            return;
        }
        let s = &mut self.player;
        s.progress = s.position();
        s.observed = Instant::now();
        match action {
            Control::Context(_, _) | Control::Sequence(_) => return,
            Control::Play(item) => {
                s.item = Some(item);
                s.playing = true;
                s.progress = 0;
            }
            Control::Toggle => s.playing = !s.playing,
            Control::Next if !self.queue.is_empty() => {
                s.item = Some(self.queue.remove(0));
                s.progress = 0;
                s.playing = true;
            }
            Control::Next => s.playing = false,
            Control::Previous => s.progress = 0,
            Control::Seek(ms) => s.progress = ms.min(s.duration()),
            Control::Volume(volume) => s.volume = Some(volume),
            Control::Shuffle => s.shuffle = !s.shuffle,
            Control::Repeat => s.repeat = if s.repeat == "off" { "context" } else { "off" }.into(),
        }
        cx.notify()
    }
    fn toggle(&mut self, panel: Panel, cx: &mut Context<Self>) {
        self.panel = if self.panel == Some(panel) {
            None
        } else {
            Some(panel)
        };
        cx.notify()
    }
    fn key(&mut self, e: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        match e.keystroke.key.as_str() {
            "space" => self.control(Control::Toggle, cx),
            "j" | "down" => {
                self.selected = (self.selected + 1).min(self.rows.len().saturating_sub(1));
                self.list
                    .scroll_to_item(self.selected, ScrollStrategy::Nearest);
                cx.notify();
            }
            "k" | "up" => {
                self.selected = self.selected.saturating_sub(1);
                self.list
                    .scroll_to_item(self.selected, ScrollStrategy::Nearest);
                cx.notify();
            }
            "enter" => {
                if let Some(item) = self.rows.get(self.selected) {
                    self.open(item.clone(), cx)
                }
            }
            "escape" => {
                self.panel = None;
                cx.notify();
            }
            "w" if e.keystroke.modifiers.control => window.remove_window(),
            _ => {}
        }
    }

    fn measure(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.first_frame {
            self.first_frame = false;
            let start = self.started;
            let this = cx.entity().downgrade();
            window.on_next_frame(move |_, cx| {
                let _ = this.update(cx, |this, cx| {
                    if this.mode == Mode::Benchmark {
                        println!(
                            "first_frame_callback_ms={:.2}",
                            start.elapsed().as_secs_f64() * 1000.
                        );
                        let rows = catalog::synthetic(100_000);
                        this.catalog.insert(Page::Liked, rows);
                        let mut samples = vec![];
                        for q in [
                            "northern",
                            "north lig",
                            "lights 056",
                            "99999",
                            "session 133",
                            "missing title",
                            "enble 20",
                        ] {
                            let start = Instant::now();
                            std::hint::black_box(this.catalog.search(q));
                            samples.push(start.elapsed().as_micros());
                        }
                        println!("search_100k_us={samples:?}");
                        this.go(Page::Liked, cx);
                    }
                });
            });
        } else if self.mode == Mode::Benchmark && self.page == Page::Liked {
            let start = *self.bench_started.get_or_insert_with(Instant::now);
            if self.frame_count == 300 || start.elapsed() > Duration::from_secs(12) {
                println!(
                    "list_frames={} fps={:.1}",
                    self.frame_count,
                    self.frame_count as f64 / start.elapsed().as_secs_f64()
                );
                window.remove_window();
            } else {
                self.frame_count += 1;
                self.list
                    .scroll_to_item(self.frame_count * 3, ScrollStrategy::Top);
                window.request_animation_frame();
            }
        }
    }
}

impl Render for Music {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.measure(window, cx);
        self.width = window.viewport_size().width.into();
        let p = self.theme.colors();
        let sidebar =
            self.sidebar && self.width > 820. && (self.panel.is_none() || self.width > 1050.);
        let side = if sidebar { 224. } else { 62. };
        let content = self.width - side - if self.panel.is_some() { 278. } else { 0. };
        col()
            .id("app")
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key))
            .size_full()
            .overflow_hidden()
            .font_family("Ubuntu Sans")
            .text_color(p.ink)
            .bg(p.base)
            .child(self.header(p, cx))
            .child(
                row()
                    .flex_1()
                    .min_h_0()
                    .items_stretch()
                    .gap(px(6.))
                    .px(px(8.))
                    .child(self.sidebar_view(sidebar, side, p, cx))
                    .child(
                        col()
                            .flex_1()
                            .rounded(px(11.))
                            .overflow_hidden()
                            .bg(p.panel)
                            .child(if self.page == Page::Home {
                                self.home(content, p, cx).into_any_element()
                            } else {
                                self.collection(p, cx).into_any_element()
                            }),
                    )
                    .when_some(self.panel, |v, panel| {
                        v.child(self.panel_view(panel, p, cx))
                    }),
            )
            .child(self.footer(p, cx))
    }
}
