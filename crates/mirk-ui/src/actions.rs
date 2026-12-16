//! The callback types the GPUI screens carry in their action bundles.
//!
//! Every closure the shell hands a screen is an `Rc<dyn Fn(...)>` over the window and app, which is
//! noisy in each field that stores one. These aliases name the shapes once so the action structs stay
//! readable and the rendering modules agree on what a control callback is.

use std::rc::Rc;

use gpui::{App, Window};
use mirk_ui_model::screens::Screen;

/// A control that takes no arguments beyond the window and app.
pub type WindowAction = Rc<dyn Fn(&mut Window, &mut App)>;

/// A control that routes to one of the rail's screens.
pub type NavigateAction = Rc<dyn Fn(Screen, &mut Window, &mut App)>;

/// A control that carries one string.
pub type StrAction = Rc<dyn Fn(&str, &mut Window, &mut App)>;

/// A control that carries one typed value.
pub type ValueAction<T> = Rc<dyn Fn(T, &mut Window, &mut App)>;

/// A text-input edit handler that needs only the application.
pub type AppValueAction<T> = Rc<dyn Fn(T, &mut App)>;
