use super::keyboard::{COMMANDS, pretty};
use super::*;
use std::{
    fs,
    process::{Command as Process, Stdio},
    thread,
};

pub(super) fn paragraph(text: impl Into<SharedString>, p: Palette) -> Div {
    div()
        .min_w_0()
        .text_size(px(14.))
        .line_height(px(21.))
        .text_color(p.sub)
        .child(text.into())
}

fn card(p: Palette) -> Div {
    col()
        .w_full()
        .flex_shrink_0()
        .gap_3()
        .border_1()
        .border_color(p.rule)
        .rounded(px(12.))
        .p(px(20.))
}

fn heading(glyph: &str, title: &str, p: Palette) -> Div {
    row()
        .gap_2()
        .child(icon(glyph, 19., p.accent))
        .child(bold(title.to_owned(), 18., p.ink))
}

impl Music {
    pub(super) fn launch_desktop(&mut self, cx: &mut Context<Self>) {
        if self.mode != Mode::Normal {
            return;
        }
        self.notice("Opening Spotify desktop…", cx);
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async {
                    for (name, args) in [
                        ("gtk-launch", &["spotify_spotify"][..]),
                        ("gtk-launch", &["spotify"][..]),
                        ("xdg-open", &["spotify:"][..]),
                    ] {
                        if Process::new(name)
                            .args(args)
                            .stdout(Stdio::null())
                            .stderr(Stdio::null())
                            .status()
                            .is_ok_and(|s| s.success())
                        {
                            return true;
                        }
                    }
                    if let Ok(mut child) = Process::new("spotify")
                        .stdout(Stdio::null())
                        .stderr(Stdio::null())
                        .spawn()
                    {
                        thread::spawn(move || {
                            let _ = child.wait();
                        });
                        return true;
                    }
                    false
                })
                .await;
            if !result {
                let _ = this.update(cx, |this, cx| {
                    this.notice("Start Spotify desktop from your launcher", cx)
                });
            }
        })
        .detach();
    }

    pub(super) fn settings(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        col()
            .size_full()
            .p(px(if self.width < 700. { 12. } else { 24. }))
            .gap_3()
            .child(bold("Settings", 28., p.ink))
            .child(
                row().flex_wrap().gap_2().children(
                    ["Account", "Appearance", "Shortcuts", "Diagnostics"]
                        .into_iter()
                        .enumerate()
                        .map(|(idx, text)| {
                            let selected = self.settings_tab == idx;
                            button(("settings", idx), text, p, selected)
                                .px(px(13.))
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.focus.focus(window, cx);
                                    this.recording = None;
                                    this.settings_tab = idx;
                                    cx.notify()
                                }))
                        }),
                ),
            )
            .child(
                col()
                    .id(("preferences", self.settings_tab))
                    .flex_1()
                    .min_h_0()
                    .pt_2()
                    .overflow_y_scroll()
                    .gap_4()
                    .pb_4()
                    .child(match self.settings_tab {
                        1 => self.appearance(p, cx),
                        2 => self.shortcuts(p, cx),
                        3 => self.diagnostics(p, cx),
                        _ => self.account(p, cx),
                    }),
            )
    }

    fn account(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        let mut view = col().gap_4().flex_shrink_0();
        if self.mode != Mode::Normal {
            return view.child(card(p).child(heading("music","Demo library",p)).child(paragraph("All tracks, playlists and playback in this window are simulated. Changes disappear on close. Launch spotify-gpui normally to use Spotify.",p)));
        }
        let desktop = self.connection.desktop.is_some();
        view=view.child(card(p)
            .child(heading("devices","Spotify desktop",p))
            .child(paragraph(if desktop{"Connected through Linux media controls. Closing this window leaves Spotify playing."}else{"Open the official player for transport controls and playback from Spotify links. You can use this mode without a developer account."},p))
            .child(row().flex_wrap().gap_2()
                .child(button("open-desktop",if desktop{"Show Spotify"}else{"Open Spotify desktop"},p,false)
                    .on_click(cx.listener(|this,_,_,cx|this.launch_desktop(cx))))
                .when(desktop,|v|v.child(button("desktop-home","Now playing",p,true).on_click(cx.listener(|this,_,_,cx|this.go(Page::Home,cx)))))));
        let mut account = card(p).child(heading("library", "Spotify library & Connect", p));
        if let Some(profile) = &self.connection.profile {
            account=account.child(bold(profile.name.clone(),20.,p.ink))
                .child(paragraph(if self.connection.online{"Connected. Transfers only happen when you choose a device."}else{"Offline. Cached music is available to browse. Reconnect to edit your library."},p))
                .child(row().flex_wrap().gap_2()
                    .child(button("refresh","Refresh library",p,true).on_click(cx.listener(|this,_,_,cx|{this.refresh();cx.notify()})))
                    .child(button("choose-device","Devices",p,false).on_click(cx.listener(|this,_,_,cx|this.toggle(Panel::Devices,cx))))
                    .child(button("logout","Sign out",p,false).on_click(cx.listener(|this,_,_,cx|this.logout(cx)))));
        } else {
            let busy = self.connection.authenticating;
            account=account
                .child(paragraph("Use a personal Spotify developer app to browse your library, edit playlists and control an active Premium device. Audio stays on that device.",p))
                .child(paragraph("1. In the developer dashboard, create a Web API app. Add this exact redirect URI and save it.",p))
                .child(row().gap_2().flex_wrap().child(button("dashboard","Open dashboard",p,false).on_click(|_,_,cx|cx.open_url("https://developer.spotify.com/dashboard")))
                    .child(button("redirect","Copy redirect URI",p,false).on_click(cx.listener(|this,_,_,cx|{
                        cx.write_to_clipboard(ClipboardItem::new_string(crate::connect::REDIRECT.to_owned()));this.notice("Redirect URI copied",cx);
                    }))))
                .child(label(crate::connect::REDIRECT,13.,p.accent))
                .child(paragraph("2. Paste the public client ID below. Approve access in your browser. Never enter a client secret or password here.",p))
                .child(row().rounded(px(8.)).h(px(42.)).px_3().bg(p.raised).child(self.client_id.clone()))
                .child(row().flex_wrap().gap_3().child(button("login",if busy{"Cancel sign-in"}else if self.prefs.keyring{"Reconnect"}else{"Connect Spotify"},p,!busy)
                    .on_click(cx.listener(|this,_,window,cx|{this.focus.focus(window,cx);this.login(cx)})))
                .when(self.prefs.keyring || self.connection.error.is_some(),|v|v.child(button("remove-credential","Forget sign-in",p,false)
                    .on_click(cx.listener(|this,_,_,cx|this.logout(cx))))))
                .child(paragraph(if busy{"Waiting for authorization…"}else{"Sign-in is stored in your desktop keyring. Cached Spotify data expires after six hours."},p));
        }
        if let Some(message) = &self.connection.error {
            account = account.child(paragraph(message.clone(), p).text_color(p.accent));
        }
        view.child(account).child(
            card(p)
                .child(heading("settings", "Privacy & desktop", p))
                .child(self.setting(
                    0,
                    "Remember page, search and local queue",
                    self.prefs.remember_session,
                    p,
                    cx,
                ))
                .child(self.setting(
                    1,
                    "Notify on track changes",
                    self.prefs.notifications,
                    p,
                    cx,
                ))
                .child(row().child(
                    button("clear-cache", "Clear cached music and history", p, false).on_click(
                        cx.listener(|this, _, _, cx| {
                            this.clear_library(cx);
                            this.notice("Cleared cached music and history", cx)
                        }),
                    ),
                )),
        )
    }

    fn setting(
        &self,
        id: usize,
        name: &'static str,
        active: bool,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        row()
            .id(("toggle", id))
            .gap_3()
            .justify_between()
            .py_2()
            .cursor_pointer()
            .child(paragraph(name, p))
            .child(
                row()
                    .flex_shrink_0()
                    .w(px(39.))
                    .rounded_full()
                    .p(px(3.))
                    .bg(if active { p.accent } else { p.raised })
                    .when(active, |v| v.justify_end())
                    .child(div().size(px(16.)).rounded_full().bg(if active {
                        p.contrast
                    } else {
                        p.sub
                    })),
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                match id {
                    0 => this.prefs.remember_session = !active,
                    1 => this.prefs.notifications = !active,
                    _ => this.prefs.sidebar = !active,
                }
                this.save();
                cx.notify();
            }))
    }

    fn appearance(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        let mut items = row().flex_wrap().gap_3();
        for (n, (theme, name)) in [
            (Theme::Grove, "Grove"),
            (Theme::Iris, "Iris"),
            (Theme::Ember, "Ember"),
            (Theme::Paper, "Paper"),
        ]
        .into_iter()
        .enumerate()
        {
            let c = theme.colors();
            let checked = self.prefs.theme == theme;
            items = items.child(
                col()
                    .id(("color-theme", n))
                    .cursor_pointer()
                    .w(px(152.))
                    .p(px(12.))
                    .gap_3()
                    .bg(c.base)
                    .border_2()
                    .border_color(if checked { p.accent } else { p.rule })
                    .rounded(px(12.))
                    .child(
                        row()
                            .bg(c.panel)
                            .rounded(px(6.))
                            .p_2()
                            .gap_2()
                            .child(
                                center()
                                    .size(px(34.))
                                    .rounded(px(5.))
                                    .bg(c.wash)
                                    .child(icon("wave", 22., c.accent)),
                            )
                            .child(
                                col()
                                    .gap_2()
                                    .child(div().w(px(43.)).rounded_full().h(px(5.)).bg(c.ink))
                                    .child(div().w(px(28.)).rounded_full().h(px(4.)).bg(c.sub)),
                            ),
                    )
                    .child(
                        row()
                            .justify_between()
                            .child(bold(name, 15., c.ink))
                            .when(checked, |v| v.child(icon("check", 16., c.accent))),
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.prefs.theme = theme;
                        this.save();
                        cx.notify()
                    })),
            );
        }
        col().gap_4().flex_shrink_0()
            .child(card(p).child(heading("album","Color theme",p)).child(items))
            .child(card(p).child(heading("sidebar","Layout",p))
                .child(self.setting(2,"Show full library sidebar",self.prefs.sidebar,p,cx))
                .child(paragraph("Drag either sidebar edge to resize it. Narrow windows collapse the library automatically.",p))
                .child(row().gap_2().flex_wrap()
                    .child(button("mini-player","Mini player",p,true).on_click(cx.listener(|this,_,window,cx|this.mini(window,cx))))
                    .child(button("reset-widths","Reset sidebar widths",p,false).on_click(cx.listener(|this,_,_,cx|{
                        this.prefs.left_width=224.;this.prefs.right_width=278.;this.save();cx.notify()
                    })))))
    }

    fn shortcuts(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        let header = row()
            .justify_between()
            .flex_wrap()
            .gap_2()
            .child(heading("settings", "In-app shortcuts", p))
            .child(
                button("reset-keys", "Restore defaults", p, false).on_click(cx.listener(
                    |this, _, _, cx| {
                        this.recording = None;
                        this.prefs.bindings.clear();
                        this.save();
                        cx.notify();
                    },
                )),
            );
        let mut list=col().flex_shrink_0().gap_2().child(header)
            .child(paragraph("Click a key to replace the binding, × to remove it, or + to add a shortcut. Escape cancels recording. Global media keys follow the active player in Linux.",p).mb_3());
        for (i, (cmd, title, _)) in COMMANDS.iter().copied().enumerate() {
            let mut entry = row()
                .id(("shortcut", i))
                .flex_wrap()
                .gap_2()
                .py_2()
                .border_b_1()
                .border_color(p.rule)
                .child(label(title, 14., p.ink).flex_1().min_w(px(150.)));
            if self.recording == Some(cmd) {
                entry = entry.child(bold("Press a shortcut…", 14., p.accent)).child(
                    icon_button("cancel-bind", "close", p.sub).on_click(cx.listener(
                        |this, _, _, cx| {
                            this.recording = None;
                            cx.notify()
                        },
                    )),
                );
            } else {
                for (index, key) in cmd.keys(&self.prefs).split_whitespace().enumerate() {
                    let key = key.to_owned();
                    entry = entry.child(
                        row()
                            .rounded(px(7.))
                            .bg(p.raised)
                            .child(
                                label(pretty(&key), 13., p.ink)
                                    .id(("key", index))
                                    .cursor_pointer()
                                    .pl_3()
                                    .py_1()
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        this.recording = Some(cmd);
                                        this.add_binding = false;
                                        this.focus.focus(window, cx);
                                        cx.notify()
                                    })),
                            )
                            .child(icon_button(("clear", index), "close", p.sub).on_click(
                                cx.listener(move |this, _, _, cx| {
                                    cmd.unbind(&key, &mut this.prefs);
                                    this.save();
                                    cx.notify()
                                }),
                            )),
                    );
                }
                entry = entry.child(icon_button("bind", "plus", p.sub).on_click(cx.listener(
                    move |this, _, window, cx| {
                        this.recording = Some(cmd);
                        this.add_binding = true;
                        this.focus.focus(window, cx);
                        cx.notify();
                    },
                )));
            }
            list = list.child(entry);
        }
        list
    }

    fn diagnostics(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        let display = |t: Option<Duration>| {
            t.map(|d| format!("{:.2} ms", d.as_secs_f64() * 1000.))
                .unwrap_or_else(|| "No sample".into())
        };
        let proc = fs::read_to_string("/proc/self/status").unwrap_or_default();
        let memory = |key: &str| {
            proc.lines()
                .find_map(|s| {
                    s.strip_prefix(key)?
                        .split_whitespace()
                        .next()?
                        .parse::<f64>()
                        .ok()
                })
                .map_or_else(
                    || "Unavailable".into(),
                    |size| format!("{:.1} MB", size * 1024. / 1e6),
                )
        };
        let backend = match self.player.backend {
            Backend::Desktop => "Desktop · MPRIS",
            Backend::Demo => "Demo · simulation",
            Backend::Connect => "Spotify Connect",
            Backend::Offline => "Disconnected",
        };
        let mut info = card(p).child(heading("wave", "Client diagnostics", p));
        for (name, value) in [
            ("Playback backend", backend.to_owned()),
            ("Source quality", "Unreported by player".into()),
            ("Current resident memory", memory("VmRSS:")),
            ("Peak resident memory", memory("VmHWM:")),
            ("GPU memory", crate::metrics::gpu_memory()),
            ("Artwork in memory", format!("{} covers", self.art.count())),
            ("First frame callback", display(self.startup)),
            ("Last local search", display(self.search_time)),
            (
                "Frame sample",
                self.frame_sample
                    .clone()
                    .unwrap_or_else(|| "No sample".into()),
            ),
        ] {
            info = info.child(
                row()
                    .justify_between()
                    .flex_wrap()
                    .gap_2()
                    .child(label(name, 14., p.sub))
                    .child(bold(value, 14., p.ink)),
            );
        }
        info.child(paragraph("Memory covers this process only. Your Spotify player uses additional resources. Sampling requests frames for two seconds and then stops.",p))
            .child(row().child(button("fps","Measure frame rate",p,true).on_click(cx.listener(|this,_,_,cx|{
                this.frame_count=0;this.bench_started=Some(Instant::now());this.frame_sample=Some("Measuring…".into());cx.notify()
            }))))
    }
}
