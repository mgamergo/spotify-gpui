use gpui::{prelude::*, *};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub enum Theme {
    #[default]
    Grove,
    Iris,
    Ember,
    Paper,
}

#[derive(Clone, Copy)]
pub struct Palette {
    pub base: Hsla,
    pub panel: Hsla,
    pub raised: Hsla,
    pub ink: Hsla,
    pub sub: Hsla,
    pub faint: Hsla,
    pub accent: Hsla,
    pub contrast: Hsla,
    pub rule: Hsla,
    pub wash: Hsla,
}

impl Theme {
    pub fn colors(self) -> Palette {
        let (base, panel, raised, ink, sub, faint, accent, contrast, wash) = match self {
            Self::Grove => (
                0x101212, 0x171a19, 0x252927, 0xf4f6f5, 0xb2bbb6, 0x8d9992, 0x52e092, 0x072516,
                0x22463b,
            ),
            Self::Iris => (
                0x12121a, 0x191a25, 0x2a2b3d, 0xf6f5ff, 0xbdbdd0, 0x9698af, 0xb3a5ff, 0x1c144d,
                0x393360,
            ),
            Self::Ember => (
                0x171211, 0x1e1917, 0x312925, 0xfff5ea, 0xcabbb0, 0xab9588, 0xfaa36c, 0x381504,
                0x5a372e,
            ),
            Self::Paper => (
                0xf4f5f4, 0xffffff, 0xe6ebe7, 0x161c19, 0x4a5950, 0x5f7068, 0x0a7942, 0xffffff,
                0xd2eadd,
            ),
        };
        Palette {
            base: rgb(base).into(),
            panel: rgb(panel).into(),
            raised: rgb(raised).into(),
            ink: rgb(ink).into(),
            sub: rgb(sub).into(),
            faint: rgb(faint).into(),
            accent: rgb(accent).into(),
            contrast: rgb(contrast).into(),
            wash: rgb(wash).into(),
            rule: Hsla::from(rgb(ink)).opacity(0.105),
        }
    }
}

pub fn row() -> Div {
    div().flex().items_center()
}
pub fn col() -> Div {
    div().flex().flex_col().min_w_0()
}
pub fn label(value: impl Into<SharedString>, size: f32, color: Hsla) -> Div {
    div()
        .text_size(px(size))
        .line_height(px(size * 1.36))
        .text_color(color)
        .whitespace_nowrap()
        .text_ellipsis()
        .overflow_hidden()
        .child(value.into())
}
pub fn bold(value: impl Into<SharedString>, size: f32, color: Hsla) -> Div {
    label(value, size, color).font_weight(FontWeight::BOLD)
}
pub fn center() -> Div {
    row().justify_center()
}
pub fn icon(name: &str, side: f32, color: Hsla) -> Svg {
    let d = match name {
        "wave" => "M2 10v5m5-9v13m5-17v20m5-16v13m5-10v5",
        "home" => "M3 10l9-8 9 8v10a1 1 0 0 1-1 1h-5v-8H9v8H4a1 1 0 0 1-1-1Z",
        "search" => "M17 17l5 5M19 10.5a8.5 8.5 0 1 1-17 0 8.5 8.5 0 1 1 17 0Z",
        "compass" => "M22 12a10 10 0 1 1-20 0 10 10 0 1 1 20 0ZM8 16l2.5-5.5L16 8l-2.5 5.5Z",
        "heart" | "liked" => "M12 21 3.5 12C-2 5 7-1 12 6c5-7 14-1 8.5 6Z",
        "library" => "M4 4v16M9 4v16m4-15 6 14m-5-14 3-1 6 14-4 2",
        "album" => "M22 12a10 10 0 1 1-20 0 10 10 0 1 1 20 0ZM15 12a3 3 0 1 1-6 0 3 3 0 1 1 6 0Z",
        "artist" => "M16 8a4 4 0 1 1-8 0 4 4 0 1 1 8 0ZM4 21a8 7 0 0 1 16 0",
        "playlist" => "M3 5h17M3 10h10M3 15h7m9-5v8a3 3 0 1 1-3-3h3l3-1",
        "history" => "M3 5v5h5M3 10a9 9 0 1 1 1 7M12 7v5l3 2",
        "settings" => {
            "M4 7h4m5 0h8M4 17h9m5 0h3M13 7a2.5 2.5 0 1 1-5 0 2.5 2.5 0 1 1 5 0ZM18 17a2.5 2.5 0 1 1-5 0 2.5 2.5 0 1 1 5 0Z"
        }
        "left" => "M15 5l-7 7 7 7",
        "right" => "M9 5l7 7-7 7",
        "up" => "M5 15l7-7 7 7",
        "down" => "M5 9l7 7 7-7",
        "back" => "M20 12H4m7-7-7 7 7 7",
        "play" => "M6 3.7q0-1.1 1-.5L21 12 7 20.8q-1 .6-1-.5Z",
        "pause" => "M6 4h3.5v16H6Zm8.5 0H18v16h-3.5Z",
        "next" => "M5 5l11 7-11 7ZM18 5h1v14h-1Z",
        "prev" => "M19 5 8 12l11 7ZM5 5h1v14H5Z",
        "shuffle" => "M3 6h2q3 0 7 6t7 6h2m-3-3 3 3-3 3M3 18h2q2 0 4-3m6-6q2-3 4-3h2m-3-3 3 3-3 3",
        "repeat" => "M3 12V9a3 3 0 0 1 3-3h15m-3-3 3 3-3 3m3 3v3a3 3 0 0 1-3 3H3m3-3-3 3 3 3",
        "queue" => "M3 5h18M3 11h10M3 17h8m5-5 6 4-6 4Z",
        "clock" => "M21 12a9 9 0 1 1-18 0 9 9 0 1 1 18 0ZM12 6v6l4 2",
        "volume" => "M3 9h4l5-4v14l-5-4H3Zm13-1a6 6 0 0 1 0 8m3-11a10 10 0 0 1 0 14",
        "mute" => "M3 9h4l5-4v14l-5-4H3Zm13 0 6 6m0-6-6 6",
        "mic" => "M9 5a3 3 0 0 1 6 0v6a3 3 0 0 1-6 0ZM5 10a7 7 0 0 0 14 0m-7 7v5m-3 0h6",
        "devices" => {
            "M12 17H4a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h13a2 2 0 0 1 2 2M9 17v3M5 20h7M15 8h7v13h-7Zm3 10h1"
        }
        "mini" => "M2 4h20v16H2Zm10 8h7v5h-7Z",
        "expand" => "M3 9V4h5m8 0h5v5M3 15v5h5m8 0h5v-5",
        "sidebar" => "M3 4h18v16H3Zm6 0v16",
        "plus" => "M12 5v14M5 12h14",
        "minus" => "M5 12h14",
        "square" => "M5 5h14v14H5Z",
        "close" => "M6 6l12 12M6 18 18 6",
        "check" => "M4 12l5 5L20 6",
        "more" => "M4 12h.6M12 12h.6M20 12h.6",
        "pin" => "M16 3l5 5-4 1-4 5v4l-7-7h4l5-4Zm-6 11-7 7",
        "sort" => "M6 20V4L3 7m3-3 3 3m5 1h7m-7 5h5m-5 5h3",
        "refresh" => "M20 11a8 8 0 1 0-2 7m2-13v6h-6",
        "link" => "M9 15l6-6m-4-2 2-2a5 5 0 0 1 7 7l-3 3M13 17l-2 2a5 5 0 0 1-7-7l3-3",
        "exit" => "M10 3H3v18h7m5-14 5 5-5 5M8 12h12",
        _ => {
            "M9 17V6l11-3v12m-11 2a3.5 3.5 0 1 1-7 0 3.5 3.5 0 1 1 7 0Zm11-2a3.5 3.5 0 1 1-7 0 3.5 3.5 0 1 1 7 0Z"
        }
    };
    let fill = if matches!(name, "play" | "pause" | "next" | "prev" | "liked") {
        "black"
    } else {
        "none"
    };
    let stroke = match name {
        "wave" => 2.9,
        "more" => 3.3,
        _ => 1.8,
    };
    let xml = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" width="24" height="24"><path d="{d}" stroke="black" fill="{fill}" stroke-width="{stroke}" stroke-linecap="round" stroke-linejoin="round"/></svg>"#
    );
    svg()
        .data(xml.as_bytes())
        .size(px(side))
        .flex_shrink_0()
        .text_color(color)
}

pub fn icon_button(id: impl Into<ElementId>, name: &str, color: Hsla) -> Stateful<Div> {
    center()
        .id(id)
        .size(px(32.))
        .flex_shrink_0()
        .rounded_full()
        .cursor_pointer()
        .hover(|s| s.bg(color.opacity(0.12)))
        .child(icon(name, 18., color))
}
pub fn button(
    id: impl Into<ElementId>,
    text: impl Into<SharedString>,
    p: Palette,
    primary: bool,
) -> Stateful<Div> {
    center()
        .id(id)
        .gap_2()
        .h(px(36.))
        .px(px(16.))
        .rounded_full()
        .cursor_pointer()
        .flex_shrink_0()
        .bg(if primary { p.accent } else { p.raised })
        .hover(move |s| {
            s.bg(if primary {
                p.accent.opacity(0.85)
            } else {
                p.sub.opacity(0.24)
            })
        })
        .child(bold(text, 13., if primary { p.contrast } else { p.ink }))
}
