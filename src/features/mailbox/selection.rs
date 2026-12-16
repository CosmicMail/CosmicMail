// SPDX-License-Identifier: GPL-3.0-only

//! Selecting several messages at once, for bulk actions and dragging.
//!
//! The open message (`Mailbox::selected`) stays as it is. Alongside it the
//! mailbox keeps a set of checked messages: Ctrl+click adds or removes one,
//! Shift+click checks a range, Ctrl+A checks the whole list and Esc clears
//! it. Bulk actions apply when two or more messages are checked.
//!
//! Dragging a card moves the checked messages if it is one of them, or
//! otherwise only that card. The drag carries only a marker; the mailbox
//! remembers which messages are being dragged.

use super::{Folder, Mail, MailId, Mailbox, Place};
use cosmic::iced::clipboard::mime::AsMimeTypes;
use std::borrow::Cow;

/// The MIME type of a drag of messages, private to the app so other apps'
/// drags aren't taken for one.
pub const DRAG_MIME: &str = "application/x-app.cosmicmail.mail-messages";

/// What a dragged card offers: a marker, since the messages stay in the app.
#[derive(Clone, Debug)]
pub struct DragMessages;

impl AsMimeTypes for DragMessages {
    fn available(&self) -> Cow<'static, [String]> {
        Cow::Owned(vec![DRAG_MIME.to_owned()])
    }

    fn as_bytes(&self, mime_type: &str) -> Option<Cow<'static, [u8]>> {
        (mime_type == DRAG_MIME).then_some(Cow::Borrowed(&[]))
    }
}

/// How a click with a modifier key changes the checked messages.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Extend {
    /// Ctrl+click: add or remove one message.
    Toggle,
    /// Shift+click: check every message from the last one clicked.
    Range,
}

impl Mailbox {
    /// The checked messages still in the list, in list order.
    pub fn checked(&self) -> Vec<&Mail> {
        self.contents
            .messages
            .iter()
            .filter(|mail| self.checked.contains(&mail.id))
            .collect()
    }

    /// Whether several messages are checked, so bulk actions apply.
    pub fn has_multiple_checked(&self) -> bool {
        self.checked().len() > 1
    }

    pub fn is_checked(&self, id: &MailId) -> bool {
        self.checked.contains(id)
    }

    /// Changes the checked messages for a Ctrl+click or Shift+click on `id`.
    pub fn extend_selection(&mut self, id: &MailId, extend: Extend, query: &str) {
        let open = self.selected().map(|mail| mail.id.clone());
        match extend {
            Extend::Toggle => {
                // The first Ctrl+click adds to the open message, as in a
                // file manager, rather than starting a new set.
                if self.checked.is_empty()
                    && let Some(open) = open.filter(|open| open != id)
                {
                    self.checked.push(open);
                }
                if let Some(position) = self.checked.iter().position(|known| known == id) {
                    self.checked.remove(position);
                } else {
                    self.checked.push(id.clone());
                }
                self.anchor = Some(id.clone());
            }
            Extend::Range => {
                let Some(anchor) = self.anchor.clone().or(open) else {
                    self.checked = vec![id.clone()];
                    self.anchor = Some(id.clone());
                    return;
                };
                let rows: Vec<MailId> = self
                    .thread_rows(query)
                    .iter()
                    .map(|row| row.mail.id.clone())
                    .collect();
                let (Some(start), Some(end)) = (
                    rows.iter().position(|row| *row == anchor),
                    rows.iter().position(|row| row == id),
                ) else {
                    return;
                };
                let (start, end) = (start.min(end), start.max(end));
                self.checked = rows[start..=end].to_vec();
                // The anchor stays, so another Shift+click moves the far end.
                self.anchor = Some(anchor);
            }
        }
    }

    /// Checks every message in the current list, as filtered and searched.
    pub fn check_all(&mut self, query: &str) {
        self.checked = self
            .thread_rows(query)
            .iter()
            .map(|row| row.mail.id.clone())
            .collect();
    }

    /// Starts dragging the card for `id`: the checked messages if it is one
    /// of several checked, otherwise only that message.
    pub fn start_drag(&mut self, id: &MailId) {
        self.dragging = if self.is_checked(id) && self.has_multiple_checked() {
            self.checked().iter().map(|mail| mail.id.clone()).collect()
        } else {
            vec![id.clone()]
        };
    }

    /// Ends a drag, returning the messages that were dragged.
    pub fn end_drag(&mut self) -> Vec<MailId> {
        std::mem::take(&mut self.dragging)
    }

    /// Whether messages dragged from the open folder may be dropped on
    /// `place`: Inbox, Archive, Spam, Trash or a custom folder of the same
    /// account, other than the open folder. Not Drafts, Sent or Starred.
    pub fn accepts_drop(&self, place: Place) -> bool {
        let movable = matches!(
            place.folder,
            Folder::Inbox | Folder::Archive | Folder::Junk | Folder::Trash | Folder::Custom(_)
        );
        movable && self.account() == Some(place.account) && self.folder() != place.folder
    }

    /// Clears the checked messages. Returns whether any were checked.
    pub fn clear_checked(&mut self) -> bool {
        self.anchor = None;
        !std::mem::take(&mut self.checked).is_empty()
    }
}
