// SPDX-License-Identifier: GPL-3.0-only

use super::threads::ThreadHeaders;
use crate::fl;
use chrono::{Local, TimeZone};
use cosmic::{Element, widget};
use serde::{Deserialize, Serialize};
use std::sync::{Arc, PoisonError, RwLock};
use uuid::Uuid;

/// A kind of mailbox: one of the standard folders, which every account has,
/// or a custom folder of a single account. The sidebar pairs it with an
/// account (see `Place`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Folder {
    Inbox,
    Drafts,
    Sent,
    Archive,
    Junk,
    Trash,
    /// Every starred message of an account, from all its folders except
    /// Spam and Trash. A view: the messages stay in their own folders.
    Starred,
    Custom(CustomId),
}

/// A server folder that is not one of the standard folders.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct CustomFolder {
    pub account: Uuid,
    /// The server's folder name, used to select it.
    pub path: String,
    /// The folder's path for display, with " / " between levels.
    pub label: String,
    /// Whether the folder may be deleted, and if not, why.
    pub removal: Removal,
}

/// Whether a folder may be deleted from the sidebar.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Removal {
    Allowed,
    /// It has subfolders, which deleting it could take along or orphan.
    HasSubfolders,
    /// A standard folder, the Starred view, or one the server marks as
    /// special, such as Gmail's All Mail.
    #[default]
    Protected,
}

/// A handle to a [`CustomFolder`], so [`Folder`] stays `Copy` like the
/// standard folders it is used alongside (in moves, shortcuts and syncs).
/// The same account and path always intern to the same handle.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct CustomId(u32);

static CUSTOM_FOLDERS: RwLock<Vec<Arc<CustomFolder>>> = RwLock::new(Vec::new());

impl CustomFolder {
    pub fn intern(self) -> CustomId {
        let mut folders = CUSTOM_FOLDERS
            .write()
            .unwrap_or_else(PoisonError::into_inner);
        let index = match folders
            .iter()
            .position(|known| known.account == self.account && known.path == self.path)
        {
            Some(index) => {
                if *folders[index] != self {
                    folders[index] = Arc::new(self);
                }
                index
            }
            None => {
                folders.push(Arc::new(self));
                folders.len() - 1
            }
        };
        CustomId(u32::try_from(index).expect("fewer than 2^32 folders"))
    }
}

impl CustomId {
    pub fn get(self) -> Arc<CustomFolder> {
        CUSTOM_FOLDERS
            .read()
            .unwrap_or_else(PoisonError::into_inner)[self.0 as usize]
            .clone()
    }
}

impl Folder {
    pub const ALL: [Self; 6] = [
        Self::Inbox,
        Self::Drafts,
        Self::Sent,
        Self::Archive,
        Self::Junk,
        Self::Trash,
    ];

    /// The standard folders in the order the sidebar lists them.
    pub const SIDEBAR: [Self; 7] = [
        Self::Inbox,
        Self::Starred,
        Self::Drafts,
        Self::Sent,
        Self::Archive,
        Self::Junk,
        Self::Trash,
    ];

    /// Whether the sidebar shows this folder's unread count. Unread mail in
    /// Drafts, Sent and Trash rarely needs attention, so those show none.
    pub fn shows_unread(self) -> bool {
        matches!(
            self,
            Self::Inbox | Self::Archive | Self::Junk | Self::Custom(_)
        )
    }

    pub fn label(self) -> String {
        match self {
            Self::Inbox => fl!("inbox"),
            Self::Drafts => fl!("drafts"),
            Self::Sent => fl!("sent"),
            Self::Archive => fl!("archive-folder"),
            Self::Junk => fl!("junk-folder"),
            Self::Trash => fl!("trash-folder"),
            Self::Starred => fl!("starred-folder"),
            Self::Custom(id) => id.get().label.clone(),
        }
    }

    pub fn icon(self) -> &'static str {
        match self {
            Self::Inbox => "mail-folder-inbox-symbolic",
            Self::Drafts => "document-new-symbolic",
            Self::Sent => "mail-send-symbolic",
            Self::Archive => "mail-archive-symbolic",
            Self::Junk => "mail-mark-junk-symbolic",
            Self::Trash => "user-trash-symbolic",
            Self::Starred => "starred-symbolic",
            Self::Custom(_) => "folder-symbolic",
        }
    }

    /// Whether this folder holds mail of `account`: standard folders hold
    /// every account's mail, a custom folder only its own account's.
    pub fn includes(self, account: Uuid) -> bool {
        match self {
            Self::Custom(id) => id.get().account == account,
            _ => true,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct MailId {
    pub account: Uuid,
    pub folder: String,
    pub uid_validity: u32,
    pub uid: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub graph_id: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Mail {
    pub id: MailId,
    pub account_email: String,
    pub unread: bool,
    #[serde(default)]
    pub flagged: bool,
    pub sender: String,
    pub address: String,
    #[serde(default)]
    pub recipients: Option<Vec<Contact>>,
    pub subject: String,
    pub time: String,
    pub timestamp: i64,
    #[serde(default)]
    pub thread: Option<ThreadHeaders>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Contact {
    pub name: String,
    pub address: String,
}

impl Contact {
    pub fn from_list(addresses: mail_parser::AddressList<'_>) -> Vec<Self> {
        addresses
            .mailboxes()
            .filter_map(|mailbox| {
                let name = mailbox.name().unwrap_or_default();
                let address = mailbox.address().unwrap_or_default();
                (!name.is_empty() || !address.is_empty()).then(|| Self {
                    name: name.to_owned(),
                    address: address.to_owned(),
                })
            })
            .collect()
    }
}

impl Mail {
    pub fn display_time(&self) -> String {
        let Some(date) = Local.timestamp_opt(self.timestamp, 0).single() else {
            return self.time.clone();
        };
        let format = if date.date_naive() == Local::now().date_naive() {
            "%H:%M"
        } else {
            "%Y-%m-%d"
        };
        date.format(format).to_string()
    }

    pub fn sender_picture<'a, Message: 'a>(
        &self,
        size: f32,
        photo: Option<&cosmic::iced::widget::image::Handle>,
    ) -> Element<'a, Message> {
        if let Some(photo) = photo {
            return cosmic::iced::widget::image(photo.clone())
                .width(size)
                .height(size)
                .border_radius(size / 2.0)
                .into();
        }
        let name = if self.sender.is_empty() {
            &self.address
        } else {
            &self.sender
        };
        let initials: String = name
            .split_whitespace()
            .filter_map(|word| word.chars().find(|character| character.is_alphanumeric()))
            .take(2)
            .flat_map(char::to_uppercase)
            .collect();
        let label = if initials.is_empty() {
            "?".into()
        } else {
            initials
        };
        widget::container(widget::text::caption(label))
            .center_x(size)
            .center_y(size)
            .class(cosmic::theme::Container::custom(move |theme| {
                let component = &theme.cosmic().accent;
                cosmic::iced::widget::container::Style {
                    background: Some(cosmic::iced::Color::from(component.base).into()),
                    text_color: Some(component.on.into()),
                    border: cosmic::iced::Border::default().rounded(size / 2.0),
                    ..Default::default()
                }
            }))
            .into()
    }

    pub fn matches(&self, query: &str) -> bool {
        let mut words = query.split_whitespace().peekable();
        if words.peek().is_none() {
            return true;
        }
        let text = format!("{} {} {}", self.sender, self.address, self.subject).to_lowercase();
        words.all(|word| text.contains(&word.to_lowercase()))
    }
}

/// Drops later copies of a message that appears more than once, as mail
/// with several Gmail labels does in the Starred view. Copies are matched
/// by their Message-ID; messages without one are all kept.
pub fn dedupe_by_message_id(messages: &mut Vec<Mail>) {
    let mut seen = std::collections::HashSet::new();
    messages.retain(|mail| {
        mail.thread
            .as_ref()
            .and_then(|thread| thread.message_id.clone())
            .is_none_or(|id| seen.insert(id))
    });
}
