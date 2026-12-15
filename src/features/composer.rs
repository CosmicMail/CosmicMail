// SPDX-License-Identifier: GPL-3.0-only

mod delivery;
mod store;
mod view;

use crate::{
    features::{accounts::Account, mailbox::Mail},
    fl,
};
use chrono::Utc;
use cosmic::{
    Task,
    dialog::file_chooser,
    iced::{self, Subscription, widget::text_editor, window},
};
use lettre::message::Mailboxes;
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, path::PathBuf, time::Duration};
use uuid::Uuid;

use store::{ATTACHMENT_LIMIT, Store};

#[derive(Clone, Debug)]
pub enum Message {
    Open,
    /// Opens a new message sent from the given account, if it exists.
    OpenFrom(Option<Uuid>),
    OpenDraft(Uuid),
    Close,
    Autosave,
    /// Chooses the sending account, by its index in the account list. The
    /// message is then sent from the account's own address.
    SetAccount(usize),
    /// Chooses the From address of the sending account, by its index in
    /// [`Composer::addresses`]: the account's own address, then its aliases.
    SetFrom(usize),
    ToggleRecipients,
    AddressChanged(usize, String),
    AddAddress(usize),
    RemoveAddress(usize, usize),
    SubjectChanged(String),
    BodyChanged(text_editor::Action),
    Attach,
    Drop(Vec<PathBuf>),
    Attached(Uuid, Result<Vec<Attachment>, AttachError>),
    RemoveAttachment(Uuid),
    ConfirmDiscard(bool),
    Discard,
    Send,
    Retry,
    Sent(Uuid, Result<(), delivery::Error>),
}

#[derive(Clone, Copy, Debug)]
pub enum AttachError {
    TooLarge,
    Failed,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Attachment {
    id: Uuid,
    name: String,
    size: u64,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
enum Delivery {
    #[default]
    Ready,
    Pending,
    Uncertain,
    Sent,
}

/// An address mail can be sent from: an account's own address, or one of
/// the extra send-as addresses configured for it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Identity {
    pub account: Uuid,
    pub address: String,
    /// The account's own address, shown next to an alias.
    pub via: Option<String>,
}

/// An account's own address followed by its send-as addresses, without
/// duplicates.
pub fn addresses(account: &Account, send_as: &BTreeMap<Uuid, Vec<String>>) -> Vec<String> {
    identities(std::slice::from_ref(account), send_as)
        .into_iter()
        .map(|identity| identity.address)
        .collect()
}

/// Lists each account's own address followed by its send-as addresses.
pub fn identities(accounts: &[Account], send_as: &BTreeMap<Uuid, Vec<String>>) -> Vec<Identity> {
    let mut identities = Vec::new();
    for account in accounts {
        identities.push(Identity {
            account: account.id,
            address: account.email.clone(),
            via: None,
        });
        for alias in send_as.get(&account.id).into_iter().flatten() {
            let duplicate = identities.iter().any(|identity| {
                identity.account == account.id && identity.address.eq_ignore_ascii_case(alias)
            });
            if !duplicate {
                identities.push(Identity {
                    account: account.id,
                    address: alias.clone(),
                    via: Some(account.email.clone()),
                });
            }
        }
    }
    identities
}

#[derive(Clone, Deserialize, Serialize)]
struct Draft {
    id: Uuid,
    account: Option<Uuid>,
    /// The send-as address, or `None` for the account's own address.
    #[serde(default)]
    from: Option<String>,
    recipients: [Vec<String>; 3],
    inputs: [String; 3],
    subject: String,
    body: String,
    attachments: Vec<Attachment>,
    reply_to: Option<String>,
    delivery: Delivery,
    modified: i64,
}

impl Draft {
    fn new(account: Option<Uuid>) -> Self {
        Self {
            id: Uuid::new_v4(),
            account,
            from: None,
            recipients: Default::default(),
            inputs: Default::default(),
            subject: String::new(),
            body: String::new(),
            attachments: Vec::new(),
            reply_to: None,
            delivery: Delivery::Ready,
            modified: Utc::now().timestamp(),
        }
    }

    fn is_empty(&self) -> bool {
        self.subject.is_empty()
            && self.body.trim().is_empty()
            && self.attachments.is_empty()
            && self.inputs.iter().all(String::is_empty)
            && self.recipients.iter().all(Vec::is_empty)
    }
}

struct Session {
    draft: Draft,
    body: text_editor::Content<cosmic::Renderer>,
    extra_recipients: bool,
    invalid_address: Option<usize>,
    status: Option<String>,
    importing: bool,
    sending: bool,
    retrying: bool,
    confirm_discard: bool,
    dirty: bool,
}

impl Session {
    fn new(mut draft: Draft) -> Self {
        if draft.delivery == Delivery::Pending {
            draft.delivery = Delivery::Uncertain;
        }
        Self {
            dirty: !draft.is_empty(),
            body: text_editor::Content::with_text(&draft.body),
            extra_recipients: (1..3)
                .any(|i| !draft.recipients[i].is_empty() || !draft.inputs[i].is_empty()),
            draft,
            invalid_address: None,
            status: None,
            importing: false,
            sending: false,
            retrying: false,
            confirm_discard: false,
        }
    }

    fn busy(&self) -> bool {
        self.importing || self.sending
    }

    fn editable(&self) -> bool {
        !self.busy() && self.draft.delivery != Delivery::Sent && !self.confirm_discard
    }

    fn commit_addresses(&mut self, field: usize) -> bool {
        let Some(input) = self.draft.inputs.get_mut(field) else {
            return false;
        };
        let input_text = input.trim();
        if input_text.is_empty() {
            return true;
        }
        let Ok(addresses) = input_text.parse::<Mailboxes>() else {
            self.invalid_address = Some(field);
            return false;
        };
        for address in addresses.iter() {
            let address = address.to_string();
            if !self.draft.recipients[field].contains(&address) {
                self.draft.recipients[field].push(address);
            }
        }
        input.clear();
        self.invalid_address = None;
        self.dirty = true;
        true
    }
}

pub struct Composer {
    store: Option<Store>,
    send_as: BTreeMap<Uuid, Vec<String>>,
    drafts: Vec<Draft>,
    storage_error: bool,
    active: Option<Session>,
}

impl Default for Composer {
    fn default() -> Self {
        let store = Store::open().ok();
        let loaded = store.as_ref().and_then(|store| store.load().ok());
        let (drafts, storage_error) = loaded.unwrap_or((Vec::new(), true));
        Self {
            store,
            send_as: BTreeMap::new(),
            drafts: drafts
                .into_iter()
                .filter(|draft| draft.delivery != Delivery::Sent)
                .collect(),
            storage_error,
            active: None,
        }
    }
}

impl Composer {
    pub fn set_send_as(&mut self, send_as: BTreeMap<Uuid, Vec<String>>) {
        self.send_as = send_as;
    }


    /// The send-as address of `account` that a message was delivered to, so
    /// a reply or forward goes out from the same alias.
    fn alias_for(&self, account: Uuid, addressed_to: &[String]) -> Option<String> {
        self.send_as
            .get(&account)?
            .iter()
            .find(|alias| addressed_to.iter().any(|to| to.eq_ignore_ascii_case(alias)))
            .cloned()
    }

    pub fn is_sending(&self) -> bool {
        self.active.as_ref().is_some_and(|session| session.sending)
    }

    pub fn is_open(&self) -> bool {
        self.active.is_some()
    }

    pub fn subscription(&self, main_window: Option<window::Id>) -> Subscription<Message> {
        if !self.is_open() {
            return Subscription::none();
        }
        Subscription::batch([
            iced::time::every(Duration::from_secs(2)).map(|_| Message::Autosave),
            window::events()
                .with(main_window)
                .filter_map(|(main, (id, event))| match event {
                    window::Event::FileDropped(paths) if main == Some(id) => {
                        Some(Message::Drop(paths))
                    }
                    _ => None,
                }),
        ])
    }

    /// Starts a draft from a `mailto:` link (RFC 6068). When the link was in
    /// a message sent to one of the account's send-as addresses, the draft
    /// is sent from that address.
    pub fn compose_mailto(
        &mut self,
        url: &str,
        account: Option<Uuid>,
        addressed_to: &[String],
    ) -> Task<Message> {
        let Some(mailto) = Mailto::parse(url) else {
            return Task::none();
        };
        let mut draft = Draft::new(account);
        draft.from = account.and_then(|account| self.alias_for(account, addressed_to));
        draft.inputs = mailto.recipients.map(|addresses| addresses.join(", "));
        draft.subject = mailto.subject;
        draft.body = mailto.body;
        self.open(draft)
    }

    pub fn compose_to(&mut self, address: String, account: Option<Uuid>) -> Task<Message> {
        let mut draft = Draft::new(account);
        draft.inputs[0] = address;
        self.open(draft)
    }

    pub fn reply(
        &mut self,
        mail: &Mail,
        address: &str,
        reply_to: Option<&str>,
        text: &str,
        addressed_to: &[String],
    ) -> Task<Message> {
        let mut draft = Draft::new(Some(mail.id.account));
        draft.from = self.alias_for(mail.id.account, addressed_to);
        draft.inputs[0] = address.to_owned();
        draft.subject = if mail
            .subject
            .get(..3)
            .is_some_and(|prefix| prefix.eq_ignore_ascii_case("re:"))
        {
            mail.subject.clone()
        } else {
            format!("Re: {}", mail.subject)
        };
        draft.reply_to = reply_to
            .map(|id| id.trim_matches(['<', '>']))
            .filter(|id| !id.is_empty() && !id.contains(['\r', '\n', '<', '>']))
            .map(|id| format!("<{id}>"));
        if !text.is_empty() {
            let quoted = text
                .lines()
                .map(|line| format!("> {line}"))
                .collect::<Vec<_>>()
                .join("\n");
            draft.body = format!(
                "\n\n{}\n{quoted}",
                fl!("reply-attribution", sender = mail.sender.as_str())
            );
        }
        self.open(draft)
    }

    pub fn forward(&mut self, mail: &Mail, text: &str, addressed_to: &[String]) -> Task<Message> {
        let mut draft = Draft::new(Some(mail.id.account));
        draft.from = self.alias_for(mail.id.account, addressed_to);
        draft.subject = fl!("forward-subject", subject = mail.subject.as_str());
        draft.body = fl!(
            "forwarded-message",
            sender = mail.sender.as_str(),
            subject = mail.subject.as_str(),
            date = mail.time.as_str(),
            body = text,
        );
        self.open(draft)
    }

    fn open(&mut self, draft: Draft) -> Task<Message> {
        if self
            .active
            .as_ref()
            .is_some_and(|session| session.busy() || session.draft.id == draft.id)
            || !self.persist()
        {
            return Task::none();
        }
        self.active = Some(Session::new(draft));
        Task::none()
    }

    pub fn persist(&mut self) -> bool {
        let Some(session) = &mut self.active else {
            return true;
        };
        if !session.dirty {
            return true;
        }
        session.draft.body = session.body.text();
        if session.draft.is_empty() && !self.drafts.iter().any(|draft| draft.id == session.draft.id)
        {
            session.dirty = false;
            return true;
        }
        session.draft.modified = Utc::now().timestamp();
        if self
            .store
            .as_ref()
            .is_none_or(|store| store.save(&session.draft).is_err())
        {
            session.status = Some(fl!("draft-storage-error"));
            return false;
        }
        session.dirty = false;
        self.drafts.retain(|draft| draft.id != session.draft.id);
        if session.draft.delivery != Delivery::Sent {
            self.drafts.insert(0, session.draft.clone());
        }
        true
    }

    pub fn prepare_to_exit(&mut self) -> bool {
        !self.active.as_ref().is_some_and(Session::busy) && self.persist()
    }

    fn close(&mut self) -> Task<Message> {
        if let Some(session) = self.active.take()
            && session.draft.delivery == Delivery::Sent
            && let Some(store) = &self.store
        {
            let _ = store.remove(session.draft.id);
        }
        Task::none()
    }

    pub fn update(&mut self, message: Message, accounts: &[Account]) -> Task<Message> {
        match message {
            Message::Open => {
                return self.open(Draft::new(accounts.first().map(|account| account.id)));
            }
            Message::OpenFrom(account) => {
                let account = account
                    .filter(|id| accounts.iter().any(|known| known.id == *id))
                    .or_else(|| accounts.first().map(|known| known.id));
                return self.open(Draft::new(account));
            }
            Message::OpenDraft(id) => {
                if let Some(draft) = self.drafts.iter().find(|draft| draft.id == id).cloned() {
                    return self.open(draft);
                }
            }
            Message::Autosave => {
                self.persist();
            }
            Message::Close => {
                if !self.active.as_ref().is_some_and(Session::busy) && self.persist() {
                    return self.close();
                }
            }
            Message::Drop(paths) => return self.attach(Some(paths)),
            Message::Attach => return self.attach(None),
            Message::Sent(id, result) => return self.sent(id, result),
            Message::Send | Message::Retry => {
                return self.send(accounts, matches!(message, Message::Retry));
            }
            message => {
                let Some(session) = &mut self.active else {
                    return Task::none();
                };
                if let Message::Attached(id, result) = message {
                    if session.draft.id == id {
                        session.importing = false;
                        match result {
                            Ok(files) => {
                                session.draft.attachments.extend(files);
                                session.dirty = true;
                                self.persist();
                            }
                            Err(AttachError::TooLarge) => {
                                session.status = Some(fl!("attachment-too-large"))
                            }
                            Err(AttachError::Failed) => {
                                session.status = Some(fl!("attachment-failed"))
                            }
                        }
                    }
                    return Task::none();
                }
                if session.busy() {
                    return Task::none();
                }
                match message {
                    Message::ConfirmDiscard(confirm) => session.confirm_discard = confirm,
                    Message::Discard if session.confirm_discard => {
                        let id = session.draft.id;
                        if self
                            .store
                            .as_ref()
                            .is_some_and(|store| store.remove(id).is_err())
                        {
                            session.status = Some(fl!("draft-storage-error"));
                        } else {
                            self.drafts.retain(|draft| draft.id != id);
                            return self.close();
                        }
                    }
                    _ if !session.editable() => (),
                    Message::SetAccount(index) => {
                        if let Some(account) = accounts.get(index)
                            && session.draft.account != Some(account.id)
                        {
                            session.draft.account = Some(account.id);
                            session.draft.from = None;
                            session.dirty = true;
                        }
                    }
                    Message::SetFrom(index) => {
                        let addresses = session
                            .draft
                            .account
                            .and_then(|id| accounts.iter().find(|account| account.id == id))
                            .map(|account| addresses(account, &self.send_as))
                            .unwrap_or_default();
                        if let Some(address) = addresses.get(index) {
                            // Index 0 is the account's own address.
                            session.draft.from = (index > 0).then(|| address.clone());
                            session.dirty = true;
                        }
                    }
                    Message::ToggleRecipients => {
                        session.extra_recipients = !session.extra_recipients
                    }
                    Message::AddressChanged(field, text) => {
                        if let Some(input) = session.draft.inputs.get_mut(field) {
                            *input = text;
                            session.invalid_address = None;
                            session.dirty = true;
                        }
                    }
                    Message::AddAddress(field) => {
                        session.commit_addresses(field);
                    }
                    Message::RemoveAddress(field, index) => {
                        if let Some(addresses) = session.draft.recipients.get_mut(field)
                            && index < addresses.len()
                        {
                            addresses.remove(index);
                            session.dirty = true;
                        }
                    }
                    Message::SubjectChanged(subject) => {
                        session.draft.subject = subject;
                        session.dirty = true;
                    }
                    Message::BodyChanged(action) => {
                        session.dirty |= action.is_edit();
                        session.body.perform(action);
                    }
                    Message::RemoveAttachment(id) => {
                        session.draft.attachments.retain(|file| file.id != id);
                        session.dirty = true;
                        let draft_id = session.draft.id;
                        if self.persist()
                            && let Some(store) = &self.store
                        {
                            let _ = store.remove_attachment(draft_id, id);
                        }
                    }
                    _ => (),
                }
            }
        }
        Task::none()
    }

    fn attach(&mut self, paths: Option<Vec<PathBuf>>) -> Task<Message> {
        let Some(session) = self.active.as_mut().filter(|session| session.editable()) else {
            return Task::none();
        };
        let Some(store) = self.store.clone() else {
            session.status = Some(fl!("draft-storage-error"));
            return Task::none();
        };
        let id = session.draft.id;
        let budget = ATTACHMENT_LIMIT
            .saturating_sub(session.draft.attachments.iter().map(|file| file.size).sum());
        session.importing = true;
        session.status = None;
        Task::perform(
            async move {
                let paths = match paths {
                    Some(paths) => paths,
                    None => match file_chooser::open::Dialog::new()
                        .title(fl!("attach-files"))
                        .open_files()
                        .await
                    {
                        Ok(response) => response
                            .urls()
                            .iter()
                            .map(|url| url.to_file_path().map_err(|_| AttachError::Failed))
                            .collect::<Result<Vec<_>, _>>()?,
                        Err(file_chooser::Error::Cancelled) => return Ok(Vec::new()),
                        Err(_) => return Err(AttachError::Failed),
                    },
                };
                tokio::task::spawn_blocking(move || store.import(id, paths, budget))
                    .await
                    .map_err(|_| AttachError::Failed)?
                    .map_err(|error| {
                        if error.kind() == std::io::ErrorKind::FileTooLarge {
                            AttachError::TooLarge
                        } else {
                            AttachError::Failed
                        }
                    })
            },
            move |result| Message::Attached(id, result),
        )
    }

    fn send(&mut self, accounts: &[Account], retry: bool) -> Task<Message> {
        let Some(session) = self.active.as_mut().filter(|session| session.editable()) else {
            return Task::none();
        };
        if (session.draft.delivery == Delivery::Uncertain) != retry {
            return Task::none();
        }
        session.status = None;
        if !(0..3).all(|field| session.commit_addresses(field)) {
            session.extra_recipients |= session.invalid_address.is_some_and(|field| field != 0);
            return Task::none();
        }
        if session.draft.recipients.iter().all(Vec::is_empty) {
            session.status = Some(fl!("compose-add-recipient"));
            return Task::none();
        }
        let Some(account) = accounts
            .iter()
            .find(|account| Some(account.id) == session.draft.account)
            .cloned()
        else {
            session.status = Some(fl!("compose-select-account"));
            return Task::none();
        };
        // A send-as address removed in Settings must not silently fall back
        // to another address.
        if let Some(from) = &session.draft.from
            && !identities(std::slice::from_ref(&account), &self.send_as)
                .iter()
                .any(|identity| identity.address.eq_ignore_ascii_case(from))
        {
            session.status = Some(fl!("compose-select-account"));
            return Task::none();
        }
        let Some(store) = self.store.clone() else {
            session.status = Some(fl!("draft-storage-error"));
            return Task::none();
        };
        let previous = session.draft.delivery;
        session.draft.delivery = Delivery::Pending;
        session.dirty = true;
        if !self.persist() {
            if let Some(session) = &mut self.active {
                session.draft.delivery = previous;
            }
            return Task::none();
        }
        let session = self.active.as_mut().expect("open composer");
        session.sending = true;
        session.retrying = retry;
        let draft = session.draft.clone();
        let id = draft.id;
        Task::perform(delivery::send(store, draft, account), move |result| {
            Message::Sent(id, result)
        })
    }

    fn sent(&mut self, id: Uuid, result: Result<(), delivery::Error>) -> Task<Message> {
        let Some(session) = self
            .active
            .as_mut()
            .filter(|session| session.draft.id == id)
        else {
            return Task::none();
        };
        session.sending = false;
        session.draft.delivery = match result {
            Ok(()) => Delivery::Sent,
            Err(delivery::Error::Uncertain) => Delivery::Uncertain,
            Err(_) if session.retrying => Delivery::Uncertain,
            Err(_) => Delivery::Ready,
        };
        session.status = match result {
            Ok(()) => Some(fl!("message-sent")),
            Err(delivery::Error::Account(error)) => Some(error.text()),
            Err(delivery::Error::Attachment) => Some(fl!("attachment-failed")),
            Err(delivery::Error::Message) => Some(fl!("compose-message-error")),
            Err(delivery::Error::Rejected) => Some(fl!("smtp-rejected")),
            Err(delivery::Error::Uncertain) => None,
        };
        session.dirty = true;
        let saved = self.persist();
        if result.is_ok() {
            if saved {
                return self.close();
            }
            if let Some(session) = &mut self.active {
                session.status = Some(fl!("sent-draft-storage-error"));
            }
        }
        Task::none()
    }
}

/// The fields of a `mailto:` link.
#[derive(Debug, Default, PartialEq)]
struct Mailto {
    /// To, Cc and Bcc, in the composer's field order.
    recipients: [Vec<String>; 3],
    subject: String,
    body: String,
}

impl Mailto {
    fn parse(url: &str) -> Option<Self> {
        let (scheme, rest) = url.split_once(':')?;
        if !scheme.eq_ignore_ascii_case("mailto") {
            return None;
        }
        // Percent-decode only: in mailto links `+` is a literal character,
        // as in `name+tag@example.com`, not an encoded space.
        let decode = |text: &str| urlencoding::decode(text).ok().map(std::borrow::Cow::into_owned);
        let addresses = |text: &str| -> Vec<String> {
            decode(text)
                .unwrap_or_default()
                .split(',')
                .map(str::trim)
                .filter(|address| !address.is_empty())
                .map(str::to_owned)
                .collect()
        };
        let (path, query) = rest.split_once('?').unwrap_or((rest, ""));
        let mut mailto = Self::default();
        mailto.recipients[0] = addresses(path);
        for pair in query.split('&') {
            let (name, value) = pair.split_once('=').unwrap_or((pair, ""));
            match name.to_ascii_lowercase().as_str() {
                "to" => mailto.recipients[0].extend(addresses(value)),
                "cc" => mailto.recipients[1].extend(addresses(value)),
                "bcc" => mailto.recipients[2].extend(addresses(value)),
                "subject" => {
                    mailto.subject = decode(value)
                        .unwrap_or_default()
                        .replace(['\r', '\n'], " ");
                }
                "body" => {
                    mailto.body = decode(value)
                        .unwrap_or_default()
                        .replace("\r\n", "\n")
                        .replace('\r', "\n");
                }
                _ => {}
            }
        }
        Some(mailto)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mailto_links_fill_recipients_subject_and_body() {
        let mailto = Mailto::parse(
            "mailto:a@example.com,b+tag@example.com?CC=c%40example.com&bcc=d@example.com\
             &subject=Hello%20there%0D%0Ainjected&body=Line%201%0D%0ALine+2&x-other=1",
        )
        .unwrap();
        assert_eq!(
            mailto,
            Mailto {
                recipients: [
                    vec!["a@example.com".into(), "b+tag@example.com".into()],
                    vec!["c@example.com".into()],
                    vec!["d@example.com".into()],
                ],
                subject: "Hello there  injected".into(),
                body: "Line 1\nLine+2".into(),
            }
        );
    }

    #[test]
    fn mailto_links_without_an_address_or_from_other_schemes() {
        let mailto = Mailto::parse("MAILTO:?to=a@example.com").unwrap();
        assert_eq!(mailto.recipients[0], vec!["a@example.com".to_owned()]);
        assert_eq!(Mailto::parse("https://example.com"), None);
    }

    fn account(email: &str) -> Account {
        Account {
            id: Uuid::new_v4(),
            email: email.into(),
            username: email.into(),
            imap_host: String::new(),
            imap_port: 993,
            online: true,
            microsoft_graph: false,
        }
    }

    #[test]
    fn identities_list_each_account_then_its_aliases_without_duplicates() {
        let icloud = account("me@icloud.com");
        let work = account("me@work.example");
        let send_as = BTreeMap::from([(
            icloud.id,
            vec!["alias@icloud.com".into(), "ME@icloud.com".into()],
        )]);
        let list = identities(&[icloud.clone(), work.clone()], &send_as);
        let addresses: Vec<_> = list.iter().map(|i| i.address.as_str()).collect();
        assert_eq!(
            addresses,
            ["me@icloud.com", "alias@icloud.com", "me@work.example"]
        );
        assert_eq!(list[1].account, icloud.id);
        assert_eq!(list[1].via.as_deref(), Some("me@icloud.com"));
        assert!(list[2].via.is_none());
    }

    #[test]
    fn replies_use_the_alias_the_message_was_sent_to() {
        let id = Uuid::new_v4();
        let mut composer = Composer {
            store: None,
            send_as: BTreeMap::from([(id, vec!["alias@icloud.com".into()])]),
            drafts: Vec::new(),
            storage_error: false,
            active: None,
        };
        assert_eq!(
            composer.alias_for(id, &["someone@else.com".into(), "Alias@iCloud.com".into()]),
            Some("alias@icloud.com".into())
        );
        assert_eq!(composer.alias_for(id, &["me@icloud.com".into()]), None);
        composer.send_as.clear();
        assert_eq!(composer.alias_for(id, &["alias@icloud.com".into()]), None);
    }

    #[test]
    fn drafts_saved_before_send_as_still_load() {
        let json = serde_json::json!({
            "id": Uuid::new_v4(), "account": null,
            "recipients": [[], [], []], "inputs": ["", "", ""],
            "subject": "", "body": "", "attachments": [], "reply_to": null,
            "delivery": "Ready", "modified": 0
        });
        let draft: Draft = serde_json::from_value(json).unwrap();
        assert!(draft.from.is_none());
    }
}
