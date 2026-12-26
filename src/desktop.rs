//! winit supplies no system theme on Wayland. Feed egui the Settings portal's
//! latest color scheme without waiting for a session bus on the UI thread.
use eframe::egui;
use std::sync::{
    Arc,
    atomic::{AtomicU32, Ordering},
};

#[derive(Clone, Default)]
pub struct Appearance(Arc<AtomicU32>);

impl Appearance {
    pub fn theme(&self) -> Option<egui::Theme> {
        match self.0.load(Ordering::Relaxed) {
            1 => Some(egui::Theme::Dark),
            2 => Some(egui::Theme::Light),
            _ => None,
        }
    }

    pub fn report(&self, ctx: &egui::Context, scheme: u32) {
        let previous = self.0.swap(scheme, Ordering::Relaxed);
        // Dark is also the fallback for an unknown or unset preference.
        if (previous == 2) != (scheme == 2)
            && ctx.options(|opt| opt.theme_preference == egui::ThemePreference::System)
        {
            ctx.request_repaint();
        }
    }

    #[cfg(target_os = "linux")]
    pub fn listen(&self, ctx: egui::Context) {
        // Do not ask libdbus to start a new session bus.
        let Ok(address) = std::env::var("DBUS_SESSION_BUS_ADDRESS") else {
            return;
        };
        if address.is_empty() {
            return;
        }
        let desktop = self.clone();
        let _ = std::thread::Builder::new()
            .name("appearance".into())
            .spawn(move || {
                let _ = watch(&address, |scheme| desktop.report(&ctx, scheme));
                desktop.report(&ctx, 0);
            });
    }
}

#[cfg(target_os = "linux")]
fn watch(address: &str, report: impl Fn(u32)) -> Result<(), dbus::Error> {
    use dbus::{
        arg::{PropMap, Variant, prop_cast},
        blocking::Connection,
        message::MatchRule,
    };
    use std::{collections::HashMap, time::Duration};

    const PORTAL: &str = "org.freedesktop.portal.Desktop";
    const PATH: &str = "/org/freedesktop/portal/desktop";
    const SETTINGS: &str = "org.freedesktop.portal.Settings";
    const APPEARANCE: &str = "org.freedesktop.appearance";
    const KEY: &str = "color-scheme";

    let bus = Connection::new_address(address)?;
    let owner = MatchRule::new_signal("org.freedesktop.DBus", "NameOwnerChanged")
        .with_strict_sender("org.freedesktop.DBus");
    let changed = MatchRule::new_signal(SETTINGS, "SettingChanged")
        .with_sender(PORTAL)
        .with_path(PATH);
    // Subscribe before reading so changes during startup are queued.
    bus.add_match_no_cb(&format!("{},arg0='{PORTAL}'", owner.match_str()))?;
    bus.add_match_no_cb(&format!(
        "{},arg0='{APPEARANCE}',arg1='{KEY}'",
        changed.match_str()
    ))?;

    // ReadAll works with both versions of the Settings portal.
    let portal = bus.with_proxy(PORTAL, PATH, Duration::from_secs(5));
    let read = || -> Option<u32> {
        let (values,): (HashMap<String, PropMap>,) = portal
            .method_call(SETTINGS, "ReadAll", (vec![APPEARANCE],))
            .ok()?;
        prop_cast(values.get(APPEARANCE)?, KEY).copied()
    };
    report(read().unwrap_or_default());

    let channel = bus.channel();
    loop {
        while let Some(message) = channel.pop_message() {
            if changed.matches(&message)
                && let Ok((APPEARANCE, KEY, Variant(scheme))) =
                    message.read3::<&str, &str, Variant<u32>>()
            {
                report(scheme);
            } else if owner.matches(&message)
                && let Ok((PORTAL, _, new)) = message.read3::<&str, &str, &str>()
            {
                report(if new.is_empty() {
                    0
                } else {
                    read().unwrap_or_default()
                });
            }
        }
        if channel.read_write(None).is_err() {
            return Ok(());
        }
    }
}
