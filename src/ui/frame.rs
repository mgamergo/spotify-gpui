//! Window moving and resizing for compositors without server-side decorations,
//! such as GNOME on Wayland. Niri and other compositors that draw their own
//! borders report `Decorations::Server`, and these helpers then add nothing.

use gpui::{prelude::*, *};

const EDGE: f32 = 6.;
const CORNER: f32 = 14.;

/// The tiling state when the app must draw its own frame.
pub fn client_frame(window: &Window) -> Option<Tiling> {
    match window.window_decorations() {
        Decorations::Client { tiling } => Some(tiling),
        Decorations::Server => None,
    }
}

/// Lets the element act as a title bar: drag to move, double-click to
/// maximize or restore, right-click for the compositor's window menu.
pub fn title_bar<E: InteractiveElement>(element: E) -> E {
    element
        .on_mouse_down(MouseButton::Left, |event, window, _| {
            if event.click_count == 2 {
                window.zoom_window();
            } else {
                window.start_window_move();
            }
        })
        .on_mouse_down(MouseButton::Right, |event, window, _| {
            window.show_window_menu(event.position)
        })
}

/// Wraps a control placed in a title bar so pressing it doesn't start a move.
/// Child listeners run before this wrapper's, so the control still sees the press.
pub fn no_drag(child: impl IntoElement) -> Div {
    div()
        .flex()
        .flex_shrink_0()
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation())
        .child(child)
}

/// Invisible grips along each untiled edge and corner of the window.
pub fn resize_grips(tiling: Tiling) -> Vec<Div> {
    use ResizeEdge::*;
    let grip = |edge: ResizeEdge, cursor: CursorStyle| {
        div()
            .absolute()
            .cursor(cursor)
            .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                cx.stop_propagation();
                window.start_window_resize(edge);
            })
    };
    let (top, bottom, left, right) = (!tiling.top, !tiling.bottom, !tiling.left, !tiling.right);
    let mut grips = Vec::new();
    if top {
        grips.push(
            grip(Top, CursorStyle::ResizeUpDown)
                .top_0()
                .left_0()
                .w_full()
                .h(px(EDGE)),
        );
    }
    if bottom {
        grips.push(
            grip(Bottom, CursorStyle::ResizeUpDown)
                .bottom_0()
                .left_0()
                .w_full()
                .h(px(EDGE)),
        );
    }
    if left {
        grips.push(
            grip(Left, CursorStyle::ResizeLeftRight)
                .top_0()
                .left_0()
                .h_full()
                .w(px(EDGE)),
        );
    }
    if right {
        grips.push(
            grip(Right, CursorStyle::ResizeLeftRight)
                .top_0()
                .right_0()
                .h_full()
                .w(px(EDGE)),
        );
    }
    let corner = |edge, cursor| grip(edge, cursor).size(px(CORNER));
    if top && left {
        grips.push(
            corner(TopLeft, CursorStyle::ResizeUpLeftDownRight)
                .top_0()
                .left_0(),
        );
    }
    if top && right {
        grips.push(
            corner(TopRight, CursorStyle::ResizeUpRightDownLeft)
                .top_0()
                .right_0(),
        );
    }
    if bottom && left {
        grips.push(
            corner(BottomLeft, CursorStyle::ResizeUpRightDownLeft)
                .bottom_0()
                .left_0(),
        );
    }
    if bottom && right {
        grips.push(
            corner(BottomRight, CursorStyle::ResizeUpLeftDownRight)
                .bottom_0()
                .right_0(),
        );
    }
    grips
}
