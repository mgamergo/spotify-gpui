use super::*;
use crate::catalog::time;
use std::{cell::Cell, rc::Rc};

#[derive(Copy, Clone, PartialEq)]
pub(super) enum Drag {
    Progress,
    Volume,
    Left,
    Right,
}
#[derive(Copy, Clone)]
pub(super) struct Slide {
    kind: Drag,
    left: f32,
    width: f32,
    fraction: f32,
}

impl Slide {
    fn update(&mut self, x: f32) {
        self.fraction = ((x - self.left) / self.width.max(1.)).clamp(0., 1.);
    }
}
impl Music {
    pub(super) fn resize_bar(
        &self,
        right: bool,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let kind = if right { Drag::Right } else { Drag::Left };
        div()
            .id(if right { "resize-right" } else { "resize-left" })
            .w(px(6.))
            .flex_shrink_0()
            .cursor_col_resize()
            .hover(move |s| s.bg(p.accent.opacity(0.4)))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _, _, _| {
                    this.drag = Some(Slide {
                        kind,
                        left: 0.,
                        width: 1.,
                        fraction: 0.,
                    });
                }),
            )
    }
    pub(super) fn drag_move(
        &mut self,
        event: &MouseMoveEvent,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(slide) = &mut self.drag {
            if event.pressed_button != Some(MouseButton::Left) {
                self.drag = None;
                return;
            }
            let x: f32 = event.position.x.into();
            match slide.kind {
                Drag::Left => self.prefs.left_width = (x - 11.).clamp(178., 332.),
                Drag::Right => self.prefs.right_width = (self.width - x - 11.).clamp(226., 420.),
                _ => slide.update(x),
            }
            cx.notify();
        }
    }
    pub(super) fn drag_end(
        &mut self,
        event: &MouseUpEvent,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(mut slide) = self.drag.take() {
            slide.update(event.position.x.into());
            match slide.kind {
                Drag::Progress => self.control(
                    Control::Seek((slide.fraction * self.player.duration() as f32).round() as u64),
                    cx,
                ),
                Drag::Volume => {
                    self.control(Control::Volume((slide.fraction * 100.).round() as u8), cx)
                }
                Drag::Left | Drag::Right => self.save(),
            }
            cx.notify();
        }
    }
    fn slider(&self, kind: Drag, ratio: f32, p: Palette, cx: &mut Context<Self>) -> Stateful<Div> {
        let bounds = Rc::new(Cell::new(Bounds::<Pixels>::default()));
        let track = bounds.clone();
        let seek = kind == Drag::Progress;
        let drag = self.drag.filter(|s| s.kind == kind);
        let fraction = drag.map_or(ratio, |s| s.fraction).clamp(0., 1.);
        let enabled = if seek {
            self.player.duration() > 0 && self.player.permits(&Control::Seek(0))
        } else {
            self.player.permits(&Control::Volume(0))
        };
        row()
            .relative()
            .id(if seek { "song-seek" } else { "song-volume" })
            .h(px(17.))
            .when(seek, |v| v.flex_1().min_w(px(25.)))
            .when(!seek, |v| v.w(px(72.)).flex_shrink_0())
            .when(!enabled, |v| v.opacity(0.45))
            .when(enabled, |v| {
                v.cursor_pointer().on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                        let area = bounds.get();
                        let mut drag = Slide {
                            kind,
                            left: area.left().into(),
                            width: area.size.width.into(),
                            fraction: 0.,
                        };
                        drag.update(event.position.x.into());
                        this.drag = Some(drag);
                        cx.notify();
                    }),
                )
            })
            .child(
                canvas(move |area, _, _| track.set(area), |_, _, _, _| {})
                    .absolute()
                    .size_full(),
            )
            .child(
                div()
                    .w_full()
                    .h(px(if drag.is_some() { 6. } else { 4. }))
                    .rounded_full()
                    .bg(p.sub.opacity(0.21))
                    .child(div().h_full().rounded_full().w(relative(fraction)).bg(
                        if seek || drag.is_some() {
                            p.accent
                        } else {
                            p.ink
                        },
                    )),
            )
    }

    fn progress(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        let duration = self.player.duration();
        let position = self
            .drag
            .filter(|slide| slide.kind == Drag::Progress)
            .map_or(self.player.position(), |s| {
                (s.fraction * duration as f32) as u64
            });
        row()
            .w_full()
            .gap_2()
            .child(label(time(position), 11., p.sub).w(px(38.)).text_right())
            .child(self.slider(
                Drag::Progress,
                position as f32 / duration.max(1) as f32,
                p,
                cx,
            ))
            .child(label(time(duration), 11., p.sub).w(px(38.)))
    }

    fn play_buttons(&self, full: bool, p: Palette, cx: &mut Context<Self>) -> Div {
        row()
            .gap(px(if full { 11. } else { 5. }))
            .flex_shrink_0()
            .when(full, |v| {
                v.child(
                    icon_button(
                        "shuffle",
                        "shuffle",
                        if self.player.shuffle {
                            p.accent
                        } else {
                            p.faint
                        },
                    )
                    .tooltip(Command::Shuffle.hint(cx))
                    .when(!self.player.permits(&Control::Shuffle), |v| v.opacity(0.35))
                    .on_click(cx.listener(|this, _, _, cx| this.control(Control::Shuffle, cx))),
                )
            })
            .child(
                icon_button("prev", "prev", p.ink)
                    .tooltip(Command::Previous.hint(cx))
                    .when(!self.player.accepts_input(&Control::Previous), |v| {
                        v.opacity(0.35)
                    })
                    .on_click(cx.listener(|this, _, _, cx| this.control(Control::Previous, cx))),
            )
            .child(
                center()
                    .id("play")
                    .size(px(38.))
                    .rounded_full()
                    .bg(p.ink)
                    .cursor_pointer()
                    .hover(move |v| v.bg(p.accent))
                    .child(icon(
                        if self.player.playing { "pause" } else { "play" },
                        19.,
                        p.base,
                    ))
                    .tooltip(Command::Toggle.hint(cx))
                    .when(!self.player.permits(&Control::Toggle), |v| v.opacity(0.35))
                    .on_click(cx.listener(|this, _, _, cx| this.control(Control::Toggle, cx))),
            )
            .child(
                icon_button("next", "next", p.ink)
                    .tooltip(Command::Next.hint(cx))
                    .when(!self.player.permits(&Control::Next), |v| v.opacity(0.35))
                    .on_click(cx.listener(|this, _, _, cx| this.control(Control::Next, cx))),
            )
            .when(full, |v| {
                v.child(
                    icon_button(
                        "repeat",
                        "repeat",
                        if self.player.repeat != "off" {
                            p.accent
                        } else {
                            p.faint
                        },
                    )
                    .when(self.player.repeat == "track", |v| {
                        v.child(label("1", 10., p.accent).absolute().right_0().top_0())
                    })
                    .tooltip(Command::Repeat.hint(cx))
                    .when(!self.player.permits(&Control::Repeat), |v| v.opacity(0.35))
                    .on_click(cx.listener(|this, _, _, cx| this.control(Control::Repeat, cx))),
                )
            })
    }

    fn now(&self, wide: bool, side: f32, p: Palette, cx: &mut Context<Self>) -> Stateful<Div> {
        let pending = self
            .connection
            .requested
            .as_ref()
            .and_then(Control::selection);
        let item = self.player.item.as_ref().or(pending);
        let title = item.map_or_else(|| "Nothing playing".into(), |i| i.title.clone());
        let subtitle = match &self.player.item {
            Some(current) => current.artist.clone(),
            None if pending.is_some() => "Choose a player".into(),
            None => "Choose a track".into(),
        };
        row()
            .id("now")
            .gap_3()
            .min_w_0()
            .cursor_pointer()
            .overflow_hidden()
            .child(
                self.art
                    .view(item.map_or("", |i| i.image.as_str()), side, p),
            )
            .when(wide, |v| {
                v.child(
                    col()
                        .flex_1()
                        .gap(px(2.))
                        .child(bold(title, 14., p.ink))
                        .child(label(subtitle, 12., p.sub)),
                )
            })
            .on_click(cx.listener(|this, _, window, cx| {
                if this.prefs.compact {
                    this.mini(window, cx);
                }
                if this.player.item.is_some() {
                    this.toggle(Panel::NowPlaying, cx)
                } else if this.panel != Some(Panel::Devices) {
                    this.toggle(Panel::Devices, cx)
                }
            }))
    }
    fn like_button(&self, p: Palette, cx: &mut Context<Self>) -> Stateful<Div> {
        let liked = self
            .player
            .item
            .as_ref()
            .is_some_and(|i| self.catalog.liked(&i.uri));
        icon_button(
            "now-like",
            if liked { "liked" } else { "heart" },
            if liked { p.accent } else { p.sub },
        )
        .tooltip(Command::Like.hint(cx))
        .on_click(cx.listener(|this, _, _, cx| {
            if let Some(item) = this.player.item.clone() {
                this.like(item, cx)
            }
        }))
    }

    pub(super) fn footer(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        let full = self.width > 780.;
        let small = self.width < 580.;
        row()
            .h(px(88.))
            .w_full()
            .px(px(if small { 10. } else { 20. }))
            .gap(px(if small { 6. } else { 15. }))
            .flex_shrink_0()
            .justify_between()
            .child(
                row()
                    .gap_2()
                    .min_w_0()
                    .when(full, |v| v.w(relative(0.27)))
                    .when(!full, |v| v.w(px(if small { 44. } else { 68. })))
                    .child(
                        self.now(full, if small { 42. } else { 53. }, p, cx)
                            .flex_1(),
                    )
                    .when(
                        self.can_edit() && self.width > 1000. && self.player.item.is_some(),
                        |v| v.child(self.like_button(p, cx)),
                    ),
            )
            .child(
                col()
                    .flex_1()
                    .items_center()
                    .max_w(px(590.))
                    .gap(px(3.))
                    .child(self.play_buttons(self.width > 520., p, cx))
                    .child(self.progress(p, cx)),
            )
            .child(
                row()
                    .justify_end()
                    .gap(px(if small { 0. } else { 3. }))
                    .when(full, |v| v.w(relative(0.27)))
                    .when(!full, |v| v.flex_shrink_0())
                    .when(!small, |v| {
                        v.child(self.toggle_button(Panel::Lyrics, "lyrics", "mic", p, cx))
                    })
                    .child(self.toggle_button(Panel::Queue, "queue", "queue", p, cx))
                    .when(!small, |v| {
                        v.child(self.toggle_button(Panel::Devices, "devices", "devices", p, cx))
                    })
                    .when(full, |v| {
                        v.child(
                            icon_button(
                                "volume",
                                if self.player.volume == Some(0) {
                                    "mute"
                                } else {
                                    "volume"
                                },
                                p.sub,
                            )
                            .tooltip(Command::Mute.hint(cx))
                            .on_click(cx.listener(|this, _, _, cx| this.mute(cx))),
                        )
                        .child(self.slider(
                            Drag::Volume,
                            f32::from(self.player.volume.unwrap_or(0)) / 100.,
                            p,
                            cx,
                        ))
                    })
                    .child(
                        icon_button("mini", "mini", p.sub)
                            .tooltip(Command::Mini.hint(cx))
                            .on_click(cx.listener(|this, _, window, cx| this.mini(window, cx))),
                    ),
            )
    }
    fn toggle_button(
        &self,
        panel: Panel,
        id: &'static str,
        glyph: &str,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        icon_button(
            id,
            glyph,
            if self.panel == Some(panel) {
                p.accent
            } else {
                p.sub
            },
        )
        .tooltip(
            match panel {
                Panel::Queue => Command::Queue,
                Panel::Lyrics => Command::Lyrics,
                Panel::Devices => Command::Devices,
                Panel::NowPlaying => Command::NowPlaying,
            }
            .hint(cx),
        )
        .on_click(cx.listener(move |this, _, _, cx| this.toggle(panel, cx)))
    }
    pub(super) fn mini_view(&self, window: &Window, p: Palette, cx: &mut Context<Self>) -> Div {
        let height: f32 = window.viewport_size().height.into();
        let large = height >= 370.;
        let cover = (height - 205.).min(self.width - 44.).clamp(128., 470.);
        col()
            .size_full()
            .items_center()
            .justify_center()
            .bg(p.panel)
            .child(
                col()
                    .w_full()
                    .max_w(px(550.))
                    .p(px(if large { 19. } else { 11. }))
                    .gap(px(if large { 12. } else { 4. }))
                    .when(large, |v| {
                        v.child(center().w_full().child(self.art.view(
                            self.player.item.as_ref().map_or("", |i| i.image.as_str()),
                            cover,
                            p,
                        )))
                    })
                    .child(
                        row()
                            .w_full()
                            .gap_2()
                            .child(self.now(true, if large { 0. } else { 50. }, p, cx).flex_1())
                            .when(self.player.item.is_some() && self.can_edit(), |v| {
                                v.child(self.like_button(p, cx))
                            })
                            .child(
                                icon_button("expand", "expand", p.sub)
                                    .tooltip(Command::Mini.hint(cx))
                                    .on_click(
                                        cx.listener(|this, _, window, cx| this.mini(window, cx)),
                                    ),
                            )
                            .child(
                                icon_button("mini-close", "close", p.sub)
                                    .tooltip(Command::Quit.hint(cx))
                                    .on_click(|_, window, _| window.remove_window()),
                            ),
                    )
                    .child(center().w_full().child(self.play_buttons(true, p, cx)))
                    .child(self.progress(p, cx)),
            )
    }
}
