//! A suggested document's first-page preview and the two decisions that sit on it (`SuggestionCover.svelte`).
//!
//! The preview belongs to one document, so "the answer has not arrived" is a fact about one card rather
//! than about the queue: the shell asks `mirk_app::commands::suggestion_cover` once per path, off the
//! window's thread, and hands the card its answer. What a finished request means — a shown first page or
//! the placeholder — is `mirk-library-model::suggestions::suggestion_cover`'s rule; this module only
//! turns the command's PNG data URL into the bytes GPUI paints.

use std::sync::Arc;

use gpui::{
    div, img, prelude::*, px, svg, AnyElement, Div, Image, ImageFormat, ObjectFit, Rgba,
    SharedString, Stateful,
};
use mirk_i18n::Translate;
use mirk_library_model::suggestions::{suggestion_cover, Suggestion, SuggestionCover};

use crate::actions::PairAction;
use crate::theme;

const ICON_ACCEPT: &[u8] = include_bytes!("../assets/icons/suggestion_accept.svg");
const ICON_DISCARD: &[u8] = include_bytes!("../assets/icons/suggestion_discard.svg");

/// The prefix `mirk_app::commands::suggestion_cover` writes before the Base64 PNG.
const PNG_DATA_URL_PREFIX: &str = "data:image/png;base64,";

/// What one card's preview looks like once its request has answered.
#[derive(Clone, Debug)]
pub enum CoverPreview {
    /// The document's first page, ready to paint over the cover's rectangle.
    Shown(Arc<Image>),
    /// No first page could be produced; the card keeps its placeholder.
    None,
}

/// Reads a finished preview request into what the card draws.
///
/// The command's rejection and a fulfilled `None` are one outcome (`suggestion_cover`): the placeholder
/// stands. A string that is not the PNG data URL the command writes is no image either, so it can never
/// paint anything but the placeholder.
pub fn cover_preview(settled: Result<Option<String>, String>) -> CoverPreview {
    match suggestion_cover(settled) {
        SuggestionCover::Shown { src } => match decode_png_data_url(&src) {
            Some(bytes) => {
                CoverPreview::Shown(Arc::new(Image::from_bytes(ImageFormat::Png, bytes)))
            }
            None => CoverPreview::None,
        },
        SuggestionCover::None => CoverPreview::None,
    }
}

/// The PNG bytes inside the `data:image/png;base64,` URL the command writes, or `None`.
fn decode_png_data_url(src: &str) -> Option<Vec<u8>> {
    base64_decode(src.strip_prefix(PNG_DATA_URL_PREFIX)?)
}

/// Decodes the RFC 4648 standard alphabet the command encodes with; anything else is no payload.
fn base64_decode(text: &str) -> Option<Vec<u8>> {
    let bytes: Vec<u8> = text
        .bytes()
        .filter(|byte| !byte.is_ascii_whitespace())
        .collect();
    if bytes.is_empty() || !bytes.len().is_multiple_of(4) {
        return None;
    }
    let chunks = bytes.len() / 4;
    let mut out = Vec::with_capacity(chunks * 3);
    for (index, chunk) in bytes.chunks(4).enumerate() {
        let last = index + 1 == chunks;
        let first = base64_value(chunk[0])?;
        let second = base64_value(chunk[1])?;
        out.push((first << 2) | (second >> 4));
        if chunk[2] == b'=' {
            // One byte in the final chunk, with both padding marks following it.
            if !last || chunk[3] != b'=' {
                return None;
            }
            continue;
        }
        let third = base64_value(chunk[2])?;
        out.push((second << 4) | (third >> 2));
        if chunk[3] == b'=' {
            if !last {
                return None;
            }
            continue;
        }
        let fourth = base64_value(chunk[3])?;
        out.push((third << 6) | fourth);
    }
    Some(out)
}

/// The six-bit value of one Base64 character; `=` is padding and never a value.
fn base64_value(byte: u8) -> Option<u8> {
    match byte {
        b'A'..=b'Z' => Some(byte - b'A'),
        b'a'..=b'z' => Some(byte - b'a' + 26),
        b'0'..=b'9' => Some(byte - b'0' + 52),
        b'+' => Some(62),
        b'/' => Some(63),
        _ => None,
    }
}

/// Renders one suggestion's cover with its two decisions over the bottom edge of the cover's space.
#[allow(clippy::too_many_arguments)]
pub fn render(
    suggestion: &Suggestion,
    preview: Option<&CoverPreview>,
    deciding: bool,
    root: f32,
    t: &Translate,
    on_decide: &PairAction<i64, bool>,
) -> Div {
    // The first page of a document the library has never seen: the same rectangle and the same corner
    // radius as a library cover, so a suggestion and a library document read as the same kind of object.
    let cover: AnyElement = match preview {
        Some(CoverPreview::Shown(image)) => div()
            .w_full()
            .aspect_ratio(9.0 / 11.0)
            .overflow_hidden()
            .border_1()
            .border_color(theme::line())
            .rounded(theme::r_md())
            .bg(theme::surface_1())
            .child(
                img(image.clone())
                    .size_full()
                    .object_fit(ObjectFit::Contain),
            )
            .into_any_element(),
        _ => div()
            .flex()
            .items_center()
            .justify_center()
            .w_full()
            .aspect_ratio(9.0 / 11.0)
            .border_1()
            .border_color(theme::line())
            .rounded(theme::r_md())
            .bg(theme::surface_1())
            .text_center()
            .text_size(theme::text_xs())
            .text_color(theme::fg_subtle())
            .child(SharedString::from(t.get("card.cover")))
            .into_any_element(),
    };

    let id = suggestion.id;
    let accept = decision_button(
        format!("suggestion-{id}-accept"),
        ICON_ACCEPT,
        theme::success(),
        t.with("suggestion.acceptLabel", &[("path", &suggestion.path)]),
        root,
    );
    let discard = decision_button(
        format!("suggestion-{id}-discard"),
        ICON_DISCARD,
        theme::danger(),
        t.with("suggestion.discardLabel", &[("path", &suggestion.path)]),
        root,
    );
    let (accept, discard) = if deciding {
        // Neither button can be pressed twice while a decision is being recorded.
        (
            accept.opacity(0.6).cursor_default(),
            discard.opacity(0.6).cursor_default(),
        )
    } else {
        let decide_accept = on_decide.clone();
        let decide_discard = on_decide.clone();
        (
            accept
                .cursor_pointer()
                .hover(|style| style.bg(theme::surface_3()))
                .on_click(move |_event, window, cx| decide_accept(id, true, window, cx)),
            discard
                .cursor_pointer()
                .hover(|style| style.bg(theme::surface_3()))
                .on_click(move |_event, window, cx| decide_discard(id, false, window, cx)),
        )
    };

    // The two decisions sit at the bottom of the cover's space and centred: the middle read as covering
    // the document, and the bottom edge is where an action belongs.
    div().relative().w_full().child(cover).child(
        div()
            .absolute()
            .top(px(0.0))
            .left(px(0.0))
            .right(px(0.0))
            .bottom(px(0.0))
            .flex()
            .items_end()
            .justify_center()
            .gap(px(0.6 * root))
            .pb(px(0.55 * root))
            .child(accept)
            .child(discard),
    )
}

/// One decision: a fully rounded pill whose edge and glyph carry the decision's own hue.
fn decision_button(
    id: String,
    icon: &'static [u8],
    color: Rgba,
    label: String,
    root: f32,
) -> Stateful<Div> {
    div()
        .id(SharedString::from(id))
        .flex()
        .items_center()
        .justify_center()
        .p(px(0.4 * root))
        .border_1()
        .border_color(color)
        .rounded(theme::r_full())
        .bg(theme::surface_2())
        .text_color(color)
        .aria_label(SharedString::from(label))
        .child(svg().data(icon).size(px(18.0)).text_color(color))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_first_page_out_of_the_commands_data_url() {
        // The same encoding `mirk-app` writes: the PNG signature in the RFC 4648 standard alphabet.
        let url = "data:image/png;base64,iVBORw0KGgo=";
        assert_eq!(
            decode_png_data_url(url).as_deref(),
            Some(b"\x89PNG\r\n\x1a\n".as_slice())
        );
        // A payload that is not the command's own encoding is no image.
        assert_eq!(decode_png_data_url("data:image/png;base64,abc"), None);
        assert_eq!(
            decode_png_data_url("data:image/jpeg;base64,iVBORw0KGgo="),
            None
        );
        assert_eq!(decode_png_data_url("not a data url"), None);
        assert_eq!(decode_png_data_url("data:image/png;base64,@@@@"), None);
        // Padding only closes the final chunk, never sits inside the payload.
        assert_eq!(
            decode_png_data_url("data:image/png;base64,iVBO=w0KGgo="),
            None
        );
        assert_eq!(
            decode_png_data_url("data:image/png;base64,iVBORw0KG=g"),
            None
        );
    }

    #[test]
    fn stands_in_the_placeholder_whenever_no_first_page_exists() {
        // The command's rejection and an answered `None` are one outcome.
        assert!(matches!(cover_preview(Ok(None)), CoverPreview::None));
        assert!(matches!(
            cover_preview(Err("no pdfium".to_string())),
            CoverPreview::None
        ));
        assert!(matches!(
            cover_preview(Ok(Some(String::new()))),
            CoverPreview::None
        ));
        assert!(matches!(
            cover_preview(Ok(Some("data:image/png;base64,@@@".to_string()))),
            CoverPreview::None
        ));
        match cover_preview(Ok(Some("data:image/png;base64,iVBORw0KGgo=".to_string()))) {
            CoverPreview::Shown(image) => {
                assert_eq!(image.format, ImageFormat::Png);
                assert_eq!(image.bytes, b"\x89PNG\r\n\x1a\n");
            }
            CoverPreview::None => panic!("a real data URL must be shown"),
        }
    }
}
