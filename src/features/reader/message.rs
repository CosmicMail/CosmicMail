// SPDX-License-Identifier: GPL-3.0-only

use super::Attachment;
use crate::features::mailbox::Contact;
use cosmic_ext_mail::PreparedEmail;
use mail_parser::MessageParser;
use std::sync::Arc;

#[derive(Clone, Debug, Default)]
pub struct ComposeDetails {
    pub reply_address: Option<String>,
    pub message_id: Option<String>,
    pub text: String,
    /// Every address the message was delivered to (To, Cc, Delivered-To and
    /// X-Original-To), used to reply from the alias it was sent to.
    pub addressed_to: Vec<String>,
}

impl ComposeDetails {
    pub fn parse(bytes: &[u8]) -> Self {
        Self::from_message(MessageParser::new().parse(bytes).as_ref())
    }

    fn from_message(message: Option<&mail_parser::Message<'_>>) -> Self {
        Self {
            reply_address: message
                .and_then(|message| message.reply_to())
                .and_then(|addresses| addresses.first())
                .and_then(|mailbox| mailbox.address())
                .map(str::to_owned),
            message_id: message
                .and_then(|message| message.message_id())
                .map(str::to_owned),
            text: message
                .and_then(|message| message.body_text(0))
                .map_or_else(String::new, std::borrow::Cow::into_owned),
            addressed_to: message.map_or_else(Vec::new, addressed_to),
        }
    }
}

fn addressed_to(message: &mail_parser::Message<'_>) -> Vec<String> {
    let listed = [message.to(), message.cc()]
        .into_iter()
        .flatten()
        .flat_map(|list| list.mailboxes())
        .filter_map(|mailbox| mailbox.address())
        .map(str::to_owned);
    let headers = message.headers();
    let delivered = ["Delivered-To", "X-Original-To"]
        .into_iter()
        .filter_map(|name| headers.value(name))
        .filter_map(|value| {
            value
                .as_address()
                .and_then(|list| list.first())
                .and_then(|mailbox| mailbox.address())
                .or_else(|| value.as_text())
        })
        .map(|value| value.trim().trim_matches(['<', '>']).to_owned());
    listed
        .chain(delivered)
        .filter(|address| !address.is_empty())
        .collect()
}

#[derive(Debug, Clone)]
pub struct PreparedMessage {
    pub(super) details: ComposeDetails,
    pub(super) recipients: Vec<Contact>,
    pub(super) attachments: Vec<Attachment>,
    pub(super) attachment_source: Option<Arc<[u8]>>,
    pub(super) body: Result<PreparedEmail, String>,
}

impl PreparedMessage {
    pub(super) fn parse(source: Arc<[u8]>) -> Self {
        let message = MessageParser::new().parse(&source);
        let details = ComposeDetails::from_message(message.as_ref());
        let recipients = message
            .as_ref()
            .and_then(|message| message.to())
            .map_or_else(Vec::new, Contact::from_list);
        let attachments = message.as_ref().map_or_else(Vec::new, Attachment::list);
        let body = message
            .as_ref()
            .ok_or_else(|| "Could not parse the MIME message".to_owned())
            .and_then(PreparedEmail::from_message);
        let attachment_source = (!attachments.is_empty()).then_some(source);
        Self {
            details,
            recipients,
            attachments,
            attachment_source,
            body,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addressed_to_collects_to_cc_and_delivery_headers() {
        let raw = b"From: a@example.com\r\nTo: Me <me@icloud.com>\r\nCc: alias@icloud.com\r\nDelivered-To: other@icloud.com\r\nSubject: hi\r\n\r\nbody";
        let details = ComposeDetails::parse(raw);
        assert_eq!(
            details.addressed_to,
            ["me@icloud.com", "alias@icloud.com", "other@icloud.com"]
        );
    }
}
