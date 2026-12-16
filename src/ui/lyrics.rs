//! Timed text is restricted to the original simulated recording. The text reader
//! has no network access, track lookup, saved file association or live sync.
use super::settings::paragraph;
use super::*;
use std::{cell::Cell, io::Read};

#[derive(Default)]
pub(super) struct Lyrics {
    lines: Vec<Line>,
    document: Option<String>,
    scroll: ScrollHandle,
    current: Cell<Option<usize>>,
    pub expanded: bool,
    leave_fullscreen: bool,
}
struct Line {
    instant: u64,
    text: String,
}
fn parse(text: &str) -> Vec<Line> {
    let mut lines: Vec<_> = text
        .lines()
        .filter_map(|line| {
            let (tag, text) = line.trim().strip_prefix('[')?.split_once(']')?;
            let (m, s) = tag.split_once(':')?;
            let (s, ms) = s.split_once('.').unwrap_or((s, ""));
            if ms.len() > 3 || !ms.bytes().all(|d| d.is_ascii_digit()) {
                return None;
            }
            let min = m.parse::<u32>().ok()?;
            let sec = s.parse::<u32>().ok()?;
            if sec >= 60 {
                return None;
            }
            let fraction = format!("{ms:0<3}").parse::<u64>().ok()?;
            Some(Line {
                instant: 60_000 * u64::from(min) + 1000 * u64::from(sec) + fraction,
                text: text.trim().to_string(),
            })
        })
        .collect();
    lines.sort_by_key(|line| line.instant);
    lines
}
impl Lyrics {
    pub fn demo() -> Self {
        Self {
            lines: parse(include_str!("../../assets/demo/low-water.lrc")),
            ..Default::default()
        }
    }
    fn active(&self, position: u64) -> Option<usize> {
        self.lines
            .partition_point(|line| line.instant <= position)
            .checked_sub(1)
    }
}
impl Music {
    fn read_text(&mut self, cx: &mut Context<Self>) {
        let selected = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Open a plain text file".into()),
        });
        cx.spawn(async move |this, cx| {
            let path = match selected.await {
                Ok(Ok(Some(mut files))) => files.pop(),
                Ok(Ok(None)) => return,
                _ => None,
            };
            let document = cx
                .background_executor()
                .spawn(async move {
                    let path = path?;
                    if !path.is_file() {
                        return None;
                    }
                    let mut text = String::new();
                    std::fs::File::open(path)
                        .ok()?
                        .take(65_537)
                        .read_to_string(&mut text)
                        .ok()?;
                    (text.len() <= 65_536 && !text.trim().is_empty() && !text.contains('\0'))
                        .then_some(text)
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                if document.is_none() {
                    this.notice("Choose a UTF-8 text file up to 64 KiB.", cx);
                    return;
                }
                this.lyrics.document = document;
                this.lyrics.scroll = ScrollHandle::new();
                cx.notify()
            });
        })
        .detach();
    }
    pub(super) fn expand_lyrics(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.lyrics.expanded {
            if self.lyrics.leave_fullscreen && window.is_fullscreen() {
                window.toggle_fullscreen();
            }
            self.lyrics.leave_fullscreen = false;
        } else if !window.is_fullscreen() {
            self.lyrics.leave_fullscreen = true;
            window.toggle_fullscreen();
        }
        self.lyrics.expanded = !self.lyrics.expanded;
        self.lyrics.current.set(None);
        cx.notify()
    }

    pub(super) fn lyrics_view(
        &self,
        full: bool,
        window: &mut Window,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        let active = self.player.item.as_ref();
        let demo =
            matches!(self.mode, Mode::Demo(_)) && active.is_some_and(|s| s.uri == "demo:track:0-0");
        let scale = self.prefs.lyric_size.clamp(14., 27.);
        let mut panel = col()
            .flex_1()
            .min_h_0()
            .w_full()
            .gap_3()
            .p(px(if full { 34. } else { 14. }))
            .rounded(px(11.))
            .bg(if full { p.wash } else { p.panel })
            .child(
                row()
                    .gap_2()
                    .flex_shrink_0()
                    .child(
                        bold(
                            if self.lyrics.document.is_some() {
                                "Text reader"
                            } else {
                                "Lyrics"
                            },
                            if full { 24. } else { 17. },
                            p.ink,
                        )
                        .flex_1(),
                    )
                    .child(
                        icon_button("shrink-text", "minus", p.sub).on_click(cx.listener(
                            |this, _, _, cx| {
                                this.prefs.lyric_size = (this.prefs.lyric_size - 2.).max(14.);
                                this.save();
                                cx.notify();
                            },
                        )),
                    )
                    .child(
                        icon_button("enlarge-text", "plus", p.sub).on_click(cx.listener(
                            |this, _, _, cx| {
                                this.prefs.lyric_size = (this.prefs.lyric_size + 2.).min(27.);
                                this.save();
                                cx.notify();
                            },
                        )),
                    )
                    .child(
                        icon_button("expand-lyrics", if full { "mini" } else { "expand" }, p.sub)
                            .on_click(cx.listener(|this, _, w, cx| this.expand_lyrics(w, cx))),
                    )
                    .child(
                        icon_button("close-lyrics", "close", p.sub).on_click(cx.listener(
                            |this, _, w, cx| {
                                if this.lyrics.expanded {
                                    this.expand_lyrics(w, cx);
                                }
                                this.close_panel();
                                this.lyrics.document = None;
                                this.lyrics.current.set(None);
                                cx.notify();
                            },
                        )),
                    ),
            );
        let mut lines = col()
            .id("lyrics-scroll")
            .track_scroll(&self.lyrics.scroll)
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .gap_3()
            .when(full, |v| v.px(relative(0.12)).py_4());
        if let Some(doc) = &self.lyrics.document {
            lines = lines.child(
                div()
                    .text_size(px(if full { scale * 1.45 } else { scale }))
                    .line_height(px(if full { scale * 2.0 } else { scale * 1.45 }))
                    .child(doc.clone()),
            );
            panel = panel.child(
                row()
                    .gap_2()
                    .flex_wrap()
                    .child(
                        button("read-another", "Open file", p, false)
                            .on_click(cx.listener(|this, _, _, cx| this.read_text(cx))),
                    )
                    .child(
                        button("close-doc", "Close file", p, false).on_click(cx.listener(
                            |this, _, _, cx| {
                                this.lyrics.document = None;
                                this.lyrics.current.set(None);
                                this.lyrics.scroll = ScrollHandle::new();
                                cx.notify()
                            },
                        )),
                    ),
            );
        } else {
            if let Some(item) = active {
                panel = panel.child(
                    row()
                        .gap_3()
                        .flex_shrink_0()
                        .child(self.art.view(&item.image, 46., p))
                        .child(
                            col()
                                .flex_1()
                                .child(bold(item.title.clone(), 15., p.ink))
                                .child(label(item.artist.clone(), 13., p.sub)),
                        ),
                );
            }
            if demo {
                let now = self.lyrics.active(self.player.position());
                if self.lyrics.current.replace(now) != now
                    && let Some(index) = now
                {
                    // GPUI computes the offset relative to the last painted viewport.
                    let view = cx.weak_entity();
                    window.on_next_frame(move |_, cx| {
                        let _ = view.update(cx, |this, cx| {
                            if this.lyrics.current.get() == Some(index)
                                && this.lyrics.document.is_none()
                            {
                                this.lyrics.scroll.scroll_to_top_of_item(
                                    index.saturating_sub(if full { 4 } else { 3 }),
                                );
                                cx.notify();
                            }
                        });
                    });
                }
                let size = if full { scale * 1.65 } else { scale };
                for (index, line) in self.lyrics.lines.iter().enumerate() {
                    let instant = line.instant;
                    let color = if Some(index) == now {
                        p.accent
                    } else if Some(index) < now {
                        p.sub
                    } else {
                        p.faint
                    };
                    lines = lines.child(
                        div()
                            .id(("verse", index))
                            .cursor_pointer()
                            .text_size(px(size))
                            .line_height(px(size * 1.35))
                            .font_weight(FontWeight::BOLD)
                            .text_color(color)
                            .hover(move |v| v.text_color(p.ink))
                            .flex_shrink_0()
                            .child(line.text.clone())
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.control(Control::Seek(instant), cx)
                            })),
                    );
                }
                lines = lines.child(div().h(px(100.)).flex_shrink_0());
                panel = panel.child(label(
                    "Original demo lyrics · click a line to seek",
                    12.,
                    p.sub,
                ));
            } else if matches!(self.mode, Mode::Demo(_)) {
                lines = lines.child(paragraph(
                    "Timed demo lyrics are available for Low Water.",
                    p,
                ));
                if let Some(song) = self.catalog.get("demo:track:0-0") {
                    lines = lines.child(
                        button("play-demo-lyrics", "Play Low Water", p, true).on_click(
                            cx.listener(move |this, _, _, cx| {
                                this.control(Control::Play(song.clone()), cx)
                            }),
                        ),
                    );
                }
            } else {
                lines=lines.child(paragraph("Spotify’s Web API does not provide lyrics. Open the song in Spotify to check availability.",p));
                if let Some(url) = active.and_then(|song| song.link()) {
                    lines = lines.child(
                        row().child(
                            button("lyrics-spotify", "Open in Spotify", p, true)
                                .on_click(move |_, _, _| crate::launch::open_url(&url)),
                        ),
                    );
                } else {
                    lines =
                        lines.child(row().child(
                            button("lyrics-desktop", "Open Spotify desktop", p, true).on_click(
                                cx.listener(|this, _, _, cx| this.launch_desktop(None, cx)),
                            ),
                        ));
                }
            }
            panel = panel.child(lines).child(
                row().child(
                    button("open-doc", "Open plain text", p, false)
                        .on_click(cx.listener(|this, _, _, cx| this.read_text(cx))),
                ),
            );
            return panel;
        }
        panel.child(lines)
    }
}

#[cfg(test)]
mod tests {
    use super::{Lyrics, parse};
    #[test]
    fn demo_timestamps_and_boundaries() {
        let lyrics = Lyrics {
            lines: parse("[01:10.5]Second\n[00:02.01]First\n[10:84.04]invalid\nNonsense"),
            ..Default::default()
        };
        assert_eq!(lyrics.lines.len(), 2);
        assert_eq!(lyrics.lines[0].text, "First");
        assert_eq!(lyrics.active(2009), None);
        assert_eq!(lyrics.active(2010), Some(0));
        assert_eq!(lyrics.active(70500), Some(1));
        assert_eq!(Lyrics::demo().lines.len(), 24);
    }
}
