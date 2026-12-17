//! First-run onboarding screens, boards 01–10 of `design/v2-onboarding/` (S10, T7).
//!
//! The flow renders full-window with its own top row (brand, step ticks, the three window controls)
//! and no rail or normal top bar. Every decision about which step is showing and what it implies
//! lives in `mirk-ui-model::onboarding`; this module only draws the step and wires the controls.

use gpui::{
    div, prelude::*, px, relative, svg, Animation, AnimationExt, AnyElement, MouseButton,
    SharedString,
};
use mirk_i18n::Translate;
use mirk_ui_model::onboarding::{OnboardingState, Step, TOTAL_STEPS};

use crate::actions::WindowAction;
use crate::theme;
use crate::window_bar::{self, BarActions};

const ICON_FOLDER: &[u8] = include_bytes!("../assets/icons/folder.svg");
const ICON_BACK: &[u8] = include_bytes!("../assets/icons/arrow_left.svg");
const ART_BOOK: &[u8] = include_bytes!("../assets/illustrations/onboarding-book.svg");
const ART_FOLDER: &[u8] = include_bytes!("../assets/illustrations/onboarding-folder.svg");
const ART_SCAN: &[u8] = include_bytes!("../assets/illustrations/onboarding-scan.svg");
const ART_EMPTY_FOLDER: &[u8] =
    include_bytes!("../assets/illustrations/onboarding-empty-folder.svg");
const COVER_HOJAS: &[u8] = include_bytes!("../assets/illustrations/cover-hojas-secas.svg");
const COVER_LUNA: &[u8] = include_bytes!("../assets/illustrations/cover-la-luna-rota.svg");
const COVER_CUADERNO: &[u8] = include_bytes!("../assets/illustrations/cover-cuaderno-de-campo.svg");

/// The scope drawing of board 02 (a folder tree), kept inline because no other screen uses it.
const ICON_SCOPE: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" width="20" height="20" fill="none" stroke="currentColor" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round"><path d="M4 4v12q0 2 2 2h3M4 7h5M11 4h4l1.5 1.5H21V11H11ZM11 14h4l1.5 1.5H21V21H11Z"/></svg>"#;

/// The diamond bullet of the two welcome notes (board 01).
const ICON_DIAMOND: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 8 8" width="6" height="6"><path d="M4 0L8 4L4 8L0 4Z" fill="currentColor"/></svg>"#;

/// Below this measured width the compact 430 × 844 boards are used.
pub const COMPACT_MAX_WIDTH: f64 = 520.0;

/// Whether the window is narrow enough for the compact artboards.
pub fn is_compact(window_width: Option<f64>) -> bool {
    window_width.is_some_and(|width| width <= COMPACT_MAX_WIDTH)
}

/// Inserts zero-width break opportunities into a path so a long one wraps inside its row.
pub fn breakable_path(path: &str) -> String {
    let mut out = String::with_capacity(path.len() + path.len() / 8);
    let mut run = 0usize;
    for ch in path.chars() {
        out.push(ch);
        if ch == '/' || ch == '\\' {
            out.push('\u{200B}');
            run = 0;
        } else {
            run += 1;
            if run >= 18 {
                out.push('\u{200B}');
                run = 0;
            }
        }
    }
    out
}

/// The onboarding flow's UI state while it owns the window.
pub struct Onboarding {
    pub state: OnboardingState,
}

impl Onboarding {
    pub fn new() -> Self {
        Self {
            state: OnboardingState::new(),
        }
    }
}

impl Default for Onboarding {
    fn default() -> Self {
        Self::new()
    }
}

/// What the onboarding controls ask the shell to do.
pub struct OnboardingActions {
    /// Opens the native folder picker. A chosen folder moves to step 2 (or replaces the path on it).
    pub choose_folder: WindowAction,
    /// "Configurar después": marks onboarding done and lands the empty Biblioteca.
    pub skip: WindowAction,
    /// Step 2's back control returns to Welcome.
    pub back: WindowAction,
    /// Starts the background scan of the chosen folder.
    pub scan: WindowAction,
    /// Cancels the running scan and returns to step 2 with the same path.
    pub cancel_scan: WindowAction,
    /// "Abrir la biblioteca" marks onboarding done and lands Biblioteca.
    pub open_library: WindowAction,
}

fn brand(t: Translate) -> impl IntoElement {
    div()
        .flex()
        .items_center()
        .gap(px(9.0))
        .text_color(theme::fg())
        .child(
            div()
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .size(px(26.0))
                .rounded(theme::r_xs())
                .bg(theme::brand())
                .shadow(theme::brand_mark_shadow())
                .text_color(theme::fg_on_loud())
                .font_family(theme::FONT_DISPLAY)
                .text_size(px(17.0))
                .line_height(px(17.0))
                .child("m"),
        )
        .child(
            div()
                .font_family(theme::FONT_DISPLAY)
                .text_size(px(20.0))
                .child(SharedString::from(t.get("app.name"))),
        )
}

fn steps(step: Step, t: Translate) -> impl IntoElement {
    let lit = step.number();
    let step_number = step.number().to_string();
    let aria = t.with("onboarding.stepAria", &[("step", &step_number)]);
    let mut row = div()
        .id("onboarding-steps")
        .flex()
        .flex_none()
        .items_center()
        .gap(px(7.0))
        .aria_label(SharedString::from(aria))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(7.0))
                .children((0..TOTAL_STEPS).map(move |index| {
                    div()
                        .w(px(16.0))
                        .h(px(2.0))
                        .rounded(px(2.0))
                        .bg(if index < lit {
                            theme::brand_mid()
                        } else {
                            theme::surface_3()
                        })
                })),
        );
    row = row.child(
        div()
            .ml(px(3.0))
            .text_size(theme::text_xs())
            .text_color(theme::fg_muted())
            .child(SharedString::from(format!(
                "{} / {}",
                step.number(),
                TOTAL_STEPS
            ))),
    );
    row
}

fn top_row(
    step: Step,
    t: Translate,
    maximized: bool,
    bar_actions: &BarActions,
) -> impl IntoElement {
    let toggle = bar_actions.toggle_maximize.clone();
    div()
        .id("onboarding-top")
        .flex()
        .flex_none()
        .items_center()
        .w_full()
        .h(px(40.0))
        .on_mouse_down(MouseButton::Left, move |event, window, cx| {
            if event.click_count >= 2 {
                toggle(window, cx);
            } else {
                window.start_window_move();
            }
        })
        .child(
            div()
                .flex()
                .flex_1()
                .min_w(px(0.0))
                .items_center()
                .justify_start()
                .child(brand(t)),
        )
        .child(steps(step, t))
        .child(
            div()
                .flex()
                .flex_1()
                .min_w(px(0.0))
                .items_center()
                .justify_end()
                .child(window_bar::control_buttons(t, maximized, bar_actions, 2.0)),
        )
}

fn kicker(label: String) -> impl IntoElement {
    div()
        .flex()
        .items_center()
        .gap(px(8.0))
        .mb(px(10.0))
        .child(
            div()
                .flex_none()
                .size(px(6.0))
                .rounded_full()
                .bg(theme::brand_mid()),
        )
        .child(
            div()
                .text_size(px(12.0))
                .font_weight(theme::weight_medium())
                .text_color(theme::fg_muted())
                .child(SharedString::from(label.to_uppercase())),
        )
}

fn eyebrow(label: String) -> impl IntoElement {
    div()
        .mb(px(10.0))
        .text_size(px(12.0))
        .font_weight(theme::weight_medium())
        .text_color(theme::fg_muted())
        .child(SharedString::from(label.to_uppercase()))
}

fn copy_block(state: &OnboardingState, t: Translate) -> impl IntoElement {
    let step = state.step();
    div()
        .flex()
        .flex_none()
        .flex_col()
        .w_full()
        .max_w(px(470.0))
        .child(kicker(t.get(step.kicker_key())))
        .child(
            div()
                .font_family(theme::FONT_DISPLAY)
                .font_weight(theme::weight_regular())
                .text_size(theme::display())
                .line_height(px(33.6))
                .text_color(theme::fg())
                .whitespace_normal()
                .child(SharedString::from(state.title(&t))),
        )
        .child(
            div()
                .mt(px(10.0))
                .text_size(theme::text_base())
                .line_height(px(22.4))
                .text_color(theme::fg_muted())
                .whitespace_normal()
                .child(SharedString::from(t.get(step.lede_key()))),
        )
}

fn loud_button(id: &'static str, label: String, action: WindowAction) -> impl IntoElement {
    div()
        .id(id)
        .flex()
        .items_center()
        .justify_center()
        .gap(px(8.0))
        .px(px(18.0))
        .py(px(11.0))
        .rounded(theme::r_sm())
        .bg(theme::fg())
        .text_color(theme::fg_on_loud())
        .text_size(theme::text_sm())
        .font_weight(theme::weight_semibold())
        .cursor_pointer()
        .hover(|style| style.bg(theme::primary_hover()))
        .aria_label(SharedString::from(label.clone()))
        .on_click(move |_event, window, cx| action(window, cx))
        .child(SharedString::from(label))
}

fn quiet_button(id: &'static str, label: String, action: WindowAction) -> impl IntoElement {
    div()
        .id(id)
        .flex()
        .items_center()
        .justify_center()
        .gap(px(8.0))
        .px(px(12.0))
        .py(px(10.0))
        .rounded(theme::r_sm())
        .text_color(theme::fg_muted())
        .text_size(theme::text_sm())
        .cursor_pointer()
        .hover(|style| style.bg(theme::surface_1()).text_color(theme::fg()))
        .aria_label(SharedString::from(label.clone()))
        .on_click(move |_event, window, cx| action(window, cx))
        .child(SharedString::from(label))
}

fn quiet_small_button(id: &'static str, label: String, action: WindowAction) -> impl IntoElement {
    div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .ml(px(-8.0))
        .px(px(8.0))
        .py(px(6.0))
        .rounded(theme::r_sm())
        .text_color(theme::fg_muted())
        .text_size(theme::text_sm())
        .cursor_pointer()
        .hover(|style| style.bg(theme::surface_1()).text_color(theme::fg()))
        .aria_label(SharedString::from(label.clone()))
        .on_click(move |_event, window, cx| action(window, cx))
        .child(SharedString::from(label))
}

fn back_button(t: Translate, action: WindowAction) -> impl IntoElement {
    let label = t.get("onboarding.folder.back");
    div()
        .id("onboarding-back")
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(40.0))
        .border_1()
        .border_color(theme::line())
        .rounded(theme::r_sm())
        .cursor_pointer()
        .hover(|style| style.bg(theme::surface_1()))
        .aria_label(SharedString::from(label))
        .on_click(move |_event, window, cx| action(window, cx))
        .child(
            svg()
                .data(ICON_BACK)
                .size(px(20.0))
                .text_color(theme::fg_muted()),
        )
}

fn art_stage(data: &'static [u8], compact: bool) -> impl IntoElement {
    let (width, height, stage_height) = if compact {
        (380.0, 270.0, 270.0)
    } else {
        (428.0, 320.0, 320.0)
    };
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .w_full()
        .h(px(stage_height))
        .child(
            theme::illustration(data)
                .w(px(width))
                .h(px(height))
                .object_fit(gpui::ObjectFit::Contain),
        )
}

fn cover(data: &'static [u8], width: f32, height: f32) -> impl IntoElement {
    div()
        .flex_none()
        .rounded(px(2.0))
        .overflow_hidden()
        .shadow(theme::onboarding_cover_shadow())
        .child(
            theme::illustration(data)
                .w(px(width))
                .h(px(height))
                .object_fit(gpui::ObjectFit::Contain),
        )
}

fn covers_stage(compact: bool, t: Translate) -> impl IntoElement {
    let (width, height, gap, stage_height) = if compact {
        (106.0, 159.0, 14.0, 270.0)
    } else {
        (152.0, 228.0, 20.0, 320.0)
    };
    div()
        .id("onboarding-covers")
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .gap(px(gap))
        .w_full()
        .h(px(stage_height))
        .aria_label(SharedString::from(t.get("onboarding.coversAria")))
        .child(cover(COVER_HOJAS, width, height))
        .child(cover(COVER_LUNA, width, height))
        .child(cover(COVER_CUADERNO, width, height))
}

fn notes_card(t: Translate) -> impl IntoElement {
    let note = |title: String, body: String, first: bool| {
        let mut block = div()
            .relative()
            .pl(px(18.0))
            .child(
                div()
                    .absolute()
                    .left(px(2.0))
                    .top(px(if first { 6.0 } else { 20.0 }))
                    .child(
                        svg()
                            .data(ICON_DIAMOND)
                            .size(px(6.0))
                            .text_color(theme::brand_mid()),
                    ),
            )
            .child(
                div()
                    .text_size(theme::text_sm())
                    .font_weight(theme::weight_semibold())
                    .text_color(theme::fg())
                    .child(SharedString::from(title)),
            )
            .child(
                div()
                    .mt(px(3.0))
                    .text_size(theme::text_sm())
                    .line_height(px(19.5))
                    .text_color(theme::fg_muted())
                    .whitespace_normal()
                    .child(SharedString::from(body)),
            );
        if !first {
            block = block
                .mt(px(14.0))
                .pt(px(14.0))
                .border_t_1()
                .border_color(theme::line());
        }
        block
    };

    div()
        .flex()
        .flex_col()
        .p(px(14.0))
        .px(px(16.0))
        .border_1()
        .border_color(theme::line())
        .rounded(theme::r_md())
        .bg(theme::surface())
        .child(note(
            t.get("onboarding.welcome.readOnlyTitle"),
            t.get("onboarding.welcome.readOnlyBody"),
            true,
        ))
        .child(note(
            t.get("onboarding.welcome.pdfOnlyTitle"),
            t.get("onboarding.welcome.pdfOnlyBody"),
            false,
        ))
}

fn folder_card(
    state: &OnboardingState,
    t: Translate,
    compact: bool,
    actions: &OnboardingActions,
) -> impl IntoElement {
    let path = state.path().unwrap_or_default();
    let mut pickrow = div()
        .flex()
        .items_center()
        .gap(px(12.0))
        .w_full()
        .min_w(px(0.0))
        .px(px(12.0))
        .py(px(10.0))
        .border_1()
        .border_color(theme::line_strong())
        .rounded(theme::r_sm())
        .bg(theme::surface_1());
    if !compact {
        pickrow = pickrow.child(
            svg()
                .data(ICON_FOLDER)
                .flex_none()
                .size(px(20.0))
                .text_color(theme::fg_muted()),
        );
    }
    pickrow = pickrow
        .child(
            div()
                .flex_1()
                .min_w(px(0.0))
                .text_size(theme::text_sm())
                .font_weight(theme::weight_medium())
                .text_color(theme::fg())
                .whitespace_normal()
                .child(SharedString::from(breakable_path(path))),
        )
        .child(quiet_small_button(
            "onboarding-change-folder",
            t.get("onboarding.folder.change"),
            actions.choose_folder.clone(),
        ));

    let mut scope = div()
        .flex()
        .items_start()
        .gap(px(12.0))
        .mt(px(16.0))
        .w_full();
    if !compact {
        scope = scope.child(
            svg()
                .data(ICON_SCOPE)
                .flex_none()
                .size(px(20.0))
                .mt(px(2.0))
                .text_color(theme::fg_muted()),
        );
    }
    scope = scope.child(
        div()
            .flex_1()
            .min_w(px(0.0))
            .child(
                div()
                    .text_size(theme::text_sm())
                    .text_color(theme::fg())
                    .child(SharedString::from(t.get("onboarding.folder.subfolders"))),
            )
            .child(
                div()
                    .mt(px(3.0))
                    .text_size(theme::text_sm())
                    .text_color(theme::fg_muted())
                    .child(SharedString::from(t.get("onboarding.folder.pdfOnly"))),
            ),
    );

    let mut card = div()
        .flex()
        .flex_col()
        .w_full()
        .p(px(16.0))
        .border_1()
        .border_color(theme::line())
        .rounded(theme::r_md())
        .bg(theme::surface())
        .child(pickrow)
        .child(scope);
    if let Some(code) = state.error_code() {
        card = card.child(
            div()
                .mt(px(12.0))
                .text_size(theme::text_sm())
                .line_height(px(19.5))
                .text_color(theme::danger())
                .whitespace_normal()
                .child(SharedString::from(t.error_sentence(Some(code)))),
        );
    }
    card
}

fn summary(rows: Vec<(String, String)>, row_padding: f32) -> impl IntoElement {
    let count = rows.len();
    let mut list = div().flex().flex_col().w_full();
    for (index, (label, value)) in rows.into_iter().enumerate() {
        let mut row = div()
            .flex()
            .flex_row()
            .items_baseline()
            .gap(px(16.0))
            .py(px(row_padding))
            .border_t_1()
            .border_color(theme::line());
        if index + 1 == count {
            row = row.border_b_1();
        }
        list = list.child(
            row.child(
                div()
                    .flex_none()
                    .w(px(84.0))
                    .text_size(theme::text_sm())
                    .text_color(theme::fg_muted())
                    .child(SharedString::from(label)),
            )
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.0))
                    .text_size(theme::text_sm())
                    .font_weight(theme::weight_medium())
                    .text_color(theme::fg())
                    .whitespace_normal()
                    .child(SharedString::from(value)),
            ),
        );
    }
    list
}

fn scan_lines(state: &OnboardingState, t: Translate) -> Vec<(String, String)> {
    vec![
        (
            t.get("onboarding.summary.folder"),
            breakable_path(state.path().unwrap_or_default()),
        ),
        (
            t.get("onboarding.summary.scope"),
            t.get("onboarding.summary.scopeValue"),
        ),
    ]
}

/// The scanning loader's phase in radians for a normalized 0–1 animation delta.
fn scan_phase(delta: f32) -> f32 {
    delta.rem_euclid(1.0) * std::f32::consts::TAU
}

/// The moving segment's `(left, width)` as fractions of the track.
///
/// The segment travels left → right → left on a cosine so its turnaround is seamless (no jump when
/// `repeat_synced` restarts), while its width breathes slightly. At `delta == 0` it is visible at
/// the left edge, which is also the static frame under reduced motion.
fn scan_bar_frame(delta: f32) -> (f32, f32) {
    let phase = scan_phase(delta);
    let travel = 0.5 - 0.5 * phase.cos();
    let width = 0.26 + 0.08 * phase.sin();
    (travel * (1.0 - width), width)
}

/// The status dot's opacity: bright at the left edge, softly dimmer at the turnaround, and back,
/// with no abrupt reset at the loop boundary. `delta == 0` is fully visible for reduced motion.
fn scan_pulse_opacity(delta: f32) -> f32 {
    0.4 + 0.6 * (0.5 + 0.5 * scan_phase(delta).cos())
}

fn scanning_box(state: &OnboardingState, t: Translate) -> impl IntoElement {
    div()
        .flex()
        .flex_col()
        .w_full()
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(12.0))
                .mb(px(12.0))
                .child(
                    div()
                        .text_size(theme::text_sm())
                        .font_weight(theme::weight_medium())
                        .text_color(theme::fg())
                        .child(SharedString::from(t.get("onboarding.scanning.status"))),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(7.0))
                        .text_size(theme::text_sm())
                        .text_color(theme::fg_muted())
                        .child(
                            div()
                                .flex_none()
                                .size(px(7.0))
                                .rounded_full()
                                .bg(theme::brand_mid())
                                .with_animation(
                                    "onboarding-scan-pulse",
                                    Animation::new(std::time::Duration::from_millis(1_200))
                                        .repeat_synced(),
                                    |dot, delta| dot.opacity(scan_pulse_opacity(delta)),
                                ),
                        )
                        .child(SharedString::from(t.get("onboarding.scanning.inProgress"))),
                ),
        )
        .child(
            div()
                .id("onboarding-progress")
                .relative()
                .w_full()
                .h(px(3.0))
                .rounded(theme::r_full())
                .bg(theme::surface_3())
                .overflow_hidden()
                .aria_label(SharedString::from(
                    t.get("onboarding.scanning.progressAria"),
                ))
                .child(
                    div()
                        .id("onboarding-progress-fill")
                        .absolute()
                        .top(px(0.0))
                        .bottom(px(0.0))
                        .left(px(0.0))
                        .w(relative(0.26))
                        .rounded(theme::r_full())
                        .bg(theme::brand_mid())
                        .with_animation(
                            "onboarding-scan-progress",
                            Animation::new(std::time::Duration::from_millis(1_600)).repeat_synced(),
                            |bar, delta| {
                                let (left, width) = scan_bar_frame(delta);
                                bar.left(relative(left)).w(relative(width))
                            },
                        ),
                ),
        )
        .child(
            div()
                .mt(px(12.0))
                .text_size(theme::text_sm())
                .line_height(px(19.5))
                .text_color(theme::fg_muted())
                .whitespace_normal()
                .child(SharedString::from(t.get("onboarding.scanning.note"))),
        )
        .child(
            div()
                .mt(px(18.0))
                .w_full()
                .child(summary(scan_lines(state, t), 10.0)),
        )
}

fn extra_block(
    state: &OnboardingState,
    t: Translate,
    compact: bool,
    actions: &OnboardingActions,
) -> AnyElement {
    let mut block = div().flex().flex_col().w_full().max_w(px(470.0)).my_auto();
    match state.step() {
        Step::Welcome => {
            block = block
                .child(eyebrow(t.get("onboarding.welcome.eyebrow")))
                .child(notes_card(t));
        }
        Step::Folder => {
            block = block
                .child(eyebrow(t.get("onboarding.folder.eyebrow")))
                .child(folder_card(state, t, compact, actions));
        }
        Step::Scanning => {
            block = block.child(scanning_box(state, t));
        }
        Step::Ready => {
            let mut rows = scan_lines(state, t);
            let count = state.found().to_string();
            rows.push((
                t.get("onboarding.summary.total"),
                t.with("onboarding.summary.pdfCount", &[("count", &count)]),
            ));
            block = block
                .child(eyebrow(t.get("onboarding.summary.heading")))
                .child(summary(rows, 12.0));
        }
        Step::NoPdfs => {
            let mut rows = scan_lines(state, t);
            rows.push((
                t.get("onboarding.summary.found"),
                t.get("onboarding.summary.noneFound"),
            ));
            block = block
                .child(eyebrow(t.get("onboarding.summary.heading")))
                .child(summary(rows, 12.0));
        }
    }
    block.into_any_element()
}

fn foot(state: &OnboardingState, t: Translate, actions: &OnboardingActions) -> impl IntoElement {
    let step = state.step();
    let mut acts = div()
        .flex()
        .flex_row()
        .flex_wrap()
        .items_center()
        .gap_x(px(14.0))
        .gap_y(px(10.0));
    match step {
        Step::Welcome => {
            acts = acts
                .child(loud_button(
                    "onboarding-choose-folder",
                    t.get("onboarding.welcome.choose"),
                    actions.choose_folder.clone(),
                ))
                .child(quiet_button(
                    "onboarding-skip",
                    t.get("onboarding.welcome.later"),
                    actions.skip.clone(),
                ));
        }
        Step::Folder => {
            acts = acts
                .child(back_button(t, actions.back.clone()))
                .child(loud_button(
                    "onboarding-scan",
                    t.get("onboarding.folder.scan"),
                    actions.scan.clone(),
                ));
        }
        Step::Scanning => {
            acts = acts.child(quiet_button(
                "onboarding-cancel-scan",
                t.get("onboarding.scanning.cancel"),
                actions.cancel_scan.clone(),
            ));
        }
        Step::Ready => {
            acts = acts
                .child(loud_button(
                    "onboarding-open-library",
                    t.get("onboarding.ready.open"),
                    actions.open_library.clone(),
                ))
                .child(quiet_button(
                    "onboarding-add-another-folder",
                    t.get("onboarding.ready.addAnother"),
                    actions.choose_folder.clone(),
                ));
        }
        Step::NoPdfs => {
            acts = acts.child(loud_button(
                "onboarding-choose-another-folder",
                t.get("onboarding.empty.chooseAnother"),
                actions.choose_folder.clone(),
            ));
        }
    }

    div()
        .flex()
        .flex_none()
        .flex_col()
        .w_full()
        .max_w(px(470.0))
        .gap(px(12.0))
        .child(acts)
        .child(
            div()
                .min_h(px(39.0))
                .text_size(theme::text_sm())
                .line_height(px(19.5))
                .text_color(theme::fg_muted())
                .whitespace_normal()
                .child(SharedString::from(t.get(step.hint_key()))),
        )
}

/// Renders the onboarding flow full-window for the current step.
pub fn render(
    state: &OnboardingState,
    window_width: Option<f64>,
    t: Translate,
    actions: &OnboardingActions,
    bar_actions: &BarActions,
    maximized: bool,
) -> AnyElement {
    let compact = is_compact(window_width);
    let padding_x = if compact { 20.0 } else { 28.0 };
    let step = state.step();

    let stage: AnyElement = match step {
        Step::Welcome => art_stage(ART_BOOK, compact).into_any_element(),
        Step::Folder => art_stage(ART_FOLDER, compact).into_any_element(),
        Step::Scanning => art_stage(ART_SCAN, compact).into_any_element(),
        Step::Ready => covers_stage(compact, t).into_any_element(),
        Step::NoPdfs => art_stage(ART_EMPTY_FOLDER, compact).into_any_element(),
    };

    div()
        .id("onboarding")
        .size_full()
        .flex()
        .flex_col()
        .items_center()
        .overflow_hidden()
        .px(px(padding_x))
        .pt(px(18.0))
        .pb(px(24.0))
        .bg(theme::canvas())
        .text_color(theme::fg())
        .font_family(theme::FONT_SANS)
        .text_size(theme::text_base())
        .child(top_row(step, t, maximized, bar_actions))
        .child(stage)
        .child(copy_block(state, t))
        .child(
            div()
                .id("onboarding-extra")
                .flex()
                .flex_1()
                .min_h(px(0.0))
                .flex_col()
                .items_center()
                .w_full()
                .overflow_y_scroll()
                .child(extra_block(state, t, compact, actions)),
        )
        .child(foot(state, t, actions))
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_compact_boards_are_chosen_at_or_below_the_measured_threshold() {
        assert!(is_compact(Some(430.0)));
        assert!(is_compact(Some(COMPACT_MAX_WIDTH)));
        assert!(!is_compact(Some(COMPACT_MAX_WIDTH + 1.0)));
        assert!(!is_compact(Some(634.0)));
        assert!(!is_compact(None));
    }

    #[test]
    fn the_scan_loader_turns_around_seamlessly_and_stays_visible_at_rest() {
        let (left, width) = scan_bar_frame(0.0);
        assert_eq!(left, 0.0);
        assert!((width - 0.26).abs() < 0.001);
        assert!((scan_bar_frame(1.0).0 - left).abs() < 0.001);
        assert!((scan_bar_frame(1.0).1 - width).abs() < 0.001);
        assert!((scan_pulse_opacity(0.0) - 1.0).abs() < 0.001);
        assert!((scan_pulse_opacity(1.0) - 1.0).abs() < 0.001);
        // Quarter period: halfway across, breathing wider; half period: at the right edge.
        let (left_q, width_q) = scan_bar_frame(0.25);
        assert!((left_q - 0.33).abs() < 0.001, "{left_q}");
        assert!((width_q - 0.34).abs() < 0.001, "{width_q}");
        let (left_h, width_h) = scan_bar_frame(0.5);
        assert!((left_h + width_h - 1.0).abs() < 0.001);
        assert!((scan_pulse_opacity(0.5) - 0.4).abs() < 0.001);
        // The segment never leaves the track at any sampled phase.
        for step in 0..=100 {
            let delta = step as f32 / 100.0;
            let (left, width) = scan_bar_frame(delta);
            assert!(left >= -0.001 && width > 0.0 && left + width <= 1.001);
        }
    }

    #[test]
    fn a_long_path_gains_invisible_break_opportunities_without_losing_its_text() {
        let path = "/home/ana/Documentos/Lecturas/MuyLargaCarpetaDeLibrosAntiguos";
        let broken = breakable_path(path);
        assert!(broken.contains('\u{200B}'));
        assert_eq!(broken.replace('\u{200B}', ""), path);
    }
}
