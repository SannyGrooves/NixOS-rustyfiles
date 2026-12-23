//! Pictures for the File Explorer look where Windows' own icon font is not there: Microsoft's open-source Fluent UI System Icons
//! (MIT, see assets/icons-explorer/LICENSE-FLUENT). Kept by the character that the Windows font has for the same picture, so the
//! choice of which button gets which one stays in one place (rf-app's `windows_theme_icon_glyph`).

use gpui::{IntoElement, Pixels, SharedString, Styled, TransformationMatrix, canvas};

macro_rules! pictures {
    ($($glyph:literal => $stem:literal,)+) => {
        /// (the font's character, the asset path, the SVG)
        static PICTURES: &[(&str, &str, &[u8])] = &[
            $(($glyph, concat!("explorer/", $stem, ".svg"), include_bytes!(concat!("../assets/icons-explorer/", $stem, ".svg"))),)+
        ];
    };
}

pictures! {
    "\u{E72B}" => "arrow-left",
    "\u{E72A}" => "arrow-right",
    "\u{E8CB}" => "arrow-sort",
    "\u{E70D}" => "chevron-down",
    "\u{E710}" => "add",
    "\u{E8C8}" => "copy",
    "\u{E77F}" => "clipboard-paste",
    "\u{E712}" => "more-horizontal",
    "\u{E890}" => "eye",
    "\u{ED1A}" => "eye-off",
    "\u{E8F4}" => "folder-add",
    "\u{E80F}" => "home",
    "\u{ECA5}" => "grid",
    "\u{E71C}" => "filter",
    "\u{EA4C}" => "panel-right",
    "\u{E8C6}" => "cut",
    "\u{E72D}" => "share",
    "\u{E8AC}" => "rename",
    "\u{E74D}" => "delete",
    "\u{E946}" => "info",
    "\u{E72C}" => "arrow-clockwise",
    "\u{E80D}" => "arrow-counterclockwise",
    "\u{E7A7}" => "arrow-undo",
    "\u{E7A6}" => "arrow-redo",
}

/// The SVG of an asset path of this set.
pub(crate) fn load(path: &str) -> Option<&'static [u8]> {
    PICTURES.iter().find(|(_, p, _)| *p == path).map(|(_, _, svg)| *svg)
}

/// The picture for `glyph` in the colour of the text around it, as a character of the font would have it. Nothing is drawn for a
/// character that has no picture here.
pub fn explorer_icon(glyph: &'static str, side: Pixels) -> impl IntoElement {
    let path = PICTURES.iter().find(|(g, _, _)| *g == glyph).map(|(_, path, _)| SharedString::new_static(path));
    canvas(
        |_, _, _| (),
        move |bounds, _, window, cx| {
            if let Some(path) = path {
                let tint = window.text_style().color;
                // A failed atlas upload can leave the slot empty for this frame, as in `Icon`.
                let _ = window.paint_svg(bounds, path, None, TransformationMatrix::unit(), tint, cx);
            }
        },
    )
    .size(side)
    .flex_shrink_0()
}

/// Whether there is a picture for `glyph`.
pub fn has_explorer_icon(glyph: &str) -> bool {
    PICTURES.iter().any(|(g, _, _)| *g == glyph)
}
