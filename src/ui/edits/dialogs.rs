use super::*;
use crate::ui::settings::paragraph;
use std::io::Read;

impl Music {
    pub(in crate::ui) fn item_menu(&mut self, item: Media, cx: &mut Context<Self>) {
        self.dialog = Some(Dialog::Item(item));
        cx.notify()
    }
    pub(in crate::ui) fn dismiss_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.dialog = None;
        self.focus.focus(window, cx);
        cx.notify()
    }
    pub(in crate::ui) fn edit_dialog(
        &mut self,
        original: Option<Media>,
        songs: Vec<Media>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.can_edit() {
            self.notice("Connect your account to manage playlists", cx);
            return;
        }
        self.title_input.update(cx, |field, cx| {
            field.set(original.as_ref().map_or("", |i| i.title.as_str()), cx)
        });
        self.details_input.update(cx, |field, cx| {
            field.set(original.as_ref().map_or("", |i| i.description.as_str()), cx)
        });
        self.dialog = Some(Dialog::Details(original, songs));
        self.title_input.focus_handle(cx).focus(window, cx);
        cx.notify()
    }
    pub(in crate::ui) fn cycle_fields(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if matches!(self.dialog, Some(Dialog::Details(_, _))) {
            let field = if self.title_input.read(cx).focused(window) {
                &self.details_input
            } else {
                &self.title_input
            };
            field.focus_handle(cx).focus(window, cx);
        }
    }
    pub(in crate::ui) fn submit_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let edit = match self.dialog.as_ref() {
            Some(Dialog::Details(original, songs)) => {
                let title = self.title_input.read(cx).value().trim().to_string();
                let description = self.details_input.read(cx).value().trim().to_string();
                if title.is_empty()
                    || title.chars().count() > 100
                    || description.chars().count() > 300
                {
                    self.notice(
                        "Use a name of 1–100 characters and a description of up to 300",
                        cx,
                    );
                    return;
                }
                if let Some(playlist) = original {
                    Edit::Details {
                        playlist: playlist.clone(),
                        title,
                        description,
                    }
                } else {
                    Edit::Create {
                        title,
                        description,
                        tracks: songs.clone(),
                    }
                }
            }
            Some(Dialog::Confirm(_, _, edit)) => edit.clone(),
            _ => return,
        };
        self.dismiss_dialog(window, cx);
        self.edit(edit, cx);
    }
    fn cover_picker(&mut self, playlist: Media, cx: &mut Context<Self>) {
        let receiver = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Choose a JPEG cover".into()),
        });
        cx.spawn(async move |this, cx| {
            let paths = match receiver.await {
                Ok(Ok(Some(paths))) => paths,
                Ok(Ok(None)) => return,
                _ => {
                    let _ = this.update(cx, |this, cx| {
                        this.notice("The desktop file picker is unavailable", cx)
                    });
                    return;
                }
            };
            let Some(path) = paths.into_iter().next() else {
                return;
            };
            let bytes = cx
                .background_executor()
                .spawn(async move {
                    let mut bytes = vec![];
                    if !path.is_file() {
                        return None;
                    }
                    std::fs::File::open(path)
                        .ok()?
                        .take(192 * 1024 + 1)
                        .read_to_end(&mut bytes)
                        .ok()?;
                    (bytes.len() <= 192 * 1024
                        && image::guess_format(&bytes).ok() == Some(image::ImageFormat::Jpeg))
                    .then_some(bytes)
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                if let Some(jpg) = bytes {
                    this.dialog = Some(Dialog::Confirm(
                        "Upload new artwork?".into(),
                        format!(
                            "Replace the cover of {} with your selected JPEG.",
                            playlist.title
                        ),
                        Edit::Cover(playlist, jpg),
                    ));
                    cx.notify()
                } else {
                    this.notice("Choose a JPEG cover of at most 192 KiB", cx);
                }
            });
        })
        .detach();
    }

    fn menu_action(
        &self,
        title: &'static str,
        glyph: &'static str,
        p: Palette,
        cx: &mut Context<Self>,
        action: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) -> Stateful<Div> {
        row()
            .id(title)
            .h(px(39.))
            .px_3()
            .gap_3()
            .flex_shrink_0()
            .rounded(px(7.))
            .cursor_pointer()
            .hover(move |s| s.bg(p.raised))
            .child(icon(glyph, 17., p.sub))
            .child(label(title, 14., p.ink))
            .on_click(cx.listener(move |this, _, window, cx| {
                this.dismiss_dialog(window, cx);
                action(this, window, cx);
            }))
    }

    fn item_actions(&self, item: &Media, p: Palette, cx: &mut Context<Self>) -> Div {
        let mut body = col().gap_1().flex_shrink_0();
        let current = item.clone();
        let play = if item.kind == Kind::Track {
            "Play track"
        } else {
            "Open collection"
        };
        body = body.child(self.menu_action(play, "play", p, cx, move |this, _, cx| {
            this.open(current.clone(), cx)
        }));
        match item.kind {
            Kind::Track => {
                let tracks = if self.marked.len() > 1
                    && self.selection().iter().any(|t| t.uri == item.uri)
                {
                    self.selection()
                } else {
                    vec![item.clone()]
                };
                let songs = tracks.clone();
                body = body.child(self.menu_action(
                    "Put first in local queue",
                    "next",
                    p,
                    cx,
                    move |this, _, cx| this.enqueue_local(songs.clone(), true, cx),
                ));
                let songs = tracks.clone();
                body = body.child(self.menu_action(
                    "Add to local queue",
                    "queue",
                    p,
                    cx,
                    move |this, _, cx| this.enqueue_local(songs.clone(), false, cx),
                ));
                if self.player.backend == Backend::Connect
                    && !self.player.restricted
                    && let Some(device_id) = self.player.device_id.clone()
                {
                    let song = item.clone();
                    body = body.child(self.menu_action(
                        "Add track to Spotify queue",
                        "devices",
                        p,
                        cx,
                        move |this, _, cx| {
                            this.edit(
                                Edit::Enqueue {
                                    track: song.clone(),
                                    device_id: device_id.clone(),
                                },
                                cx,
                            )
                        },
                    ));
                }
                if self.can_edit() {
                    body = body.child(self.menu_action(
                        "Add to playlist",
                        "playlist",
                        p,
                        cx,
                        move |this, _, cx| this.choose_playlist(tracks.clone(), cx),
                    ));
                    let song = item.clone();
                    let like = if self.catalog.liked(&item.uri) {
                        "Remove from Liked Songs"
                    } else {
                        "Save to Liked Songs"
                    };
                    body =
                        body.child(self.menu_action(like, "heart", p, cx, move |this, _, cx| {
                            this.like(song.clone(), cx)
                        }));
                }
                if self.page == Page::Queue
                    || (self.can_edit() && self.collection_item().is_some_and(|i| self.mine(&i)))
                {
                    body = body.child(self.menu_action(
                        "Remove selection",
                        "minus",
                        p,
                        cx,
                        |this, _, cx| this.remove_selected(cx),
                    ));
                }
                for (uri, title, name, kind, glyph) in [
                    (
                        &item.album_uri,
                        &item.album,
                        "Go to album",
                        Kind::Album,
                        "album",
                    ),
                    (
                        &item.artist_uri,
                        &item.artist,
                        "Go to artist",
                        Kind::Artist,
                        "artist",
                    ),
                ] {
                    if uri.is_empty() {
                        continue;
                    }
                    let target = self.catalog.get(uri).unwrap_or_else(|| {
                        catalog::Item {
                            uri: uri.clone(),
                            title: title.clone(),
                            kind,
                            image: if kind == Kind::Album {
                                item.image.clone()
                            } else {
                                String::new()
                            },
                            ..Default::default()
                        }
                        .into()
                    });
                    body = body.child(self.menu_action(name, glyph, p, cx, move |this, _, cx| {
                        this.open(target.clone(), cx)
                    }));
                }
            }
            Kind::Playlist => {
                let title = if self.prefs.pins.contains(&item.uri) {
                    "Unpin from Home"
                } else {
                    "Pin to Home"
                };
                let list = item.clone();
                body = body.child(
                    self.menu_action(title, "pin", p, cx, move |this, _, cx| this.pin(&list, cx)),
                );
                if self.can_edit() {
                    let list = item.clone();
                    body = body.child(self.menu_action(
                        "Duplicate playlist",
                        "plus",
                        p,
                        cx,
                        move |this, window, cx| {
                            if this.page != Page::Open(list.uri.clone())
                                || !this.complete_playlist()
                            {
                                this.open(list.clone(), cx);
                                this.notice("Load all playlist tracks before duplicating", cx);
                                return;
                            }
                            this.edit_dialog(
                                None,
                                this.catalog.list(&this.page).to_vec(),
                                window,
                                cx,
                            );
                            this.title_input.update(cx, |field, cx| {
                                field.set(&format!("{} (copy)", list.title), cx)
                            });
                            this.details_input
                                .update(cx, |field, cx| field.set(&list.description, cx));
                        },
                    ));
                    if self.mine(item) {
                        let list = item.clone();
                        body = body.child(self.menu_action(
                            "Edit name and description",
                            "playlist",
                            p,
                            cx,
                            move |this, window, cx| {
                                this.edit_dialog(Some(list.clone()), vec![], window, cx)
                            },
                        ));
                        if self.mode == Mode::Normal {
                            let list = item.clone();
                            body = body.child(self.menu_action(
                                "Change playlist artwork",
                                "album",
                                p,
                                cx,
                                move |this, _, cx| this.cover_picker(list.clone(), cx),
                            ));
                        }
                    }
                    if self
                        .catalog
                        .list(&Page::Playlists)
                        .iter()
                        .any(|i| i.uri == item.uri)
                    {
                        let list = item.clone();
                        body=body.child(self.menu_action("Remove playlist from library","minus",p,cx,move|this,_,cx|{
                            this.dialog=Some(Dialog::Confirm("Remove playlist?".into(),format!("Remove “{}” from your library? People with a link may still have access. This cannot be undone here.",list.title),Edit::Unfollow(list.clone())));
                            cx.notify()
                        }));
                    }
                }
            }
            _ => {}
        }
        if let Some(url) = item.link() {
            let link = url.clone();
            body = body
                .child(
                    self.menu_action("Copy Spotify link", "link", p, cx, move |this, _, cx| {
                        cx.write_to_clipboard(ClipboardItem::new_string(link.clone()));
                        this.notice("Copied Spotify link", cx)
                    }),
                )
                .child(
                    self.menu_action("Open in Spotify", "exit", p, cx, move |_, _, _| {
                        crate::launch::open_url(&url)
                    }),
                );
        }
        body
    }

    pub(in crate::ui) fn dialog_view(
        &self,
        dialog: &Dialog,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let title = match dialog {
            Dialog::Item(item) => item.title.clone(),
            Dialog::Choose(_) => "Add to playlist".into(),
            Dialog::Check(_, _) => "Checking for duplicates…".into(),
            Dialog::Confirm(title, _, _) => title.clone(),
            Dialog::Details(None, _) => "Create private playlist".into(),
            Dialog::Details(Some(_), _) => "Edit playlist".into(),
        };
        let mut body = col()
            .id("dialog-body")
            .overflow_y_scroll()
            .min_h_0()
            .gap_3();
        match dialog {
            Dialog::Item(item) => body = body.child(self.item_actions(item, p, cx)),
            Dialog::Check(item, _) => {
                body = body.child(paragraph(
                    format!(
                        "Reading {}. You can cancel before anything is added.",
                        item.title
                    ),
                    p,
                ))
            }
            Dialog::Confirm(_, message, _) => body = body.child(paragraph(message.clone(), p)),
            Dialog::Details(_, songs) => {
                if !songs.is_empty() {
                    body = body.child(paragraph(format!("{} tracks selected", songs.len()), p));
                }
                for (name, field) in [
                    ("Name", &self.title_input),
                    ("Description", &self.details_input),
                ] {
                    body = body.child(
                        col()
                            .flex_shrink_0()
                            .gap_1()
                            .child(label(name, 13., p.sub))
                            .child(
                                row()
                                    .px_3()
                                    .h(px(42.))
                                    .rounded(px(8.))
                                    .bg(p.raised)
                                    .child(field.clone()),
                            ),
                    );
                }
            }
            Dialog::Choose(tracks) => {
                let copy = tracks.clone();
                body = body.child(self.menu_action(
                    "New private playlist",
                    "plus",
                    p,
                    cx,
                    move |this, window, cx| this.edit_dialog(None, copy.clone(), window, cx),
                ));
                for (number, item) in self
                    .catalog
                    .list(&Page::Playlists)
                    .iter()
                    .filter(|i| self.mine(i))
                    .enumerate()
                {
                    let list = item.clone();
                    let songs = tracks.clone();
                    body = body.child(
                        row()
                            .id(("choose", number))
                            .p_2()
                            .gap_3()
                            .cursor_pointer()
                            .hover(move |s| s.bg(p.raised))
                            .rounded(px(8.))
                            .flex_shrink_0()
                            .child(self.art.view(&item.image, 34., p))
                            .child(label(item.title.clone(), 14., p.ink))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.add_to(list.clone(), songs.clone(), cx)
                            })),
                    );
                }
                if self.connection.cursors.contains_key(&Page::Playlists) {
                    body = body.child(button("more-lists", "Load more", p, false).on_click(
                        cx.listener(|this, _, _, _| this.request(Page::Playlists, true, false)),
                    ));
                }
            }
        }
        center()
            .id("modal")
            .absolute()
            .inset_0()
            .occlude()
            .bg(black().opacity(0.61))
            .on_click(cx.listener(|this, _, window, cx| this.dismiss_dialog(window, cx)))
            .child(
                col()
                    .id("dialog")
                    .occlude()
                    .on_click(|_, _, cx| cx.stop_propagation())
                    .w(px(420.))
                    .max_w(relative(0.9))
                    .max_h(relative(0.82))
                    .shadow_lg()
                    .p(px(20.))
                    .rounded(px(15.))
                    .bg(p.panel)
                    .border_1()
                    .border_color(p.rule)
                    .gap_3()
                    .child(
                        row()
                            .justify_between()
                            .gap_2()
                            .flex_shrink_0()
                            .child(bold(title, 19., p.ink).flex_1())
                            .child(icon_button("close-dialog", "close", p.sub).on_click(
                                cx.listener(|this, _, window, cx| this.dismiss_dialog(window, cx)),
                            )),
                    )
                    .child(body)
                    .when(
                        matches!(dialog, Dialog::Confirm(..) | Dialog::Details(..)),
                        |v| {
                            v.child(
                                row()
                                    .justify_end()
                                    .gap_3()
                                    .pt_1()
                                    .flex_shrink_0()
                                    .child(button("cancel", "Cancel", p, false).on_click(
                                        cx.listener(|this, _, window, cx| {
                                            this.dismiss_dialog(window, cx)
                                        }),
                                    ))
                                    .child(
                                        button(
                                            "save",
                                            if matches!(dialog, Dialog::Details(..)) {
                                                "Save"
                                            } else {
                                                "Confirm"
                                            },
                                            p,
                                            true,
                                        )
                                        .on_click(
                                            cx.listener(|this, _, window, cx| {
                                                this.submit_dialog(window, cx)
                                            }),
                                        ),
                                    ),
                            )
                        },
                    ),
            )
    }
}
