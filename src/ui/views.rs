use super::*;
use crate::catalog::time;

impl Music {
    pub(super) fn header(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        row()
            .h(px(62.))
            .flex_shrink_0()
            .px(px(17.))
            .gap_2()
            .child(
                row()
                    .gap_2()
                    .w(px(if self.width > 850. { 201. } else { 36. }))
                    .child(
                        center()
                            .size(px(31.))
                            .rounded(px(10.))
                            .bg(p.accent)
                            .child(icon("wave", 20., p.contrast)),
                    )
                    .when(self.width > 850., |v| {
                        v.child(bold("spotify-gpui", 17., p.ink))
                    }),
            )
            .child(
                icon_button(
                    "go-back",
                    "left",
                    if self.history.is_empty() {
                        p.faint
                    } else {
                        p.ink
                    },
                )
                .on_click(cx.listener(|this, _, _, cx| this.back(false, cx))),
            )
            .child(
                icon_button(
                    "go-fwd",
                    "right",
                    if self.forward.is_empty() {
                        p.faint
                    } else {
                        p.ink
                    },
                )
                .on_click(cx.listener(|this, _, _, cx| this.back(true, cx))),
            )
            .child(
                row()
                    .id("search")
                    .ml(px(7.))
                    .bg(p.raised)
                    .rounded_full()
                    .px_4()
                    .gap_2()
                    .flex_1()
                    .min_w_0()
                    .max_w(px(430.))
                    .h(px(38.))
                    .cursor_pointer()
                    .child(icon("search", 17., p.sub))
                    .child(label("Search music", 14., p.sub).flex_1())
                    .child(
                        label("Ctrl  K", 11., p.faint)
                            .border_1()
                            .border_color(p.rule)
                            .rounded(px(5.))
                            .px_1(),
                    )
                    .on_click(cx.listener(|this, _, _, cx| this.go(Page::Search, cx))),
            )
            .child(div().flex_grow(1.))
            .when(self.width > 600., |v| {
                v.child(
                    row()
                        .gap_2()
                        .mr_2()
                        .child(div().size(px(6.)).rounded_full().bg(
                            if self.player.backend == Backend::Offline {
                                p.faint
                            } else {
                                p.accent
                            },
                        ))
                        .child(label(
                            match self.player.backend {
                                Backend::Demo => "Demo mode",
                                Backend::Connect => "Connected",
                                Backend::Desktop => "Spotify desktop",
                                Backend::Offline => "Not connected",
                            },
                            12.,
                            p.sub,
                        )),
                )
            })
            .child(
                icon_button("gear", "settings", p.sub)
                    .on_click(cx.listener(|this, _, _, cx| this.go(Page::Settings, cx))),
            )
            .child(
                icon_button("exit", "close", p.sub).on_click(|_, window, _| window.remove_window()),
            )
    }

    fn nav(
        &self,
        page: Page,
        glyph: &'static str,
        wide: bool,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let active = page == self.page;
        let color = if active { p.accent } else { p.sub };
        row()
            .id(page.label())
            .gap_3()
            .px(px(12.))
            .rounded(px(8.))
            .h(px(39.))
            .flex_shrink_0()
            .cursor_pointer()
            .when(active, |v| v.bg(p.accent.opacity(0.1)))
            .hover(move |v| v.bg(p.raised))
            .child(icon(glyph, 19., color))
            .when(wide, |v| {
                v.child(label(page.label(), 14., color).font_weight(FontWeight::SEMIBOLD))
            })
            .on_click(cx.listener(move |this, _, _, cx| this.go(page.clone(), cx)))
    }

    pub(super) fn sidebar_view(
        &self,
        wide: bool,
        side: f32,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        let mut nav = col()
            .w(px(side))
            .flex_shrink_0()
            .p(px(9.))
            .pt(px(13.))
            .overflow_hidden()
            .bg(p.panel)
            .rounded(px(11.))
            .gap(px(3.));
        for (page, glyph) in [
            (Page::Home, "home"),
            (Page::Discover, "compass"),
            (Page::Liked, "heart"),
            (Page::Recent, "history"),
        ] {
            nav = nav.child(self.nav(page, glyph, wide, p, cx))
        }
        nav = nav.child(div().mx_2().my_2().h(px(1.)).bg(p.rule)).child(
            row()
                .px_1()
                .justify_between()
                .h(px(28.))
                .flex_shrink_0()
                .when(wide, |v| v.child(bold("Your library", 13., p.faint).ml_2()))
                .child(
                    icon_button("collapse", "sidebar", p.faint).on_click(cx.listener(
                        |this, _, _, cx| {
                            this.sidebar = !this.sidebar;
                            cx.notify()
                        },
                    )),
                ),
        );
        for (page, glyph) in [
            (Page::Albums, "album"),
            (Page::Artists, "artist"),
            (Page::Playlists, "playlist"),
        ] {
            nav = nav.child(self.nav(page, glyph, wide, p, cx))
        }
        nav.child(
            col()
                .id("sidebar-scroll")
                .mt_1()
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .children(self.catalog.list(&Page::Playlists).iter().enumerate().map(
                    |(i, item)| {
                        let page = Page::Open(item.uri.clone());
                        row()
                            .id(("side", i))
                            .h(px(52.))
                            .flex_shrink_0()
                            .px(px(if wide { 10. } else { 4. }))
                            .gap_3()
                            .rounded(px(7.))
                            .cursor_pointer()
                            .when(self.page == page, |v| v.bg(p.raised))
                            .hover(move |v| v.bg(p.raised))
                            .child(self.art.view(&item.image, 35., p))
                            .when(wide, |v| {
                                v.child(
                                    col()
                                        .flex_1()
                                        .child(
                                            label(item.title.clone(), 13., p.ink)
                                                .font_weight(FontWeight::MEDIUM),
                                        )
                                        .child(label(item.subtitle(), 12., p.faint)),
                                )
                            })
                            .on_click(cx.listener(move |this, _, _, cx| this.go(page.clone(), cx)))
                    },
                )),
        )
    }

    fn shelf_header(&self, page: Page, p: Palette, cx: &mut Context<Self>) -> Div {
        row()
            .justify_between()
            .h(px(38.))
            .flex_shrink_0()
            .child(bold(page.label(), 21., p.ink))
            .child(
                row()
                    .id(format!("all-{}", page.label()))
                    .cursor_pointer()
                    .child(label("Show all", 12., p.sub))
                    .child(icon("right", 14., p.faint))
                    .on_click(cx.listener(move |this, _, _, cx| this.go(page.clone(), cx))),
            )
    }

    fn record(&self, item: Media, side: f32, p: Palette, cx: &mut Context<Self>) -> Stateful<Div> {
        col()
            .id(item.uri.clone())
            .w(px(side))
            .flex_shrink_0()
            .cursor_pointer()
            .child(self.art.view(&item.image, side, p))
            .child(
                label(item.title.clone(), 14., p.ink)
                    .font_weight(FontWeight::SEMIBOLD)
                    .mt(px(9.)),
            )
            .child(label(item.subtitle(), 12.5, p.sub).mt(px(1.)))
            .on_click(cx.listener(move |this, _, _, cx| this.open(item.clone(), cx)))
    }

    pub(super) fn home(&self, width: f32, p: Palette, cx: &mut Context<Self>) -> Stateful<Div> {
        let gap = 17.;
        let cols = (((width - 40.) / 154.) as usize).clamp(2, 8);
        let side = ((width - 83. - gap * (cols - 1) as f32) / cols as f32).clamp(88., 228.);
        let resume = self
            .player
            .item
            .clone()
            .or_else(|| self.catalog.list(&Page::Recent).first().cloned());
        let mut body = col()
            .id("home-main")
            .size_full()
            .overflow_y_scroll()
            .px(px(26.))
            .pt(px(20.))
            .pb(px(28.));
        let info = resume.as_ref().map_or_else(
            || "Connect your Spotify library".to_string(),
            |item| item.title.clone(),
        );
        let description = resume.as_ref().map_or_else(
            || "Sign in to browse music or use the Spotify desktop player.".to_string(),
            |item| {
                if item.album.is_empty() {
                    item.artist.clone()
                } else {
                    format!("{}  ·  {}", item.artist, item.album)
                }
            },
        );
        let playing = self.player.playing;
        let active = resume.is_some();
        body = body.child(
            row()
                .w_full()
                .gap(px(24.))
                .flex_shrink_0()
                .p(px(22.))
                .rounded(px(14.))
                .bg(linear_gradient(
                    104.,
                    linear_color_stop(p.wash, 0.),
                    linear_color_stop(p.raised, 1.),
                ))
                .when(width > 570., |v| {
                    v.child(if let Some(item) = &resume {
                        self.art.view(&item.image, 139., p)
                    } else {
                        center()
                            .size(px(139.))
                            .rounded(px(14.))
                            .bg(p.accent.opacity(0.13))
                            .child(icon("wave", 75., p.accent))
                    })
                })
                .child(
                    col()
                        .flex_1()
                        .gap(px(3.))
                        .child(row().gap_2().child(icon("wave", 14., p.accent)).child(bold(
                            if active {
                                "Continue listening"
                            } else {
                                "Welcome"
                            },
                            13.,
                            p.accent,
                        )))
                        .child(bold(info, if width > 710. { 32. } else { 23. }, p.ink))
                        .child(label(description, 14., p.sub))
                        .child(
                            row()
                                .mt(px(10.))
                                .gap_3()
                                .child(
                                    center()
                                        .id("resume")
                                        .gap_2()
                                        .h(px(35.))
                                        .px_4()
                                        .rounded_full()
                                        .bg(p.accent)
                                        .cursor_pointer()
                                        .when(active, |v| {
                                            v.child(icon(
                                                if playing { "pause" } else { "play" },
                                                14.,
                                                p.contrast,
                                            ))
                                        })
                                        .child(bold(
                                            if active {
                                                if playing { "Pause" } else { "Play" }
                                            } else {
                                                "Connect Spotify"
                                            },
                                            13.,
                                            p.contrast,
                                        ))
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            if let Some(item) = &resume {
                                                if this.player.same(item) {
                                                    this.control(Control::Toggle, cx)
                                                } else {
                                                    this.open(item.clone(), cx)
                                                }
                                            } else {
                                                this.go(Page::Settings, cx)
                                            }
                                        })),
                                )
                                .when(active, |v| {
                                    v.child(icon_button("resume-queue", "queue", p.ink).on_click(
                                        cx.listener(|this, _, _, cx| this.toggle(Panel::Queue, cx)),
                                    ))
                                }),
                        ),
                ),
        );
        let albums = self.catalog.list(&Page::Albums);
        if !albums.is_empty() {
            body = body
                .child(self.shelf_header(Page::Albums, p, cx).mt(px(18.)))
                .child(
                    row()
                        .gap(px(gap))
                        .items_start()
                        .mt(px(6.))
                        .flex_shrink_0()
                        .children(
                            albums
                                .iter()
                                .take(cols)
                                .map(|item| self.record(item.clone(), side, p, cx)),
                        ),
                );
        }
        let recent = self.catalog.list(&Page::Recent);
        if !recent.is_empty() {
            body = body
                .child(self.shelf_header(Page::Recent, p, cx).mt(px(16.)))
                .children(
                    recent
                        .iter()
                        .take(8)
                        .enumerate()
                        .map(|(ix, item)| self.track_row(ix, item.clone(), false, p, cx)),
                );
        }
        body
    }

    fn track_row(
        &self,
        index: usize,
        item: Media,
        selectable: bool,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let active = self.player.same(&item);
        let liked = self.catalog.liked(&item.uri);
        let like = item.clone();
        row()
            .id(("track", index))
            .w_full()
            .h(px(55.))
            .px(px(10.))
            .gap(px(13.))
            .flex_shrink_0()
            .rounded(px(7.))
            .cursor_pointer()
            .when(selectable && self.selected == index, |v| v.bg(p.raised))
            .hover(move |v| v.bg(p.sub.opacity(0.1)))
            .child(if active {
                center().w(px(20.)).child(icon("wave", 15., p.accent))
            } else {
                label((index + 1).to_string(), 12., p.faint)
                    .text_center()
                    .w(px(20.))
            })
            .child(self.art.view(&item.image, 39., p))
            .child(
                col()
                    .flex_1()
                    .child(
                        label(
                            item.title.clone(),
                            14.,
                            if active { p.accent } else { p.ink },
                        )
                        .font_weight(FontWeight::SEMIBOLD),
                    )
                    .child(label(item.subtitle(), 12., p.sub)),
            )
            .when(self.width > 780., |v| {
                v.child(label(item.album.clone(), 13., p.sub).flex_1().min_w_0())
            })
            .when(item.kind == Kind::Track, |v| {
                v.child(
                    icon_button(
                        ("like", index),
                        if liked { "liked" } else { "heart" },
                        if liked { p.accent } else { p.faint },
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        this.catalog.set_liked(like.clone(), !liked);
                        cx.notify()
                    })),
                )
            })
            .child(
                label(
                    if item.kind == Kind::Track {
                        time(item.duration)
                    } else {
                        item.kind.name().to_owned()
                    },
                    12.,
                    p.faint,
                )
                .w(px(54.))
                .text_right(),
            )
            .on_click(cx.listener(move |this, e: &ClickEvent, _, cx| {
                if selectable {
                    this.selected = index;
                }
                if !selectable || item.kind != Kind::Track || e.click_count() > 1 {
                    this.open(item.clone(), cx)
                }
                cx.notify()
            }))
    }

    pub(super) fn collection(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        let title = match &self.page {
            Page::Open(uri) => self
                .catalog
                .get(uri)
                .map_or("Collection".into(), |i| i.title.clone()),
            other => other.label().into(),
        };
        col()
            .p(px(22.))
            .size_full()
            .child(
                row()
                    .gap_3()
                    .mb_3()
                    .child(bold(title, 28., p.ink))
                    .child(label(format!("{} items", self.rows.len()), 13., p.faint)),
            )
            .child(
                uniform_list(
                    "tracks",
                    self.rows.len(),
                    cx.processor(move |this, range: std::ops::Range<usize>, _, cx| {
                        range
                            .filter_map(|i| {
                                this.rows
                                    .get(i)
                                    .cloned()
                                    .map(|item| this.track_row(i, item, true, p, cx))
                            })
                            .collect::<Vec<_>>()
                    }),
                )
                .track_scroll(&self.list)
                .flex_1()
                .min_h_0(),
            )
    }

    pub(super) fn panel_view(&self, panel: Panel, p: Palette, cx: &mut Context<Self>) -> Div {
        let header = match panel {
            Panel::Queue => "Queue",
            Panel::NowPlaying => "Now playing",
            Panel::Lyrics => "Lyrics",
        };
        col()
            .bg(p.panel)
            .w(px(278.))
            .flex_shrink_0()
            .rounded(px(11.))
            .p(px(14.))
            .gap_3()
            .overflow_hidden()
            .child(
                row()
                    .justify_between()
                    .child(bold(header, 17., p.ink))
                    .child(
                        icon_button("close-panel", "close", p.sub)
                            .on_click(cx.listener(move |this, _, _, cx| this.toggle(panel, cx))),
                    ),
            )
            .when_some(self.player.item.as_ref(), |v, item| {
                v.child(self.art.view(&item.image, 250., p)).child(bold(
                    item.title.clone(),
                    18.,
                    p.ink,
                ))
            })
            .when(panel == Panel::Queue, |v| {
                v.child(
                    col()
                        .id("queue-scroll")
                        .flex_1()
                        .overflow_y_scroll()
                        .children(self.queue.iter().map(|item| {
                            row()
                                .gap_3()
                                .h(px(51.))
                                .flex_shrink_0()
                                .child(self.art.view(&item.image, 36., p))
                                .child(label(item.title.clone(), 13., p.sub))
                        })),
                )
            })
    }

    pub(super) fn footer(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        let item = self.player.item.as_ref();
        let wide = self.width > 760.;
        let duration = self.player.duration();
        let position = self.player.position();
        let fraction = position as f32 / duration.max(1) as f32;
        row()
            .h(px(88.))
            .w_full()
            .px(px(20.))
            .gap_4()
            .flex_shrink_0()
            .justify_between()
            .child(
                row()
                    .id("now")
                    .gap_3()
                    .w(relative(0.28))
                    .overflow_hidden()
                    .cursor_pointer()
                    .child(self.art.view(item.map_or("", |i| i.image.as_str()), 53., p))
                    .when(wide, |v| {
                        v.child(
                            col()
                                .flex_1()
                                .gap(px(2.))
                                .child(bold(
                                    item.map_or("Nothing playing", |i| i.title.as_str())
                                        .to_owned(),
                                    14.,
                                    p.ink,
                                ))
                                .child(label(
                                    item.map_or("Choose a track", |i| i.artist.as_str())
                                        .to_owned(),
                                    12.,
                                    p.sub,
                                )),
                        )
                    })
                    .on_click(cx.listener(|this, _, _, cx| this.toggle(Panel::NowPlaying, cx))),
            )
            .child(
                col()
                    .flex_1()
                    .items_center()
                    .max_w(px(580.))
                    .gap(px(5.))
                    .child(
                        row()
                            .gap_3()
                            .child(
                                icon_button(
                                    "shuffle",
                                    "shuffle",
                                    if self.player.shuffle {
                                        p.accent
                                    } else {
                                        p.faint
                                    },
                                )
                                .on_click(
                                    cx.listener(|this, _, _, cx| {
                                        this.control(Control::Shuffle, cx)
                                    }),
                                ),
                            )
                            .child(icon_button("prev", "prev", p.ink).on_click(
                                cx.listener(|this, _, _, cx| this.control(Control::Previous, cx)),
                            ))
                            .child(
                                center()
                                    .id("play")
                                    .size(px(38.))
                                    .rounded_full()
                                    .bg(p.ink)
                                    .cursor_pointer()
                                    .child(icon(
                                        if self.player.playing { "pause" } else { "play" },
                                        19.,
                                        p.base,
                                    ))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.control(Control::Toggle, cx)
                                    })),
                            )
                            .child(icon_button("next", "next", p.ink).on_click(
                                cx.listener(|this, _, _, cx| this.control(Control::Next, cx)),
                            ))
                            .child(
                                icon_button(
                                    "repeat",
                                    "repeat",
                                    if self.player.repeat != "off" {
                                        p.accent
                                    } else {
                                        p.faint
                                    },
                                )
                                .on_click(
                                    cx.listener(|this, _, _, cx| this.control(Control::Repeat, cx)),
                                ),
                            ),
                    )
                    .child(
                        row()
                            .w_full()
                            .gap_2()
                            .child(label(time(position), 11., p.faint))
                            .child(
                                div().h(px(4.)).flex_1().bg(p.raised).rounded_full().child(
                                    div()
                                        .h_full()
                                        .w(relative(fraction))
                                        .bg(p.accent)
                                        .rounded_full(),
                                ),
                            )
                            .child(label(time(duration), 11., p.faint)),
                    ),
            )
            .child(
                row()
                    .w(relative(0.28))
                    .gap_1()
                    .justify_end()
                    .when(wide, |v| {
                        v.child(
                            icon_button("lyrics", "mic", p.sub).on_click(
                                cx.listener(|this, _, _, cx| this.toggle(Panel::Lyrics, cx)),
                            ),
                        )
                    })
                    .child(
                        icon_button(
                            "queue",
                            "queue",
                            if self.panel == Some(Panel::Queue) {
                                p.accent
                            } else {
                                p.sub
                            },
                        )
                        .on_click(cx.listener(|this, _, _, cx| this.toggle(Panel::Queue, cx))),
                    )
                    .when(wide, |v| {
                        v.child(icon_button("devices", "devices", p.sub))
                            .child(icon_button("volume", "volume", p.sub))
                            .child(
                                div()
                                    .h(px(4.))
                                    .w(px(72.))
                                    .rounded_full()
                                    .bg(p.raised)
                                    .child(
                                        div()
                                            .w(relative(
                                                self.player.volume.unwrap_or(0) as f32 / 100.,
                                            ))
                                            .h_full()
                                            .rounded_full()
                                            .bg(p.ink),
                                    ),
                            )
                    })
                    .child(icon_button("mini", "mini", p.sub)),
            )
    }
}
