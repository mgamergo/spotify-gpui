use super::settings::paragraph;
use super::*;

impl Music {
    pub(super) fn panel_view(
        &self,
        panel: Panel,
        window: &mut Window,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        if panel == Panel::Lyrics {
            return col()
                .w(px(self.right_width()))
                .flex_shrink_0()
                .child(self.lyrics_view(false, window, p, cx));
        }
        let heading = match panel {
            Panel::NowPlaying => "Now playing",
            Panel::Queue => "Queue",
            Panel::Lyrics => "Lyrics",
            Panel::Devices => "Playback devices",
        };
        let mut body = col()
            .id("panel-body")
            .gap_3()
            .flex_1()
            .min_h_0()
            .overflow_y_scroll();
        if let Some(item) = &self.player.item {
            if panel == Panel::NowPlaying {
                let song = item.clone();
                let liked = self.catalog.liked(&item.uri);
                body = body
                    .child(
                        self.art
                            .view(&item.image, (self.right_width() - 28.).min(414.), p),
                    )
                    .child(
                        row()
                            .gap_2()
                            .child(
                                col()
                                    .flex_1()
                                    .child(bold(item.title.clone(), 20., p.ink))
                                    .child(label(item.artist.clone(), 14., p.sub)),
                            )
                            .when(self.can_edit(), |v| {
                                v.child(
                                    icon_button(
                                        "panel-like",
                                        if liked { "liked" } else { "heart" },
                                        if liked { p.accent } else { p.sub },
                                    )
                                    .on_click(cx.listener(
                                        move |this, _, _, cx| this.like(song.clone(), cx),
                                    )),
                                )
                            }),
                    )
                    .child(label(item.album.clone(), 13., p.sub));
                let song = item.clone();
                body = body.child(
                    row()
                        .gap_2()
                        .flex_wrap()
                        .child(button("song-menu", "Track actions", p, false).on_click(
                            cx.listener(move |this, _, _, cx| this.item_menu(song.clone(), cx)),
                        ))
                        .child(icon_button("song-lyrics", "mic", p.sub).on_click(
                            cx.listener(|this, _, _, cx| this.toggle(Panel::Lyrics, cx)),
                        )),
                );
            } else {
                body = body.child(
                    row()
                        .gap_3()
                        .flex_shrink_0()
                        .child(self.art.view(&item.image, 45., p))
                        .child(
                            col()
                                .flex_1()
                                .child(bold(item.title.clone(), 14., p.accent))
                                .child(label(item.artist.clone(), 12., p.sub)),
                        ),
                );
            }
        } else if panel == Panel::NowPlaying {
            body = body.child(paragraph("Choose music on a connected Spotify device.", p));
        }
        match panel {
            Panel::Queue => {
                body = body.child(
                    row()
                        .justify_between()
                        .flex_shrink_0()
                        .mt_2()
                        .child(bold("Local queue", 14., p.ink))
                        .child(
                            button("edit-queue", "Edit", p, false)
                                .h(px(29.))
                                .px_3()
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.panel = None;
                                    this.go(Page::Queue, cx)
                                })),
                        ),
                );
                if self.queue.is_empty() {
                    body = body.child(paragraph("Use Shift + Enter to add tracks.", p));
                }
                for (n, item) in self.queue.iter().take(12).enumerate() {
                    let song = item.clone();
                    body = body.child(
                        row()
                            .id(("pending", n))
                            .cursor_pointer()
                            .gap_3()
                            .flex_shrink_0()
                            .child(self.art.view(&item.image, 34., p))
                            .child(
                                col()
                                    .flex_1()
                                    .child(label(item.title.clone(), 13., p.ink))
                                    .child(label(item.artist.clone(), 12., p.faint)),
                            )
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.control(Control::Play(song.clone()), cx)
                            })),
                    );
                }
                if self.queue.len() > 12 {
                    body = body.child(label(
                        format!("{} more in the local queue", self.queue.len() - 12),
                        12.,
                        p.faint,
                    ));
                }
                if self.connection.online {
                    body = body.child(
                        row()
                            .justify_between()
                            .mt_2()
                            .flex_shrink_0()
                            .child(bold("Upcoming on Spotify", 14., p.ink))
                            .child(icon_button("reload-queue", "refresh", p.sub).on_click(
                                cx.listener(|this, _, _, _| this.connection.send(Job::Queue)),
                            )),
                    );
                    for item in &self.connection.remote_queue {
                        body = body.child(
                            row()
                                .gap_3()
                                .flex_shrink_0()
                                .child(self.art.view(&item.image, 36., p))
                                .child(
                                    col()
                                        .flex_1()
                                        .child(label(item.title.clone(), 13., p.ink))
                                        .child(label(item.artist.clone(), 12., p.faint)),
                                ),
                        );
                    }
                    if self.connection.remote_queue.is_empty() {
                        body = body.child(paragraph("No upcoming tracks reported.", p));
                    }
                }
            }
            Panel::Devices => {
                if self.connection.online {
                    body = body.child(paragraph("Select a device to transfer playback.", p));
                    for (n, device) in self.connection.devices.iter().enumerate() {
                        let id = device.id.clone();
                        let color = if device.active {
                            p.accent
                        } else if device.restricted {
                            p.faint
                        } else {
                            p.ink
                        };
                        body = body.child(
                            row()
                                .id(("device", n))
                                .h(px(53.))
                                .px_2()
                                .gap_3()
                                .rounded(px(8.))
                                .flex_shrink_0()
                                .child(icon("devices", 19., color))
                                .child(
                                    col()
                                        .flex_1()
                                        .child(bold(device.name.clone(), 14., color))
                                        .child(label(
                                            if device.restricted {
                                                "Restricted"
                                            } else if device.active {
                                                "Current device"
                                            } else {
                                                "Transfer here"
                                            },
                                            12.,
                                            p.sub,
                                        )),
                                )
                                .when(!device.active && !device.restricted, |v| {
                                    v.cursor_pointer().hover(move |v| v.bg(p.raised)).on_click(
                                        cx.listener(move |this, _, _, cx| {
                                            this.edit(Edit::Transfer(id.clone()), cx)
                                        }),
                                    )
                                }),
                        );
                    }
                    if self.connection.devices.is_empty() {
                        body = body.child(paragraph("Open Spotify on a device, then refresh.", p));
                    }
                    body = body.child(
                        button("device-refresh", "Refresh devices", p, false).on_click(
                            cx.listener(|this, _, _, _| this.connection.send(Job::Devices)),
                        ),
                    );
                } else if self.mode == Mode::Normal {
                    body = body
                        .child(paragraph(
                            "Connect your Spotify account to choose a device.",
                            p,
                        ))
                        .child(
                            button("device-settings", "Account settings", p, true).on_click(
                                cx.listener(|this, _, _, cx| {
                                    this.panel = None;
                                    this.go(Page::Settings, cx)
                                }),
                            ),
                        );
                } else {
                    body = body.child(paragraph("Device transfers are disabled in the demo.", p));
                }
            }
            Panel::Lyrics => unreachable!(),
            Panel::NowPlaying => {
                if !self.player.device.is_empty() {
                    body = body.child(
                        row()
                            .gap_2()
                            .child(icon("devices", 16., p.accent))
                            .child(label(self.player.device.clone(), 13., p.accent)),
                    );
                }
            }
        }
        col()
            .bg(p.panel)
            .w(px(self.right_width()))
            .flex_shrink_0()
            .rounded(px(11.))
            .p(px(14.))
            .gap_3()
            .overflow_hidden()
            .child(
                row()
                    .justify_between()
                    .flex_shrink_0()
                    .child(bold(heading, 17., p.ink))
                    .child(
                        icon_button("close-panel", "close", p.sub)
                            .on_click(cx.listener(move |this, _, _, cx| this.toggle(panel, cx))),
                    ),
            )
            .child(body)
    }
}
