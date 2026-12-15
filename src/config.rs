// SPDX-License-Identifier: GPL-3.0-only

use crate::fl;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use uuid::Uuid;

use cosmic::cosmic_config::{self, CosmicConfigEntry, cosmic_config_derive::CosmicConfigEntry};

/// The application ID: names the desktop entry, config, data and cache
/// directories, and is how the Secret portal identifies the app.
pub const APP_ID: &str = "app.cosmicmail.Mail";

#[derive(Debug, Default, Clone, CosmicConfigEntry, Eq, PartialEq)]
#[version = 1]
pub struct Config {
    pub load_remote_images: bool,
    pub hide_footer: bool,
    pub show_recipient_pictures: bool,
    pub fetch_sender_photos: bool,
    pub message_actions: MessageActions,
    /// Extra From addresses per account, beyond the account's own address,
    /// such as iCloud aliases or custom-domain addresses.
    pub send_as: BTreeMap<Uuid, Vec<String>>,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
pub enum MessageActions {
    IconOnly,
    TextOnly,
    #[default]
    IconAndText,
}

impl MessageActions {
    pub const ALL: [Self; 3] = [Self::IconOnly, Self::TextOnly, Self::IconAndText];

    pub fn label(self) -> String {
        match self {
            Self::IconOnly => fl!("message-actions-icon-only"),
            Self::TextOnly => fl!("message-actions-text-only"),
            Self::IconAndText => fl!("message-actions-icon-and-text"),
        }
    }
}
