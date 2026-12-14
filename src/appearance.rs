use eframe::egui::{Color32, Context, Theme};

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Appearance {
    pub mode: Theme,
    pub accent: Color32,
}

pub struct ViewportColors {
    pub center: Color32,
    pub edge: Color32,
    pub grid: Color32,
    pub wire: Color32,
}

impl Default for Appearance {
    fn default() -> Self {
        Self {
            mode: Theme::Dark,
            accent: Color32::from_rgb(0, 120, 212),
        }
    }
}

pub struct ThemeMonitor {
    current: Appearance,
    native_mode: Option<Theme>,
    #[cfg(windows)]
    native: Option<windows_theme::Settings>,
}

impl ThemeMonitor {
    pub fn new(ctx: &Context) -> Self {
        Self {
            current: Appearance::default(),
            native_mode: None,
            #[cfg(windows)]
            native: windows_theme::Settings::new(ctx),
        }
    }

    pub fn appearance(&mut self, ctx: &Context) -> Appearance {
        #[cfg(windows)]
        if let Some(native) = &self.native {
            if let Some((mode, accent)) = native.read_change(ctx) {
                self.native_mode = mode.or(self.native_mode);
                self.current.accent = accent.unwrap_or(self.current.accent);
            }
        }
        self.current.mode = ctx
            .system_theme()
            .or(self.native_mode)
            .unwrap_or(self.current.mode);
        self.current
    }
}

#[cfg(windows)]
mod windows_theme {
    use std::{
        marker::PhantomData,
        rc::Rc,
        sync::{
            Arc,
            atomic::{AtomicBool, Ordering},
        },
        time::Duration,
    };

    use windows::{
        Foundation::{EventRegistrationToken, TypedEventHandler},
        UI::ViewManagement::{UIColorType, UISettings},
        Win32::System::WinRT::{RO_INIT_SINGLETHREADED, RoInitialize, RoUninitialize},
    };

    use super::{Color32, Context, Theme};

    // A successful initialization must be balanced on the same UI thread.
    struct Apartment {
        initialized: bool,
        thread_bound: PhantomData<Rc<()>>,
    }

    impl Drop for Apartment {
        fn drop(&mut self) {
            if self.initialized {
                // SAFETY: This object stays on its initialization thread.
                unsafe { RoUninitialize() };
            }
        }
    }

    pub struct Settings {
        settings: UISettings,
        event: Option<EventRegistrationToken>,
        dirty: Arc<AtomicBool>,
        _apartment: Apartment,
    }

    impl Settings {
        pub fn new(ctx: &Context) -> Option<Self> {
            let apartment = Apartment {
                // SAFETY: The UI thread owns and drops the matching apartment guard.
                initialized: unsafe { RoInitialize(RO_INIT_SINGLETHREADED) }.is_ok(),
                thread_bound: PhantomData,
            };
            let settings = UISettings::new().ok()?;
            let dirty = Arc::new(AtomicBool::new(true));
            let dirty_event = Arc::clone(&dirty);
            let ctx = ctx.clone();
            let event = settings
                .ColorValuesChanged(&TypedEventHandler::new(move |_, _| {
                    dirty_event.store(true, Ordering::Release);
                    ctx.request_repaint();
                    Ok(())
                }))
                .ok();
            Some(Self {
                settings,
                event,
                dirty,
                _apartment: apartment,
            })
        }

        pub fn read_change(&self, ctx: &Context) -> Option<(Option<Theme>, Option<Color32>)> {
            if self.event.is_none() {
                ctx.request_repaint_after(Duration::from_secs(2));
            } else if !self.dirty.swap(false, Ordering::AcqRel) {
                return None;
            }
            let mode = self
                .settings
                .GetColorValue(UIColorType::Foreground)
                .ok()
                .map(|color| {
                    // Windows uses a light foreground for its dark application mode.
                    let brightness =
                        2 * u16::from(color.R) + 5 * u16::from(color.G) + u16::from(color.B);
                    if brightness > 8 * 128 {
                        Theme::Dark
                    } else {
                        Theme::Light
                    }
                });
            let accent = self
                .settings
                .GetColorValue(UIColorType::Accent)
                .ok()
                .map(|color| Color32::from_rgb(color.R, color.G, color.B));
            Some((mode, accent))
        }

        #[cfg(test)]
        pub fn subscribed(&self) -> bool {
            self.event.is_some()
        }
    }

    impl Drop for Settings {
        fn drop(&mut self) {
            if let Some(event) = self.event {
                let _ = self.settings.RemoveColorValuesChanged(event);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use eframe::egui::RawInput;

    use super::*;

    #[cfg(windows)]
    #[test]
    fn windows_settings_supply_an_accent_and_change_notifications() {
        let ctx = Context::default();
        let native = windows_theme::Settings::new(&ctx).expect("WinRT color settings");
        assert!(native.subscribed());
        let (mode, accent) = native.read_change(&ctx).expect("initial colors");
        assert!(mode.is_some());
        assert!(accent.is_some());
        assert!(native.read_change(&ctx).is_none());
    }

    #[test]
    fn running_viewer_uses_new_application_mode_on_the_next_frame() {
        let ctx = Context::default();
        let mut monitor = ThemeMonitor::new(&ctx);
        for mode in [Theme::Dark, Theme::Light, Theme::Dark] {
            let _ = ctx.run(
                RawInput {
                    system_theme: Some(mode),
                    ..RawInput::default()
                },
                |ctx| {
                    assert_eq!(monitor.appearance(ctx).mode, mode);
                },
            );
        }
    }
}
