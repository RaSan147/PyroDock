//! Shape-clipped live glass for Mica, Acrylic, and HyperGlass using `rf-glass`.
//! Modeled after `rustyisland/crates/rustyisland/src/glass.rs`.
//!
//! Because `rf-glass` renders strictly inside the given rounded shape rect, it
//! never paints a DWM material over the transparent envelope above the dock.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GlassBackdrop {
    Mica,
    Acrylic,
    HyperGlass,
    Solid,
}

impl GlassBackdrop {
    pub fn from_config(name: &str) -> Self {
        match name.to_ascii_lowercase().as_str() {
            "mica" => Self::Mica,
            "acrylic" => Self::Acrylic,
            "hyperglass" => Self::HyperGlass,
            _ => Self::Solid,
        }
    }
}

#[cfg(windows)]
mod imp {
    use super::GlassBackdrop;
    use rf_glass::{GlassEffects, GlassOptions, GlassState, LookParams};
    use std::sync::{Mutex, OnceLock};

    #[derive(Default)]
    struct State {
        hwnd: isize,
        backdrop: Option<GlassBackdrop>,
        last: Option<GlassOptions>,
    }

    static STATE: OnceLock<Mutex<State>> = OnceLock::new();

    fn state_lock() -> &'static Mutex<State> {
        STATE.get_or_init(|| Mutex::new(State::default()))
    }

    fn apply_look(hwnd: isize, backdrop: GlassBackdrop) {
        let look = match backdrop {
            GlassBackdrop::HyperGlass => LookParams::DEFAULT,
            GlassBackdrop::Acrylic => LookParams {
                frost: 75.0,
                tint: 58.0,
                refraction: 20.0,
                saturation: 50.0,
            },
            GlassBackdrop::Mica => LookParams {
                frost: 95.0,
                tint: 82.0,
                refraction: 0.0,
                saturation: 55.0,
            },
            GlassBackdrop::Solid => return,
        };
        rf_glass::set_look(look);
        rf_glass::set_effects(
            hwnd,
            GlassEffects {
                acrylic: if backdrop == GlassBackdrop::Acrylic {
                    1.0
                } else {
                    0.0
                },
                rim_edges: [0.0; 4],
                ..Default::default()
            },
        );
    }

    /// False when the engine is detached or gave up; the dock then needs its own fill.
    pub fn is_on() -> bool {
        state_lock().lock().is_ok_and(|st| {
            st.hwnd != 0 && !matches!(rf_glass::state(st.hwnd), GlassState::Failed(_))
        })
    }

    pub fn update(hwnd: isize, backdrop: GlassBackdrop, dark: bool, rect: [f32; 4], radius: f32) {
        let Ok(mut st) = state_lock().lock() else {
            return;
        };
        if hwnd == 0 || backdrop == GlassBackdrop::Solid || rect[2] <= 0.0 || rect[3] <= 0.0 {
            if st.hwnd != 0 {
                rf_glass::detach(st.hwnd);
                st.hwnd = 0;
                st.backdrop = None;
                st.last = None;
            }
            return;
        }

        let opts = GlassOptions {
            dark,
            radius_px: Some(radius.max(0.0)),
            cut_corners: true,
            shape: Some(rect),
            shadow: None,
        };

        if st.hwnd != hwnd {
            if st.hwnd != 0 {
                rf_glass::detach(st.hwnd);
            }
            if rf_glass::attach_with(hwnd, opts) {
                st.hwnd = hwnd;
                st.backdrop = Some(backdrop);
                st.last = Some(opts);
                apply_look(hwnd, backdrop);
            } else {
                if matches!(rf_glass::state(hwnd), GlassState::Failed(_)) {
                    rf_glass::detach(hwnd);
                }
                st.hwnd = 0;
                st.backdrop = None;
                st.last = None;
            }
            return;
        }

        if st.backdrop != Some(backdrop) {
            st.backdrop = Some(backdrop);
            apply_look(hwnd, backdrop);
        }

        if st.last != Some(opts) {
            st.last = Some(opts);
            rf_glass::set_options(hwnd, opts);
        }
    }
}

#[cfg(windows)]
pub fn is_on() -> bool {
    imp::is_on()
}

#[cfg(not(windows))]
pub fn is_on() -> bool {
    false
}

#[cfg(windows)]
pub fn update(hwnd: isize, backdrop: GlassBackdrop, dark: bool, rect: [f32; 4], radius: f32) {
    imp::update(hwnd, backdrop, dark, rect, radius);
}

#[cfg(not(windows))]
pub fn update(_hwnd: isize, _backdrop: GlassBackdrop, _dark: bool, _rect: [f32; 4], _radius: f32) {}
