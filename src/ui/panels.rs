use super::settings::paragraph;
use super::*;
use crate::audio;

impl Music {
    pub(super) fn refresh_devices(&mut self, cx: &mut Context<Self>) {
        if self.connection.online {
            self.connection.send(Job::Poll);
            self.connection.send(Job::Devices);
        }
        self.check_output(None, cx);
    }

    fn check_output(&mut self, route: Option<audio::Route>, cx: &mut Context<Self>) {
        if self.mode != Mode::Normal || self.connection.output_busy {
            return;
        }
        self.connection.output_busy = true;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    match route {
                        Some(route) => audio::use_default(route),
                        None => audio::inspect(),
                    }
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.connection.output_busy = false;
                this.connection.output = Some(result.map_err(|e| e.to_string()));
                cx.notify();
            });
        })
        .detach();
    }

    fn open_player(&mut self, cx: &mut Context<Self>) {
        if self.connection.discovery.is_some() {
            return;
        }
        // MPRIS often appears before the new player is listed by Connect.
        // Discovery is read-only. Closing the chooser cancels the remaining polls.
        self.connection.discovery = Some(cx.spawn(async move |this, cx| {
            let launched = cx
                .background_executor()
                .spawn(async { crate::launch::spotify(None) })
                .await;
            if launched {
                for delay in [900, 1600, 3500] {
                    cx.background_executor()
                        .timer(Duration::from_millis(delay))
                        .await;
                    if !this
                        .update(cx, |this, _| {
                            if this.connection.online {
                                this.connection.send(Job::Devices);
                            }
                            this.connection.online
                        })
                        .unwrap_or(false)
                    {
                        break;
                    }
                }
            }
            let _ = this.update(cx, |this, cx| {
                this.connection.discovery = None;
                if !launched {
                    this.notice("Open Spotify desktop from your launcher and sign in.", cx);
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    fn output_view(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        let mut view = col()
            .flex_shrink_0()
            .gap_2()
            .pb_3()
            .border_b_1()
            .border_color(p.rule)
            .child(bold("This computer", 14., p.ink));
        if self.connection.output_busy {
            view = view.child(paragraph("Checking Linux output…", p));
        } else if let Some(output) = &self.connection.output {
            match output {
                Err(error) => view = view.child(paragraph(error.clone(), p)),
                Ok(output) => {
                    view = view.child(
                        paragraph(format!("Linux default · {}", output.default), p)
                            .text_color(p.accent),
                    );
                    if let Some(current) = &output.spotify {
                        if let Some(route) = output.mismatch() {
                            view = view
                                .child(paragraph(format!("Spotify desktop is using {current}."), p))
                                .child(
                                    button("follow-output", "Use Linux default", p, true).on_click(
                                        cx.listener(move |this, _, _, cx| {
                                            this.check_output(Some(route), cx)
                                        }),
                                    ),
                                );
                        } else {
                            view = view.child(paragraph("Spotify desktop uses this output.", p));
                        }
                    } else if self.connection.requested.is_none()
                        && self.connection.desktop.is_some()
                    {
                        view = view.child(paragraph(
                            "No local Spotify audio. Check the active player.",
                            p,
                        ));
                    }
                }
            }
        }
        if self.connection.online && self.connection.requested.is_some() {
            view = view.child(paragraph(
                if self.connection.desktop.is_some() {
                    "Choose this computer under Spotify Connect to start playback."
                } else {
                    "Open Spotify desktop, then choose this computer below."
                },
                p,
            ));
        } else if self.connection.desktop.is_none() {
            view = view.child(paragraph(
                "Open Spotify desktop to listen on this computer.",
                p,
            ));
        }
        if self.connection.desktop.is_none() {
            if self.connection.discovery.is_some() {
                view = view.child(paragraph("Starting Spotify desktop…", p));
            } else {
                view = view.child(
                    button("devices-open-desktop", "Open Spotify desktop", p, true)
                        .on_click(cx.listener(|this, _, _, cx| this.open_player(cx))),
                );
            }
        }
        view
    }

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
        let request = self
            .connection
            .requested
            .as_ref()
            .filter(|_| panel == Panel::Devices);
        let heading = match panel {
            Panel::NowPlaying => "Now playing",
            Panel::Queue => "Queue",
            Panel::Lyrics => "Lyrics",
            Panel::Devices if request.is_some() => "Where to play",
            Panel::Devices => "Playback devices",
        };
        let mut body = col()
            .id("panel-body")
            .gap_3()
            .flex_1()
            .min_h_0()
            .overflow_y_scroll();
        if let Some(item) = request
            .and_then(Control::selection)
            .or(self.player.item.as_ref())
        {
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
                                    this.close_panel();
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
                match request {
                    Some(Control::Sequence(items)) if items.len() > 1 => {
                        body = body.child(label(format!("{} tracks", items.len()), 12., p.sub));
                    }
                    Some(Control::Context(uri, Some(track)))
                        if *uri == track.album_uri && !track.album.is_empty() =>
                    {
                        body = body.child(label(format!("From {}", track.album), 12., p.sub));
                    }
                    _ => {}
                }
                if self.mode == Mode::Normal {
                    body = body.child(self.output_view(p, cx)).child(bold(
                        "Spotify Connect",
                        14.,
                        p.ink,
                    ));
                }
                if self.connection.online {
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
                                            } else if request.is_some() {
                                                "Play here"
                                            } else if device.active {
                                                "Current device"
                                            } else {
                                                "Transfer here"
                                            },
                                            12.,
                                            p.sub,
                                        )),
                                )
                                .when(
                                    (!device.active || request.is_some())
                                        && !device.restricted
                                        && !device.id.is_empty(),
                                    |v| {
                                        v.cursor_pointer().hover(move |v| v.bg(p.raised)).on_click(
                                            cx.listener(move |this, _, _, cx| {
                                                this.play_on_device(&id, cx)
                                            }),
                                        )
                                    },
                                ),
                        );
                    }
                    if self.connection.devices.is_empty() {
                        let message = match &self.connection.connect {
                            Some(player) => format!("Active player · {}", player.device),
                            None => "Open Spotify on a device, then refresh.".into(),
                        };
                        body = body.child(paragraph(message, p));
                    }
                } else if self.mode == Mode::Normal {
                    body = body
                        .child(paragraph(
                            "Connect your Spotify account to choose a device.",
                            p,
                        ))
                        .child(
                            button("device-settings", "Account settings", p, true).on_click(
                                cx.listener(|this, _, _, cx| {
                                    this.close_panel();
                                    this.go(Page::Settings, cx)
                                }),
                            ),
                        );
                } else {
                    body = body.child(paragraph("Device transfers are disabled in the demo.", p));
                }
                if self.mode == Mode::Normal {
                    body = body.child(
                        button("device-refresh", "Refresh devices", p, false)
                            .on_click(cx.listener(|this, _, _, cx| this.refresh_devices(cx))),
                    );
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
