use super::*;

impl Music {
    fn choose_player(&mut self, action: Control, cx: &mut Context<Self>) {
        if self.panel != Some(Panel::Devices) {
            self.toggle(Panel::Devices, cx);
        }
        if action.selection().is_some() {
            self.connection.requested = Some(action);
        }
        cx.notify();
    }

    pub(super) fn play_on_device(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(device) = self
            .connection
            .devices
            .iter()
            .find(|device| device.id == id)
            .filter(|device| self.connection.online && !device.id.is_empty() && !device.restricted)
        else {
            self.notice("Device unavailable. Refresh and choose another player.", cx);
            return;
        };
        let Some(request) = &self.connection.requested else {
            if !device.active {
                self.edit(Edit::Transfer(id.to_owned()), cx);
            }
            return;
        };
        let Some(target) = device.start_target(request) else {
            return;
        };
        let message = format!("Starting playback on {}…", device.name);
        self.connection.send(Job::Command(request.clone(), target));
        self.close_panel();
        self.notice(message, cx);
    }

    pub(super) fn control(&mut self, mut action: Control, cx: &mut Context<Self>) {
        // OpenUri can change songs under Spotify desktop shuffle. With a
        // signed-in account keep the exact play request until a device is chosen.
        let choose = match self.player.backend {
            Backend::Offline => true,
            Backend::Desktop => {
                action.selection().is_some() && self.connection.online
                    || matches!(action, Control::Sequence(_) | Control::Context(_, _))
            }
            Backend::Connect => {
                action.selection().is_some()
                    && (self.player.restricted || self.panel == Some(Panel::Devices))
            }
            Backend::Demo => false,
        };
        if choose && self.mode == Mode::Normal {
            self.choose_player(action, cx);
            return;
        }
        if self.player.backend == Backend::Connect && self.player.device_id.is_none() {
            self.connection.send(Job::Poll);
            self.notice(
                "Refreshing playback. Choose a Spotify device and try again.",
                cx,
            );
            return;
        }
        if self.player.backend != Backend::Offline && !self.player.accepts_input(&action) {
            if self.player.backend == Backend::Connect {
                self.connection.send(Job::Poll);
            }
            self.notice(
                match action {
                    _ if self.player.restricted => {
                        "This player is restricted. Choose another device."
                    }
                    Control::Previous => "Spotify can't skip back or restart this track.",
                    Control::Next => "Spotify can't skip ahead in this queue.",
                    _ => "This Spotify device does not allow that control",
                },
                cx,
            );
            return;
        }
        if let Control::Seek(ms) = action {
            if self.player.duration() == 0 {
                self.notice("This track has no seekable duration", cx);
                return;
            }
            action = Control::Seek(ms.min(self.player.duration() - 1));
        }
        if let Control::Volume(n) = action
            && n > 0
        {
            self.prefs.volume = n;
        }
        match self.player.backend {
            Backend::Offline => return,
            Backend::Connect => {
                self.connection
                    .send(Job::Command(action.clone(), self.player.clone()));
            }
            Backend::Desktop => {
                if let Some(runtime) = &self.connection.runtime {
                    runtime.desktop(action.clone(), &self.player);
                }
            }
            Backend::Demo => {
                self.demo_action(action, cx);
                return;
            }
        }
        let player = &mut self.player;
        player.progress = player.position();
        player.observed = Instant::now();
        match action {
            Control::Toggle => player.playing = !player.playing,
            Control::Seek(ms) => player.progress = ms,
            Control::Volume(v) => player.volume = Some(v),
            Control::Repeat => player.repeat = player.next_repeat().into(),
            Control::Shuffle => player.shuffle = !player.shuffle,
            _ => {}
        }
        self.tick(cx);
        cx.notify();
    }

    fn demo_action(&mut self, action: Control, cx: &mut Context<Self>) {
        let s = &mut self.player;
        s.progress = s.position();
        s.observed = Instant::now();
        match action {
            Control::Context(uri, start) => {
                let tracks = self.catalog.list(&Page::Open(uri));
                let pos = start
                    .and_then(|track| tracks.iter().position(|i| i.uri == track.uri))
                    .unwrap_or(0);
                self.demo_action(Control::Sequence(tracks[pos..].to_vec()), cx);
                return;
            }
            Control::Sequence(items) => {
                if let Some((first, rest)) = items.split_first() {
                    self.queue = rest.to_vec();
                    self.demo_action(Control::Play(first.clone()), cx);
                }
                return;
            }
            Control::Play(item) => {
                if item.kind != Kind::Track {
                    self.demo_action(Control::Context(item.uri.clone(), None), cx);
                    return;
                }
                if let Some(prev) = s.item.take() {
                    self.previous.push(prev);
                }
                s.item = Some(item);
                s.playing = true;
                s.progress = 0;
            }
            Control::Toggle => s.playing = !s.playing,
            Control::Next if !self.queue.is_empty() => {
                let item = self.queue.remove(0);
                self.demo_action(Control::Play(item), cx);
                return;
            }
            Control::Next => {
                s.playing = false;
                s.progress = 0;
            }
            Control::Previous => {
                if s.progress < 3000
                    && let Some(previous) = self.previous.pop()
                    && let Some(current) = s.item.replace(previous)
                {
                    self.queue.insert(0, current);
                }
                s.progress = 0;
            }
            Control::Seek(ms) => s.progress = ms,
            Control::Volume(v) => s.volume = Some(v),
            Control::Shuffle => s.shuffle = !s.shuffle,
            Control::Repeat => s.repeat = s.next_repeat().into(),
        }
        if self.page == Page::Queue {
            self.update_rows();
        }
        self.tick(cx);
        cx.notify()
    }
    pub(super) fn volume(&mut self, step: i16, cx: &mut Context<Self>) {
        if let Some(volume) = self.player.volume {
            self.control(
                Control::Volume((i16::from(volume) + step).clamp(0, 100) as u8),
                cx,
            );
        } else {
            self.notice("Volume is managed by the playback device", cx);
        }
    }
    pub(super) fn mute(&mut self, cx: &mut Context<Self>) {
        if let Some(v) = self.player.volume {
            self.control(
                Control::Volume(if v == 0 { self.prefs.volume.max(1) } else { 0 }),
                cx,
            )
        } else {
            self.notice("Volume is managed by the playback device", cx);
        }
    }
    pub(super) fn seek(&mut self, delta: i64, cx: &mut Context<Self>) {
        self.control(
            Control::Seek(self.player.position().saturating_add_signed(delta)),
            cx,
        )
    }
}

impl Music {
    pub(super) fn mini(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.switching {
            return;
        }
        self.switching = true;
        self.prefs.compact = !self.prefs.compact;
        let compact = self.prefs.compact;
        let retile = self.retile;
        let previous_width = self
            .before_mini
            .map(|size| f32::from(size.width).round() as i32);
        if compact {
            self.before_mini = Some(window.viewport_size());
        }
        self.save();
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let changed = cx
                .background_executor()
                .spawn(async move {
                    (compact || retile) && crate::shell::niri::floating(compact, previous_width)
                })
                .await;
            if changed {
                cx.background_executor()
                    .timer(Duration::from_millis(90))
                    .await;
            }
            let _ = this.update_in(cx, |this, window, cx| {
                this.switching = false;
                this.retile = compact && changed;
                if compact {
                    window.resize(size(px(410.), px(190.)));
                } else if let Some(size) = this.before_mini.take()
                    && !retile
                {
                    window.resize(size);
                }
                cx.notify();
            });
        })
        .detach();
    }
}
