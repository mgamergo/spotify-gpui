use super::settings::paragraph;
use super::*;

impl Music {
    pub(super) fn header(&self, framed: bool, p: Palette, cx: &mut Context<Self>) -> Div {
        let control = |child: AnyElement| {
            if framed {
                frame::no_drag(child).into_any_element()
            } else {
                child
            }
        };
        let bar = row()
            .h(px(62.))
            .flex_shrink_0()
            .px(px(if self.width < 520. { 9. } else { 17. }))
            .gap(px(if self.width < 520. { 4. } else { 8. }))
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
            .child(control(
                icon_button(
                    "go-back",
                    "left",
                    if self.history.is_empty() {
                        p.faint
                    } else {
                        p.ink
                    },
                )
                .tooltip(Command::Back.hint(cx))
                .on_click(cx.listener(|this, _, _, cx| this.back(false, cx)))
                .into_any_element(),
            ))
            .child(control(
                icon_button(
                    "go-fwd",
                    "right",
                    if self.forward.is_empty() {
                        p.faint
                    } else {
                        p.ink
                    },
                )
                .tooltip(Command::Forward.hint(cx))
                .on_click(cx.listener(|this, _, _, cx| this.back(true, cx)))
                .into_any_element(),
            ))
            .child(
                row()
                    .id("search")
                    .when(framed, |v| {
                        v.on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    })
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
                    .when(self.page == Page::Search, |v| v.child(self.input.clone()))
                    .when(self.page != Page::Search, |v| {
                        v.child(label("Search music", 14., p.sub).flex_1()).when(
                            self.width > 640.,
                            |v| {
                                v.child(
                                    label(
                                        keyboard::pretty(
                                            Command::Search
                                                .keys(&self.prefs)
                                                .split_whitespace()
                                                .next()
                                                .unwrap_or_default(),
                                        ),
                                        11.,
                                        p.faint,
                                    )
                                    .border_1()
                                    .border_color(p.rule)
                                    .rounded(px(5.))
                                    .px_1(),
                                )
                            },
                        )
                    })
                    .on_click(cx.listener(|this, _, window, cx| {
                        if this.page == Page::Search {
                            this.input.focus_handle(cx).focus(window, cx);
                        } else {
                            this.search(false, window, cx);
                        }
                    })),
            )
            .child(div().ml(auto()))
            .when(self.width > 600., |v| {
                v.child(
                    row()
                        .id("playback-status")
                        .when(framed, |v| {
                            v.on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        })
                        .gap_2()
                        .mr_2()
                        .cursor_pointer()
                        .tooltip(Command::Devices.hint(cx))
                        .on_click(cx.listener(|this, _, _, cx| this.toggle(Panel::Devices, cx)))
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
                                Backend::Offline if self.connection.online => "Choose device",
                                Backend::Offline => "Not connected",
                            },
                            12.,
                            p.sub,
                        )),
                )
            })
            .child(control(
                icon_button("gear", "settings", p.sub)
                    .tooltip(Command::Settings.hint(cx))
                    .on_click(cx.listener(|this, _, _, cx| this.go(Page::Settings, cx)))
                    .into_any_element(),
            ))
            .when(framed, |v| {
                v.child(control(
                    icon_button("minimize", "minus", p.sub)
                        .on_click(|_, window, _| window.minimize_window())
                        .into_any_element(),
                ))
                .child(control(
                    icon_button("maximize", "square", p.sub)
                        .on_click(|_, window, _| window.zoom_window())
                        .into_any_element(),
                ))
            })
            .child(control(
                icon_button("exit", "close", p.sub)
                    .tooltip(Command::Quit.hint(cx))
                    .on_click(|_, window, _| window.remove_window())
                    .into_any_element(),
            ));
        if framed { frame::title_bar(bar) } else { bar }
    }

    fn nav(
        &self,
        page: Page,
        command: Command,
        glyph: &'static str,
        wide: bool,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let active = page == self.page;
        let color = if active { p.accent } else { p.sub };
        row()
            .id(page.label())
            .tooltip(command.hint(cx))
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
        for (page, command, glyph) in [
            (Page::Home, Command::Home, "home"),
            (Page::Discover, Command::Discover, "compass"),
            (Page::Liked, Command::Liked, "heart"),
            (Page::Recent, Command::Recent, "history"),
        ] {
            nav = nav.child(self.nav(page, command, glyph, wide, p, cx))
        }
        nav = nav.child(div().mx_2().my_2().h(px(1.)).bg(p.rule)).child(
            row()
                .px_1()
                .justify_between()
                .h(px(28.))
                .flex_shrink_0()
                .when(wide, |v| v.child(bold("Your library", 13., p.faint).ml_2()))
                .child(
                    icon_button("collapse", "sidebar", p.faint)
                        .tooltip(Command::Library.hint(cx))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.prefs.sidebar = !this.prefs.sidebar;
                            this.save();
                            cx.notify()
                        })),
                ),
        );
        for (page, command, glyph) in [
            (Page::Albums, Command::Albums, "album"),
            (Page::Artists, Command::Artists, "artist"),
            (Page::Playlists, Command::Playlists, "playlist"),
        ] {
            nav = nav.child(self.nav(page, command, glyph, wide, p, cx))
        }
        nav.child(
            col()
                .id("sidebar-scroll")
                .mt_1()
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .children(
                    self.catalog
                        .list(&Page::Playlists)
                        .iter()
                        .take(30)
                        .enumerate()
                        .map(|(i, item)| {
                            let page = Page::Open(item.uri.clone());
                            let list = item.clone();
                            let menu = item.clone();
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
                                .on_drop(cx.listener(
                                    move |this, drag: &collection::RowDrag, _, cx| {
                                        this.add_to(list.clone(), this.drag_tracks(drag), cx)
                                    },
                                ))
                                .on_mouse_down(
                                    MouseButton::Right,
                                    cx.listener(move |this, _, _, cx| {
                                        this.item_menu(menu.clone(), cx)
                                    }),
                                )
                                .on_click(
                                    cx.listener(move |this, _, _, cx| this.go(page.clone(), cx)),
                                )
                        }),
                ),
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
        let side = ((width - 53. - gap * (cols - 1) as f32) / cols as f32).clamp(74., 228.);
        let resume = self
            .player
            .item
            .clone()
            .or_else(|| self.catalog.list(&Page::Recent).first().cloned());
        let mut body = col()
            .id("home-main")
            .track_scroll(&self.home_scroll)
            .size_full()
            .overflow_y_scroll()
            .px(px(26.))
            .pt(px(20.))
            .pb(px(28.));
        if let Some(item) = resume {
            let description = if item.album.is_empty() {
                item.artist.clone()
            } else {
                format!("{}  ·  {}", item.artist, item.album)
            };
            let playing = self.player.playing;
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
                        v.child(self.art.view(&item.image, 139., p))
                    })
                    .child(
                        col()
                            .flex_1()
                            .gap(px(3.))
                            .child(row().gap_2().child(icon("wave", 14., p.accent)).child(bold(
                                "Continue listening",
                                13.,
                                p.accent,
                            )))
                            .child(bold(
                                item.title.clone(),
                                if width > 710. { 32. } else { 23. },
                                p.ink,
                            ))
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
                                            .child(icon(
                                                if playing { "pause" } else { "play" },
                                                14.,
                                                p.contrast,
                                            ))
                                            .child(bold(
                                                if playing { "Pause" } else { "Play" },
                                                13.,
                                                p.contrast,
                                            ))
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                if this.player.same(&item) {
                                                    this.control(Control::Toggle, cx)
                                                } else {
                                                    this.open(item.clone(), cx)
                                                }
                                            })),
                                    )
                                    .child(
                                        icon_button("resume-queue", "queue", p.ink)
                                            .tooltip(Command::Queue.hint(cx))
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.toggle(Panel::Queue, cx)
                                            })),
                                    ),
                            ),
                    ),
            );
        } else {
            body = body.child(self.start_view(width, p, cx));
        }
        if self.can_edit() || !self.catalog.list(&Page::Liked).is_empty() {
            body = body.child(self.pinned(width, p, cx));
        } else if self.player.item.is_some() {
            body = body.child(
                self.start_action(
                    "library",
                    "Connect your library",
                    "Sign in to browse saved music and control other devices.",
                    p,
                    cx,
                    |this, _, cx| {
                        this.settings_tab = 0;
                        this.go(Page::Settings, cx)
                    },
                )
                .mt_3(),
            );
        }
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
        let liked = self.catalog.list(&Page::Liked);
        if !liked.is_empty() {
            body = body
                .child(self.shelf_header(Page::Liked, p, cx).mt_4())
                .child(
                    col().id("recent-additions").flex_shrink_0().children(
                        liked
                            .iter()
                            .take(5)
                            .enumerate()
                            .map(|(ix, item)| self.track_row(ix, item.clone(), false, p, cx)),
                    ),
                );
        }
        body
    }
}

impl Music {
    fn start_view(&self, width: f32, p: Palette, cx: &mut Context<Self>) -> Div {
        let desktop = self.player.backend == Backend::Desktop;
        let title = if desktop {
            "Spotify is ready"
        } else if self.connection.online {
            "Choose a player"
        } else {
            "Listen with Spotify"
        };
        let message = if desktop {
            "Open a track from a Spotify link, or press play to resume on this computer."
        } else if self.connection.online {
            "Open Spotify desktop to listen here, or choose a Spotify Connect player."
        } else {
            "Open Spotify on this computer for instant media controls, or connect your account to browse your saved music."
        };
        let button_text = if desktop {
            "Resume playback"
        } else if self.connection.online {
            "Choose device"
        } else {
            "Open Spotify desktop"
        };
        let mut body = col().gap_4().w_full().flex_shrink_0().child(
            row()
                .w_full()
                .rounded(px(15.))
                .p(px(if width > 540. { 30. } else { 16. }))
                .gap_5()
                .flex_shrink_0()
                .bg(linear_gradient(
                    110.,
                    linear_color_stop(p.wash, 0.),
                    linear_color_stop(p.raised, 1.),
                ))
                .child(
                    col()
                        .flex_1()
                        .gap_3()
                        .child(
                            row()
                                .gap_2()
                                .child(icon("wave", 17., p.accent))
                                .child(bold("Playback", 13., p.accent)),
                        )
                        .child(bold(title, if width > 550. { 30. } else { 21. }, p.ink))
                        .child(paragraph(message, p).max_w(px(470.)))
                        .child(
                            row()
                                .flex_wrap()
                                .gap_2()
                                .mt_2()
                                .child(button("launch-spotify", button_text, p, true).on_click(
                                    cx.listener(move |this, _, _, cx| {
                                        if desktop {
                                            this.control(Control::Toggle, cx);
                                        } else if this.connection.online {
                                            this.toggle(Panel::Devices, cx);
                                        } else {
                                            this.launch_desktop(None, cx);
                                        }
                                    }),
                                ))
                                .when(!self.connection.online, |v| {
                                    v.child(
                                        button("start-setup", "Connect account", p, false)
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.settings_tab = 0;
                                                this.go(Page::Settings, cx)
                                            })),
                                    )
                                }),
                        ),
                )
                .when(width > 690., |v| v.child(record_graphic(p))),
        );
        if self.connection.profile.is_none() {
            body=body.child(bold("Get started",20.,p.ink).mt_3())
                .child(self.start_action("search","Open a Spotify link","Paste a track, album or playlist link in Search.",p,cx,|this,window,cx|this.search(false,window,cx)))
                .child(self.start_action("settings","Choose your shortcuts","Assign your own keys for playback, navigation and queue actions.",p,cx,|this,_,cx|{
                    this.settings_tab=2;this.go(Page::Settings,cx)
                }))
                .child(self.start_action("album","Explore the demo library","Try playlists, search and queue editing in a separate window with fictional music.",p,cx,|this,_,cx|{
                    if let Ok(app)=std::env::current_exe() && let Ok(mut demo)=std::process::Command::new(app).arg("--demo").spawn(){
                        std::thread::spawn(move||{let _=demo.wait();});
                    }else{this.notice("Could not open demo window",cx);}
                }));
        }
        body
    }
    fn start_action(
        &self,
        glyph: &'static str,
        title: &'static str,
        subtitle: &'static str,
        p: Palette,
        cx: &mut Context<Self>,
        action: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) -> Stateful<Div> {
        row()
            .id(title)
            .gap_4()
            .w_full()
            .flex_shrink_0()
            .py_3()
            .px_3()
            .hover(move |s| s.bg(p.raised))
            .cursor_pointer()
            .rounded(px(9.))
            .child(
                center()
                    .size(px(46.))
                    .bg(p.accent.opacity(0.1))
                    .rounded(px(11.))
                    .flex_shrink_0()
                    .child(icon(glyph, 22., p.accent)),
            )
            .child(
                col()
                    .flex_1()
                    .gap_1()
                    .child(bold(title, 15., p.ink))
                    .child(paragraph(subtitle, p)),
            )
            .child(icon("right", 17., p.sub))
            .on_click(cx.listener(move |this, _, window, cx| action(this, window, cx)))
    }
    fn pinned(&self, width: f32, p: Palette, cx: &mut Context<Self>) -> Div {
        let mut pins = row().w_full().gap_2().mt_4().flex_shrink_0();
        let count = (width / 215.) as usize;
        let mut cards = vec![(Page::Liked, "Liked Songs".to_string(), String::new())];
        for uri in &self.prefs.pins {
            if let Some(item) = self.catalog.get(uri) {
                cards.push((
                    Page::Open(uri.clone()),
                    item.title.clone(),
                    item.image.clone(),
                ));
            }
        }
        for (n, (page, title, image)) in cards.into_iter().take(count.clamp(1, 5)).enumerate() {
            pins = pins.child(
                row()
                    .id(("pin", n))
                    .flex_1()
                    .min_w_0()
                    .gap_2()
                    .h(px(49.))
                    .bg(p.raised)
                    .rounded(px(7.))
                    .pr_2()
                    .cursor_pointer()
                    .hover(move |s| s.bg(p.sub.opacity(0.24)))
                    .child(if page == Page::Liked {
                        center()
                            .rounded(px(6.))
                            .size(px(49.))
                            .flex_shrink_0()
                            .bg(linear_gradient(
                                123.,
                                linear_color_stop(rgb(0x6338ce), 0.),
                                linear_color_stop(rgb(0xb5a0f5), 1.),
                            ))
                            .child(icon("liked", 22., white()))
                    } else {
                        self.art.view(&image, 49., p)
                    })
                    .child(bold(title, 13., p.ink).flex_1())
                    .on_click(cx.listener(move |this, _, _, cx| this.go(page.clone(), cx))),
            );
        }
        pins
    }
}

fn record_graphic(p: Palette) -> Div {
    let mut vinyl = center()
        .size(px(181.))
        .flex_shrink_0()
        .rounded_full()
        .bg(p.base)
        .border_1()
        .border_color(p.accent.opacity(0.25));
    for n in 0..12 {
        vinyl = vinyl.child(
            div()
                .absolute()
                .size(px(173. - n as f32 * 8.2))
                .rounded_full()
                .border_1()
                .border_color(p.ink.opacity(if n % 4 == 0 { 0.19 } else { 0.07 })),
        );
    }
    vinyl.child(
        center()
            .size(px(67.))
            .rounded_full()
            .bg(p.accent)
            .child(icon("wave", 35., p.contrast)),
    )
}
