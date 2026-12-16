use super::*;

#[derive(Clone, Copy, Default, PartialEq)]
pub(super) enum Sort {
    #[default]
    Original,
    Title,
    Artist,
    Album,
    Duration,
}
impl Sort {
    pub fn next(self) -> Self {
        match self {
            Self::Original => Self::Title,
            Self::Title => Self::Artist,
            Self::Artist => Self::Album,
            Self::Album => Self::Duration,
            Self::Duration => Self::Original,
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Original => "Original",
            Self::Title => "Title",
            Self::Artist => "Artist",
            Self::Album => "Album",
            Self::Duration => "Duration",
        }
    }
}
#[derive(Default)]
pub(super) struct Visit {
    pub page: Page,
    pub selected: usize,
    pub offset: f32,
    pub query: String,
    pub sort: Sort,
    pub filter: Option<String>,
}

impl Music {
    pub(super) fn visit(&self) -> Visit {
        let scroll = if self.page == Page::Home {
            self.home_scroll.offset()
        } else {
            self.list.0.borrow().base_handle.offset()
        };
        Visit {
            page: self.page.clone(),
            selected: self.selected,
            offset: scroll.y.into(),
            query: self.query.clone(),
            filter: self.filter.clone(),
            sort: self.sort,
        }
    }

    pub(super) fn go(&mut self, page: Page, cx: &mut Context<Self>) {
        if self.page != page {
            if self.history.len() >= 64 {
                self.history.remove(0);
            }
            self.history.push(self.visit());
            self.forward.clear();
            let visit = Visit {
                page,
                query: self.query.clone(),
                ..Default::default()
            };
            self.show(visit, cx);
        }
        cx.notify()
    }
    pub(super) fn show(&mut self, visit: Visit, cx: &mut Context<Self>) {
        self.page = visit.page;
        self.selected = visit.selected;
        self.marked.clear();
        self.filter = visit.filter;
        self.sort = visit.sort;
        self.query = visit.query;
        self.remote_results.clear();
        self.connection.searching = false;
        self.debounce = None;
        self.recording = None;
        self.list = UniformListScrollHandle::new();
        self.home_scroll = ScrollHandle::new();
        let offset = point(px(0.), px(visit.offset.min(0.)));
        if self.page == Page::Home {
            self.home_scroll.set_offset(offset);
        } else {
            self.list.0.borrow().base_handle.set_offset(offset);
        }
        self.input
            .update(cx, |input, cx| input.set(&self.query, cx));
        self.filter_input.update(cx, |input, cx| {
            input.set(self.filter.as_deref().unwrap_or_default(), cx)
        });
        self.update_rows();
        if self.page == Page::Search {
            self.start_search(cx);
        }
        if self.page == Page::Queue && self.connection.online {
            self.connection.send(Job::Queue);
        }
        self.request(self.page.clone(), false, false);
        self.check_likes();
    }

    pub(super) fn back(&mut self, reverse: bool, cx: &mut Context<Self>) {
        let dest = if reverse {
            self.forward.pop()
        } else {
            self.history.pop()
        };
        if let Some(visit) = dest {
            if reverse {
                self.history.push(self.visit());
            } else {
                self.forward.push(self.visit());
            }
            self.show(visit, cx);
            cx.notify();
        }
    }

    pub(super) fn update_rows(&mut self) {
        self.rows = match self.page {
            Page::Search if self.query.trim_start().starts_with('>') => Arc::default(),
            Page::Search => {
                let start = Instant::now();
                let mut local = self.catalog.search(&self.query);
                self.search_time = Some(start.elapsed());
                let mut seen: std::collections::HashSet<_> =
                    local.iter().map(|i| i.uri.clone()).collect();
                local.extend(
                    self.remote_results
                        .iter()
                        .filter(|i| seen.insert(i.uri.clone()))
                        .cloned(),
                );
                Arc::new(local)
            }
            Page::Queue => Arc::new(self.queue.clone()),
            _ => self.catalog.snapshot(&self.page),
        };
        if let Some(text) = &self.filter
            && !text.trim().is_empty()
        {
            let needle = text.trim().to_lowercase();
            Arc::make_mut(&mut self.rows).retain(|i| {
                [&i.title, &i.artist, &i.album]
                    .iter()
                    .any(|v| v.to_lowercase().contains(&needle))
            });
        }
        match self.sort {
            Sort::Original => {}
            Sort::Title => {
                Arc::make_mut(&mut self.rows).sort_by_cached_key(|i| i.title.to_lowercase())
            }
            Sort::Artist => {
                Arc::make_mut(&mut self.rows).sort_by_cached_key(|i| i.artist.to_lowercase())
            }
            Sort::Album => {
                Arc::make_mut(&mut self.rows).sort_by_cached_key(|i| i.album.to_lowercase())
            }
            Sort::Duration => Arc::make_mut(&mut self.rows).sort_by_key(|i| i.duration),
        }
        self.selected = self.selected.min(self.visible_count().saturating_sub(1));
        self.marked.clear();
    }

    pub(super) fn search(&mut self, commands: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.go(Page::Search, cx);
        if commands || self.query.starts_with('>') {
            self.query = if commands { ">".into() } else { String::new() };
            self.input
                .update(cx, |input, cx| input.set(&self.query, cx));
            self.start_search(cx);
        }
        self.input.focus_handle(cx).focus(window, cx);
        if !commands && !self.query.is_empty() {
            self.input
                .update(cx, |input, cx| input.highlight(window, cx));
        }
        cx.notify();
    }
    pub(super) fn start_search(&mut self, cx: &mut Context<Self>) {
        self.debounce = None;
        self.remote_results.clear();
        self.connection.searching = false;
        if self.page != Page::Search {
            return;
        }
        self.update_rows();
        let query = self.query.clone();
        let (_, only_liked, text) = catalog::query_parts(&query);
        if text.is_empty() || only_liked || text.starts_with('>') {
            cx.notify();
            return;
        }
        let uri = catalog::parse_link(&query);
        if self.connection.online {
            self.connection.searching = true;
            self.debounce = Some(cx.spawn(async move |this, cx| {
                cx.background_executor()
                    .timer(Duration::from_millis(280))
                    .await;
                let _ = this.update(cx, |this, _| {
                    if this.page == Page::Search && this.query == query {
                        this.connection.send(if let Some(uri) = uri {
                            Job::Lookup(uri)
                        } else {
                            Job::Search(query)
                        });
                    }
                });
            }));
        } else if let Some(uri) = uri
            && self.mode == Mode::Normal
        {
            self.selected = 0;
            self.rows = Arc::new(vec![
                catalog::Item {
                    title: "Open in Spotify desktop".into(),
                    artist: uri.clone(),
                    kind: Kind::from_uri(&uri).unwrap_or_default(),
                    uri,
                    ..Default::default()
                }
                .into(),
            ]);
        }
        cx.notify();
    }

    pub(super) fn filter_list(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if matches!(self.page, Page::Home | Page::Settings | Page::Search) {
            self.search(false, window, cx);
            return;
        }
        self.filter.get_or_insert_default();
        self.filter_input.focus_handle(cx).focus(window, cx);
        cx.notify();
    }
    pub(super) fn clear_filter(&mut self, cx: &mut Context<Self>) {
        self.filter = None;
        self.filter_input.update(cx, |input, cx| input.set("", cx));
        self.update_rows();
        cx.notify()
    }
    pub(super) fn cycle_sort(&mut self, cx: &mut Context<Self>) {
        self.sort = self.sort.next();
        self.selected = 0;
        self.update_rows();
        self.list.scroll_to_item(0, ScrollStrategy::Top);
        cx.notify()
    }
    pub(super) fn open(&mut self, item: Media, cx: &mut Context<Self>) {
        if self.mode == Mode::Normal
            && self.page == Page::Search
            && !self.connection.online
            && catalog::parse_link(&self.query).as_ref() == Some(&item.uri)
        {
            if self.player.backend == Backend::Desktop {
                self.control(Control::Play(item), cx);
            } else {
                self.launch_desktop(Some(item.uri.clone()), cx);
            }
            return;
        }
        if item.kind == Kind::Track {
            let action = if self.connection.online || self.player.backend == Backend::Demo {
                let parent = self
                    .collection_item()
                    .filter(|parent| matches!(parent.kind, Kind::Playlist | Kind::Album));
                Control::track(item, parent.as_ref().map(|parent| parent.uri.as_str()))
            } else {
                Control::Play(item)
            };
            self.control(action, cx);
        } else if self.player.backend == Backend::Desktop
            && self.connection.profile.is_none()
            && self.catalog.get(&item.uri).is_none()
        {
            self.control(Control::Play(item), cx);
        } else {
            let page = Page::Open(item.uri.clone());
            self.catalog.remember_parent(item);
            self.go(page, cx);
        }
    }
    pub(super) fn close_panel(&mut self) {
        self.panel = None;
        self.connection.requested = None;
        self.connection.discovery = None;
    }

    pub(super) fn toggle(&mut self, panel: Panel, cx: &mut Context<Self>) {
        let open = self.panel != Some(panel);
        self.close_panel();
        if open {
            self.panel = Some(panel);
        }
        if self.panel == Some(Panel::Queue) && self.connection.online {
            self.connection.send(Job::Queue);
        }
        if self.panel == Some(Panel::Devices) {
            self.refresh_devices(cx);
        }
        cx.notify();
    }
}
