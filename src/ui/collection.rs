use super::settings::paragraph;
use super::*;
use crate::catalog::time;

#[derive(Clone)]
pub(super) struct RowDrag {
    pub from: usize,
    pub item: Media,
    pub selected: bool,
    p: Palette,
}
impl Render for RowDrag {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        row()
            .bg(self.p.raised)
            .rounded(px(8.))
            .h(px(36.))
            .px_3()
            .gap_2()
            .shadow_lg()
            .child(icon("music", 16., self.p.accent))
            .child(
                bold(
                    if self.selected {
                        "Selected tracks".into()
                    } else {
                        self.item.title.clone()
                    },
                    13.,
                    self.p.ink,
                )
                .max_w(px(190.)),
            )
    }
}

impl Music {
    pub(super) fn drag_tracks(&self, drag: &RowDrag) -> Vec<Media> {
        if drag.selected {
            self.selection()
        } else {
            vec![drag.item.clone()]
        }
    }
    pub(super) fn track_row(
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
        let menu = item.clone();
        let context = item.clone();
        let chosen = selectable
            && (if self.marked.is_empty() {
                self.selected == index
            } else {
                self.marked.contains(&index)
            });
        let wide = self.center_width() > 640.;
        let narrow = self.center_width() < 460.;
        let playable = item.kind == Kind::Track;
        let mut entry = row()
            .id(("track", index))
            .w_full()
            .h(px(55.))
            .px(px(if narrow { 3. } else { 10. }))
            .gap(px(if narrow { 7. } else { 13. }))
            .flex_shrink_0()
            .rounded(px(7.))
            .cursor_pointer()
            .when(chosen, |v| {
                v.bg(if self.marked.is_empty() {
                    p.raised
                } else {
                    p.accent.opacity(0.14)
                })
            })
            .hover(move |v| v.bg(p.sub.opacity(0.105)))
            .when(!narrow, |v| {
                v.child(if active {
                    center().w(px(22.)).child(icon("wave", 15., p.accent))
                } else if chosen && !self.marked.is_empty() {
                    center().w(px(22.)).child(icon("check", 16., p.accent))
                } else {
                    label((index + 1).to_string(), 12., p.faint)
                        .text_center()
                        .w(px(22.))
                })
            })
            .child(
                self.art
                    .view(&item.image, if narrow { 33. } else { 39. }, p),
            )
            .child(
                col()
                    .flex_1()
                    .child(bold(
                        item.title.clone(),
                        14.,
                        if active { p.accent } else { p.ink },
                    ))
                    .child(label(item.subtitle(), 12., p.sub)),
            )
            .when(wide && playable, |v| {
                v.child(label(item.album.clone(), 13., p.sub).flex_1().min_w_0())
            })
            .when(playable && self.can_edit() && !narrow, |v| {
                v.child(
                    icon_button(
                        ("like", index),
                        if liked { "liked" } else { "heart" },
                        if liked { p.accent } else { p.faint },
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        this.like(like.clone(), cx)
                    })),
                )
            })
            .when(!narrow, |v| {
                v.child(
                    label(
                        if playable {
                            time(item.duration)
                        } else {
                            item.kind.name().into()
                        },
                        12.,
                        p.faint,
                    )
                    .w(px(54.))
                    .text_right(),
                )
            })
            .child(
                icon_button(("options", index), "more", p.faint).on_click(cx.listener(
                    move |this, _, _, cx| {
                        cx.stop_propagation();
                        if selectable && !this.marked.contains(&index) {
                            this.select_row(index, Modifiers::default());
                        }
                        this.item_menu(menu.clone(), cx);
                    },
                )),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, _, _, cx| {
                    if selectable && !this.marked.contains(&index) {
                        this.select_row(index, Modifiers::default());
                    }
                    this.item_menu(context.clone(), cx)
                }),
            );
        if playable {
            entry = entry.on_drag(
                RowDrag {
                    item: item.clone(),
                    from: index,
                    selected: selectable && self.marked.contains(&index),
                    p,
                },
                |drag, _, _, cx| cx.new(|_| drag.clone()),
            );
            if selectable {
                entry = entry.on_drop(cx.listener(move |this, drag: &RowDrag, _, cx| {
                    this.move_row(drag.from, index, cx)
                }));
            }
        }
        entry.on_click(cx.listener(move |this, e: &ClickEvent, window, cx| {
            this.focus.focus(window, cx);
            if selectable {
                this.select_row(index, e.modifiers());
            }
            if (!selectable || !playable || e.click_count() > 1)
                && !e.modifiers().control
                && !e.modifiers().shift
            {
                this.open(item.clone(), cx);
            }
            cx.notify();
        }))
    }

    fn command_rows(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        let commands = self.command_list();
        let count = commands.len();
        col()
            .flex_1()
            .min_h_0()
            .when(count == 0, |v| {
                v.child(paragraph("No matching commands", p))
            })
            .child(
                uniform_list(
                    "commands",
                    count,
                    cx.processor(move |this, range: std::ops::Range<usize>, _, cx| {
                        range
                            .filter_map(|index| {
                                commands.get(index).copied().map(|cmd| {
                                    row()
                                        .id(("command", index))
                                        .w_full()
                                        .justify_between()
                                        .px_3()
                                        .h(px(45.))
                                        .rounded(px(8.))
                                        .cursor_pointer()
                                        .when(this.selected == index, |v| v.bg(p.raised))
                                        .hover(move |v| v.bg(p.accent.opacity(0.1)))
                                        .child(label(cmd.title(), 14., p.ink))
                                        .child(label(
                                            cmd.keys(&this.prefs)
                                                .split_whitespace()
                                                .map(keyboard::pretty)
                                                .collect::<Vec<_>>()
                                                .join("  /  "),
                                            13.,
                                            p.sub,
                                        ))
                                        .on_click(cx.listener(move |this, _, window, cx| {
                                            this.run_command(cmd, window, cx)
                                        }))
                                })
                            })
                            .collect::<Vec<_>>()
                    }),
                )
                .track_scroll(&self.list)
                .flex_1()
                .min_h_0(),
            )
    }

    fn tools(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        let page = self.page.clone();
        let mine = self.collection_item().is_some_and(|i| self.mine(&i));
        let queue = page == Page::Queue;
        let mut tools = row().flex_wrap().gap_2().mb_3().flex_shrink_0();
        if let Some(media) = self.collection_item() {
            if media.kind == Kind::Playlist {
                let list = media.clone();
                let pinned = self.prefs.pins.contains(&list.uri);
                tools = tools.child(
                    icon_button("pin", "pin", if pinned { p.accent } else { p.sub })
                        .on_click(cx.listener(move |this, _, _, cx| this.pin(&list, cx))),
                );
            }
            tools = tools
                .child(icon_button("collection-actions", "more", p.sub).on_click(
                    cx.listener(move |this, _, _, cx| this.item_menu(media.clone(), cx)),
                ));
        }
        if self.can_edit() && page == Page::Playlists {
            tools = tools.child(button("new-list", "New playlist", p, true).on_click(
                cx.listener(|this, _, window, cx| this.edit_dialog(None, vec![], window, cx)),
            ));
        }
        if !self.marked.is_empty() {
            tools = tools.child(bold(
                format!("{} selected", self.marked.len()),
                13.,
                p.accent,
            ));
            if !queue {
                tools = tools.child(
                    button("enqueue-many", "Queue", p, true)
                        .on_click(cx.listener(|this, _, _, cx| this.queue_selection(false, cx))),
                );
            }
            if self.can_edit() {
                tools = tools.child(button("add-many", "Add to playlist", p, false).on_click(
                    cx.listener(|this, _, _, cx| this.choose_playlist(this.selection(), cx)),
                ));
            }
            if mine || queue {
                tools = tools.child(
                    button("remove-many", "Remove", p, false)
                        .on_click(cx.listener(|this, _, _, cx| this.remove_selected(cx))),
                );
            }
            return tools.child(icon_button("clear-selection", "close", p.sub).on_click(
                cx.listener(|this, _, _, cx| {
                    this.marked.clear();
                    cx.notify()
                }),
            ));
        }
        let sequence = matches!(self.player.backend, Backend::Connect | Backend::Demo)
            && !self.player.restricted;
        let context = self
            .collection_item()
            .is_some_and(|item| matches!(item.kind, Kind::Album | Kind::Playlist))
            && self.sort == Sort::Original
            && self.filter.is_none();
        if (sequence || context) && self.rows.iter().any(|i| i.kind == Kind::Track) {
            tools = tools
                .child(
                    button(
                        "start-list",
                        if queue { "Play queue" } else { "Play" },
                        p,
                        true,
                    )
                    .on_click(cx.listener(|this, _, _, cx| this.play_list(false, cx))),
                )
                .when(sequence, |v| {
                    v.child(
                        button("shuffle-once", "Shuffle once", p, false)
                            .on_click(cx.listener(|this, _, _, cx| this.play_list(true, cx))),
                    )
                });
        }
        if queue && !self.queue.is_empty() {
            if self.can_edit() {
                tools = tools.child(button("save-queue", "Save as playlist", p, false).on_click(
                    cx.listener(|this, _, window, cx| {
                        this.edit_dialog(None, this.queue.clone(), window, cx)
                    }),
                ));
            }
            tools = tools.child(
                button("clear-queue", "Clear", p, false)
                    .on_click(cx.listener(|this, _, _, cx| this.clear_queue(cx))),
            );
        }
        if !self.rows.is_empty() || self.filter.is_some() {
            tools = tools.child(div().flex_grow(1.));
            if !queue {
                tools = tools.child(
                    row()
                        .id("sort")
                        .gap_1()
                        .cursor_pointer()
                        .px_2()
                        .h(px(31.))
                        .rounded(px(6.))
                        .hover(move |s| s.bg(p.raised))
                        .child(icon("sort", 16., p.sub))
                        .child(label(self.sort.label(), 13., p.sub))
                        .on_click(cx.listener(|this, _, _, cx| this.cycle_sort(cx))),
                );
            }
            if page != Page::Search {
                tools = tools.child(
                    icon_button("filter", "search", p.sub)
                        .on_click(cx.listener(|this, _, window, cx| this.filter_list(window, cx))),
                );
            }
        }
        if self.connection.online && page.cacheable() {
            tools = tools.child(
                icon_button("update", "refresh", p.sub).on_click(cx.listener(
                    move |this, _, _, cx| {
                        this.request(page.clone(), false, true);
                        cx.notify()
                    },
                )),
            );
        }
        tools
    }

    pub(super) fn collection(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        let commands = self.palette();
        let parent = self.collection_item();
        let title = if commands {
            "Command palette".to_string()
        } else if self.page == Page::Queue {
            "Local queue".into()
        } else {
            parent
                .as_ref()
                .map_or_else(|| self.page.label().to_owned(), |i| i.title.clone())
        };
        let loading = self.connection.loading.contains(&self.page)
            || self.page == Page::Search && self.connection.searching;
        let count = self.visible_count();
        let info = match self.connection.totals.get(&self.page) {
            Some(&n) if n != count => format!("{count} of {n}"),
            _ => format!("{count} {}", if count == 1 { "item" } else { "items" }),
        };
        let mut body = col()
            .p(px(if self.center_width() < 500. { 13. } else { 22. }))
            .size_full()
            .child(
                row()
                    .gap_3()
                    .mb_3()
                    .flex_shrink_0()
                    .when_some(parent.as_ref(), |v, item| {
                        v.child(self.art.view(&item.image, 60., p))
                    })
                    .child(
                        col()
                            .flex_1()
                            .child(bold(
                                title,
                                if self.center_width() < 490. { 22. } else { 28. },
                                p.ink,
                            ))
                            .when_some(parent.as_ref(), |v, item| {
                                v.child(label(
                                    if item.description.is_empty() {
                                        item.subtitle()
                                    } else {
                                        item.description.clone()
                                    },
                                    13.,
                                    p.sub,
                                ))
                            }),
                    )
                    .child(label(
                        if loading { "Loading…".into() } else { info },
                        13.,
                        p.faint,
                    )),
            );
        if commands {
            return body.child(self.command_rows(p, cx));
        }
        if self.page == Page::Queue {
            body=body.child(paragraph("Build a play order here. Playing it replaces the active context. Spotify’s upcoming tracks are in the queue panel.",p).mb_3().flex_shrink_0());
        }
        if self.page == Page::Search && self.query.trim().is_empty() {
            body = body.child(
                paragraph(
                    "Use @ for artists, # for playlists, liked: for saved songs or > for commands.",
                    p,
                )
                .mb_3()
                .flex_shrink_0(),
            );
        }
        body = body.child(self.tools(p, cx));
        if self.filter.is_some() {
            body = body.child(
                row()
                    .bg(p.raised)
                    .rounded(px(9.))
                    .h(px(39.))
                    .flex_shrink_0()
                    .px_3()
                    .mb_2()
                    .gap_2()
                    .child(icon("search", 16., p.sub))
                    .child(self.filter_input.clone())
                    .child(
                        icon_button("clear-filter", "close", p.sub).on_click(cx.listener(
                            |this, _, window, cx| {
                                this.focus.focus(window, cx);
                                this.clear_filter(cx)
                            },
                        )),
                    ),
            );
        }
        if count == 0 {
            let message = if loading {
                "Loading music…"
            } else if let Some(error) = self.connection.failures.get(&self.page) {
                error.as_str()
            } else if self.filter.is_some() {
                "No matches. Try another filter."
            } else if self.page == Page::Queue {
                "Press Shift + Enter on a track to add it here."
            } else if self.page == Page::Search
                && self.mode == Mode::Normal
                && !self.connection.online
            {
                "Paste a Spotify link, or sign in to search the catalog."
            } else if !self.can_edit() {
                "Connect Spotify to browse this library."
            } else if self.page == Page::Search {
                "No matching music."
            } else {
                "No music here yet."
            };
            body = body.child(
                col()
                    .flex_1()
                    .justify_center()
                    .items_center()
                    .gap_3()
                    .child(icon("music", 38., p.faint))
                    .child(paragraph(message.to_owned(), p).text_center())
                    .when(!self.can_edit() && self.page != Page::Queue, |v| {
                        v.child(
                            button("empty-connect", "Account settings", p, true).on_click(
                                cx.listener(|this, _, _, cx| this.go(Page::Settings, cx)),
                            ),
                        )
                    }),
            );
        } else {
            body = body.child(
                uniform_list(
                    "tracks",
                    count,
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
            );
        }
        if self.connection.cursors.contains_key(&self.page) && !loading {
            body = body.child(row().justify_center().mt_2().child(
                button("next-batch", "Load more", p, false).on_click(cx.listener(
                    |this, _, _, cx| {
                        this.request(this.page.clone(), true, false);
                        cx.notify()
                    },
                )),
            ));
        }
        body
    }
}
