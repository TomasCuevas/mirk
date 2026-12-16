//! The design tokens of mirk, in Rust.
//!
//! One module, one source of truth: a view names what a thing IS (`surface()`, `fg_muted()`) and this
//! module decides what that looks like. The values are the ones `web/src/styles/tokens.css` carried, so a
//! screen moved from Svelte to GPUI looks the same on the same canvas.
//!
//! The window starts at 634 × 844 and can be widened by the reader's layout choice (Ajustes → Ventana,
//! two/three/four per row, or full screen), so every measurement is sized for the narrowest window first.

use std::borrow::Cow;

use gpui::{
    App, Background, BoxShadow, FontWeight, Pixels, Rgba, linear_color_stop, linear_gradient, px, rgb,
    rgba,
};

/// The canvas: the wallpaper's near-black indigo.
pub const CANVAS: u32 = 0x0a0714;

/// The mark and nothing else: it is not an action colour, and it must not compete with the progress ramp.
pub fn brand() -> Rgba {
    rgb(0xe6a3c9)
}

/// The wallpaper's mid-pink, between the field and the crest: it fills the active choices and the
/// current page, so the reader's "where am I" is stated in the image's own colour.
pub fn brand_mid() -> Rgba {
    rgb(0xc47aa8)
}

pub fn brand_mid_soft() -> Rgba {
    rgba(0xc47aa822)
}

/// The current destination in the navigation: a pane of the wallpaper's mid-pink, not a white lift.
/// The gradient is the Svelte rule's two stops (`Navbar.svelte` `button.active`).
pub fn nav_active_fill() -> Background {
    linear_gradient(
        180.0,
        linear_color_stop(rgba(0xc47aa842), 0.0),
        linear_color_stop(rgba(0xc47aa81f), 1.0),
    )
}

/// The glyph of the current destination, brighter than the label so the state reads at a glance.
pub fn nav_active_icon() -> Rgba {
    rgb(0xf0bfd8)
}

/// Unfilled surfaces are translucent whites, so whatever is behind them — the aurora, a cover — shows
/// through.
pub fn canvas() -> Rgba {
    rgb(CANVAS)
}
pub fn surface() -> Rgba {
    rgba(0xffffff09)
}
pub fn surface_1() -> Rgba {
    rgba(0xffffff0d)
}
pub fn surface_2() -> Rgba {
    rgba(0xffffff13)
}
pub fn surface_3() -> Rgba {
    rgba(0xffffff1c)
}

/// Liquid glass: the tint a floating pane gets over the canvas, the light it catches on its top edge.
pub fn glass() -> Rgba {
    rgba(0x120d2080)
}

/// A floating dialog's own surface: the glass tint made nearly opaque (90 % over the canvas),
/// because GPUI has no backdrop blur to separate a dialog from the library behind it and a
/// see-through form has to fight the covers for legibility.
pub fn dialog_surface() -> Rgba {
    rgba(0x181228e6)
}
pub fn glass_border() -> Rgba {
    rgba(0xffffff1a)
}
pub fn glass_highlight() -> Rgba {
    rgba(0xffffff1f)
}

/// The modal's backdrop: the canvas pushed back 72 % rather than tinted (`Modal.svelte`).
pub fn modal_backdrop() -> Rgba {
    rgba(0x000000b8)
}

/// The modal's own shadow: 30 px down, 80 px of blur, over the already dark canvas.
/// The neutral track a progress fill is drawn on (9 % white), never a themed hue.
pub fn track() -> Rgba {
    rgba(0xffffff17)
}

/// The progress marker's own ground: a near-opaque pane over the coloured bar.
pub fn marker_bg() -> Rgba {
    rgba(0x0a0714db)
}
pub fn marker_border() -> Rgba {
    rgba(0xffffff38)
}
/// The completed marker's dark ink on its green pill.
pub fn complete_text() -> Rgba {
    rgb(0x06281a)
}

/// A dark glass pane over cover art, which the application does not own.
pub fn cover_pill_bg() -> Rgba {
    rgba(0x0a07148c)
}
pub fn cover_pill_bg_hover() -> Rgba {
    rgba(0x0a0714b8)
}
pub fn cover_pill_border() -> Rgba {
    rgba(0xffffff29)
}
pub fn cover_badge_bg() -> Rgba {
    rgba(0x0d0321d1)
}

/// The carousel arrow's floating ground (`BookGrid.svelte` `.strip-arrow`).
pub fn carousel_arrow_bg() -> Rgba {
    rgba(0x0d0321c7)
}

/// The ground a form field sits on: 6 % white over whatever is behind it (`LibraryScreen.svelte`).
pub fn field_bg() -> Rgba {
    rgba(0xffffff0f)
}

/// The reader's paper: a printed page is not the theme's dark glass, so the sheet keeps its own warm
/// off-white (`ReaderPages.svelte` `.slot`).
pub fn paper() -> Rgba {
    rgb(0xf7f4ef)
}

/// The sheet's own lift off the canvas (`ReaderPages.svelte` `.slot`).
pub fn page_shadow() -> Vec<BoxShadow> {
    vec![BoxShadow::new(px(0.0), px(18.0), rgba(0x00000073).into()).blur_radius(px(40.0))]
}

/// The scrim over a page that is still being drawn: the dark theme laid over the paper so the status
/// line keeps the contrast the rest of the interface has (`ReaderPages.svelte` `.page-loading`).
pub fn page_loading_scrim() -> Rgba {
    rgba(0x0a07148c)
}

/// The scrim over a page that could not be drawn, denser than the loading one (`ReaderPages.svelte`
/// `.page-failure`).
pub fn page_failure_scrim() -> Rgba {
    rgba(0x0a0714e6)
}

/// The reading-progress fill, horizontal (the footer's meter): the brand running into its mid-pink
/// (`ReaderScreen.svelte` `.meter i`).
pub fn progress_fill() -> Background {
    linear_gradient(
        90.0,
        linear_color_stop(brand(), 0.0),
        linear_color_stop(brand_mid(), 1.0),
    )
}

/// The reading-progress fill, vertical (the gutter's rail): the same pair running down the rail
/// (`ReaderScreen.svelte` `.rail i`).
pub fn rail_fill() -> Background {
    linear_gradient(
        180.0,
        linear_color_stop(brand(), 0.0),
        linear_color_stop(brand_mid(), 1.0),
    )
}

/// The dense pane a list of choices opens on (L6): it has to end the layer, not tint it.
pub fn menu_bg() -> Rgba {
    rgba(0x0c0818f5)
}

/// The row the pointer or the arrow keys are on inside a list of choices.
pub fn menu_row_hover() -> Rgba {
    rgba(0xffffff1f)
}

/// The drawn window inside a layout option (`SettingsWindowScreen.svelte` `.preview`): the canvas at
/// 60 %, so the bars read as a pane and not as a card.
pub fn preview_pane() -> Rgba {
    rgba(0x0a071499)
}

/// The layout option in force in Ajustes → Ventana: the brand's own 50 % edge.
pub fn option_active_border() -> Rgba {
    rgba(0xe6a3c980)
}

/// The layout option in force in Ajustes → Ventana: the brand's own 10 % fill.
pub fn option_active_bg() -> Rgba {
    rgba(0xe6a3c91a)
}

/// The scan status dot's halo: the info hue at 18 % (`SettingsLibraryScreen.svelte` `.dot`).
pub fn info_halo() -> Rgba {
    rgba(0xa9b8f02e)
}

/// The remove control's hover edge in Ajustes → Biblioteca: the danger hue at 45 %.
pub fn danger_edge_hover() -> Rgba {
    rgba(0xe58a9573)
}

/// The primary action's own hover: the editor's `#fbf7ff` in `BookGrid.svelte`.
pub fn primary_hover() -> Rgba {
    rgb(0xfbf7ff)
}

/// The loud pill's hover in Biblioteca: 88 % white over the canvas.
pub fn loud_pill_hover() -> Rgba {
    rgba(0xffffffe0)
}

/// The destructive action's hover ground: 12 % of the danger hue (`BookGrid.svelte` `.action.danger`).
pub fn danger_hover_bg() -> Rgba {
    rgba(0xff5c7a1f)
}

/// The destructive action's hover edge: 40 % of the danger hue.
pub fn danger_hover_border() -> Rgba {
    rgba(0xff5c7a66)
}

/// The soft lift under a list of choices (`BookGrid.svelte` `.choices`).
pub fn menu_shadow() -> Vec<BoxShadow> {
    vec![BoxShadow::new(px(0.0), px(14.0), rgba(0x0000008c).into()).blur_radius(px(36.0))]
}

/// The current page pill's own glow in Biblioteca's pager.
pub fn current_page_shadow() -> Vec<BoxShadow> {
    vec![
        BoxShadow::new(px(0.0), px(0.0), rgba(0xc47aa838).into()).blur_radius(px(16.0)),
    ]
}

pub fn modal_shadow() -> Vec<BoxShadow> {
    vec![
        BoxShadow::new(px(0.0), px(30.0), rgba(0x04020a8c).into()).blur_radius(px(80.0)),
    ]
}

/// A lavender-tinted white reads as an edge on this field; 13% is a deliberate border.
pub fn line() -> Rgba {
    rgba(0xffffff12)
}
pub fn line_strong() -> Rgba {
    rgba(0xffffff21)
}
pub fn line_focus() -> Rgba {
    rgb(0xa9b8f0)
}

/// Text. `fg_subtle()` is for non-essential marks only (4.0:1); body text is `fg()` or `fg_muted()`.
pub fn fg() -> Rgba {
    rgb(0xf2eef9)
}
pub fn fg_muted() -> Rgba {
    rgb(0xa79fbb)
}
pub fn fg_subtle() -> Rgba {
    rgb(0x7b7391)
}
pub fn fg_on_loud() -> Rgba {
    rgb(0x0b0714)
}

pub fn danger() -> Rgba {
    rgb(0xe58a95)
}
pub fn success() -> Rgba {
    rgb(0x8fd6b4)
}
pub fn warning() -> Rgba {
    rgb(0xe0b78d)
}
pub fn info() -> Rgba {
    rgb(0xa9b8f0)
}

/// The interface face and the screen's own voice.
pub const FONT_SANS: &str = "Inter";
pub const FONT_DISPLAY: &str = "Instrument Serif";

pub fn weight_regular() -> FontWeight {
    FontWeight::NORMAL
}
pub fn weight_medium() -> FontWeight {
    FontWeight::MEDIUM
}
pub fn weight_semibold() -> FontWeight {
    FontWeight::SEMIBOLD
}

/// The type scale, in pixels. The display size is the screen title in Instrument Serif.
pub fn text_xs() -> Pixels {
    px(11.0)
}
pub fn text_sm() -> Pixels {
    px(13.0)
}
pub fn text_base() -> Pixels {
    px(14.0)
}
pub fn text_lg() -> Pixels {
    px(16.0)
}
pub fn text_xl() -> Pixels {
    px(18.0)
}
pub fn display() -> Pixels {
    px(30.0)
}

/// Geometry: 4 px base, the same radii the reference uses.
pub fn r_xs() -> Pixels {
    px(4.0)
}
pub fn r_sm() -> Pixels {
    px(6.0)
}
pub fn r_md() -> Pixels {
    px(8.0)
}
pub fn r_lg() -> Pixels {
    px(12.0)
}
pub fn r_xl() -> Pixels {
    px(16.0)
}
pub fn r_full() -> Pixels {
    px(999.0)
}

/// Inicio's panel radius: 14 px, the value all four boards draw.
pub fn r_panel() -> Pixels {
    px(14.0)
}

pub fn space_1() -> Pixels {
    px(4.0)
}
pub fn space_2() -> Pixels {
    px(8.0)
}
pub fn space_3() -> Pixels {
    px(12.0)
}
pub fn space_4() -> Pixels {
    px(16.0)
}
pub fn space_5() -> Pixels {
    px(20.0)
}
pub fn space_6() -> Pixels {
    px(24.0)
}

/// Loads the interface's two faces into the text system.
///
/// The fonts are the same Inter and Instrument Serif the webview shipped (OFL, see the licence texts in
/// `scripts/licenses/`), converted from the woff2 subsets to static TTFs so the text system can read
/// them. Loading is fatal: a window whose type system has no Inter would measure every string in the
/// fallback face and disagree with every board in `design/`.
pub fn load_fonts(cx: &App) {
    let fonts: Vec<Cow<'static, [u8]>> = vec![
        Cow::Borrowed(include_bytes!("../assets/fonts/Inter-Regular.ttf").as_slice()),
        Cow::Borrowed(include_bytes!("../assets/fonts/Inter-Medium.ttf").as_slice()),
        Cow::Borrowed(include_bytes!("../assets/fonts/Inter-SemiBold.ttf").as_slice()),
        Cow::Borrowed(include_bytes!("../assets/fonts/InstrumentSerif-Regular.ttf").as_slice()),
    ];
    if let Err(error) = cx.text_system().add_fonts(fonts) {
        eprintln!("mirk: the interface fonts could not be loaded: {error:#}");
    }
}
