// SPDX-License-Identifier: GPL-3.0-only

//! The tray icon shown while Mail runs, including after its window is
//! closed, when it keeps checking for new mail in the background. Clicking
//! the icon opens the window; its menu opens the window or quits Mail.

use cosmic::iced::{Subscription, futures::channel::mpsc, stream};
use ksni::TrayMethods;

use crate::config::APP_ID;
use crate::fl;

#[derive(Clone, Copy, Debug)]
pub enum Event {
    Open,
    Quit,
}

struct Tray {
    events: mpsc::Sender<Event>,
}

impl Tray {
    fn send(&mut self, event: Event) {
        // The channel is only full if the app has stopped reading it, and
        // then there is nothing useful to do with the click.
        let _ = self.events.try_send(event);
    }
}

impl ksni::Tray for Tray {
    fn id(&self) -> String {
        APP_ID.into()
    }

    fn title(&self) -> String {
        fl!("app-title")
    }

    fn icon_name(&self) -> String {
        // Monochrome, so the panel draws it in its own colour like the
        // other tray icons.
        format!("{APP_ID}-symbolic")
    }

    fn category(&self) -> ksni::Category {
        ksni::Category::Communications
    }

    fn activate(&mut self, _x: i32, _y: i32) {
        self.send(Event::Open);
    }

    fn menu(&self) -> Vec<ksni::MenuItem<Self>> {
        use ksni::menu::StandardItem;
        vec![
            StandardItem {
                label: fl!("tray-open"),
                activate: Box::new(|tray: &mut Self| tray.send(Event::Open)),
                ..Default::default()
            }
            .into(),
            ksni::MenuItem::Separator,
            StandardItem {
                label: fl!("mail-quit"),
                icon_name: "application-exit-symbolic".into(),
                activate: Box::new(|tray: &mut Self| tray.send(Event::Quit)),
                ..Default::default()
            }
            .into(),
        ]
    }
}

/// Shows the tray icon for as long as the subscription is active, and
/// reports clicks on it.
pub fn subscription() -> Subscription<Event> {
    Subscription::run(|| {
        stream::channel(4, async |events| {
            // A Flatpak sandbox may not own the usual well-known bus name,
            // so there the icon registers under the connection's own name.
            let sandboxed = std::path::Path::new("/.flatpak-info").exists();
            match (Tray { events }).disable_dbus_name(sandboxed).spawn().await {
                // Keep the handle: dropping it would remove the icon.
                Ok(_handle) => std::future::pending::<()>().await,
                // Without a tray host there is no icon; Mail still runs.
                Err(error) => eprintln!("mail: could not show the tray icon: {error}"),
            }
        })
    })
}
