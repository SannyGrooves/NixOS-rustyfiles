//! Dragging files on Linux. On Windows a drag is the system's from its start (`rf_win::dnd`); here it begins as GPUI's own, with
//! the files as [`ExternalPaths`], the type every drop target takes already. GPUI hands it to the desktop when the pointer leaves
//! the window (Wayland only: on X11 it stays inside).

use std::path::PathBuf;
use std::sync::atomic::{AtomicU8, Ordering};

use gpui::*;

use crate::theme;

/// Ctrl (1), Shift (2) and Alt (4) at the last picture of the dragged files: a drop is not told the keys.
static KEYS: AtomicU8 = AtomicU8::new(0);

/// The keys (Ctrl, Shift, Alt) held in a drag that ends now. None for files that came from another program.
pub(crate) fn take_keys() -> (bool, bool, bool) {
    let k = KEYS.swap(0, Ordering::Relaxed);
    (k & 1 != 0, k & 2 != 0, k & 4 != 0)
}

/// The dragged files under the pointer: the name of the one that was grabbed, and how many more there are.
struct Dragged {
    name: SharedString,
    more: usize,
    /// Where in its row the item was grabbed. GPUI draws this view where the row was, and a row is wide.
    at: Point<Pixels>,
}

impl Render for Dragged {
    fn render(&mut self, window: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let m = window.modifiers();
        KEYS.store(u8::from(m.control) | u8::from(m.shift) << 1 | u8::from(m.alt) << 2, Ordering::Relaxed);
        let p = theme::Palette::for_window(window);
        div().pl(self.at.x + px(14.)).pt(self.at.y + px(10.)).child(
            div()
                .flex()
                .gap_2()
                .px_2()
                .py_1()
                .max_w(px(320.))
                .rounded(theme::RADIUS_SM)
                .border_1()
                .border_color(p.accent)
                .bg(p.card_bg)
                .text_color(p.text)
                .child(div().overflow_hidden().text_ellipsis().whitespace_nowrap().child(self.name.clone()))
                .children((self.more > 0).then(|| div().flex_shrink_0().text_color(p.text_secondary).child(format!("+{}", self.more)))),
        )
    }
}

/// Makes `el` a place files are dragged from. `paths`: the files, the grabbed one first, asked for only while `el` is `pressed`
/// (a selection may be large, and every row is built at every draw). `started` runs when the press has become a drag.
pub(crate) fn source(el: Stateful<Div>, pressed: bool, paths: impl FnOnce() -> Vec<PathBuf>, started: impl Fn(&mut App) + 'static) -> Stateful<Div> {
    // (GPUI notes a press only on an element that listens for one, and the drag is added after the press)
    let el = el.on_click(|_, _, _| {});
    if !pressed {
        return el;
    }
    let paths = paths();
    // members of an archive and a server's files are no files that could be handed over
    if paths.is_empty() || paths.iter().any(|p| std::fs::symlink_metadata(p).is_err()) {
        return el;
    }
    el.on_drag(ExternalPaths(paths.into_iter().collect()), move |files, at, _, cx| {
        started(cx);
        let first = files.paths().first();
        let name = first.map(|f| f.file_name().unwrap_or(f.as_os_str()).to_string_lossy().into_owned()).unwrap_or_default();
        let more = files.paths().len().saturating_sub(1);
        cx.new(|_| Dragged { name: name.into(), more, at })
    })
    .external_drag_payload(|files: &ExternalPaths, _, _| {
        Some(ExternalDragPayload::Files(FileDragPaths::new(files.paths().iter().map(|p| (p.clone(), p.is_dir())))))
    })
}

#[cfg(test)]
mod tests {
    // (not `super::*`: GPUI's own `test` would come along and take the place of the standard one)
    use super::{KEYS, Ordering, take_keys};

    #[test]
    fn the_keys_of_a_drag_are_used_once() {
        KEYS.store(1 | 4, Ordering::Relaxed);
        assert_eq!(take_keys(), (true, false, true));
        assert_eq!(take_keys(), (false, false, false));
    }
}
