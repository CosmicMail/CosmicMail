// SPDX-License-Identifier: GPL-3.0-only

mod actions;
mod cache;
pub(crate) mod graph;
mod list;
mod model;
mod notifications;
pub mod remote;
mod selection;
mod threads;

pub use actions::Change;
pub use list::{ComposeAction, RowAction};
pub use model::{Contact, CustomFolder, Folder, Mail, MailId, Removal, dedupe_by_message_id};
pub(crate) use remote::custom_folders;
pub use selection::{DRAG_MIME, DragMessages, Extend};

use cosmic::iced::{
    futures::{StreamExt, stream},
    widget::scrollable,
};
use cosmic::widget::{self, nav_bar};
use std::{
    cell::RefCell,
    collections::{HashMap, HashSet},
};
use threads::{Filter, ThreadRow, Threads};

const MESSAGES_PER_PAGE: usize = 50;
pub const CONTENT_GUTTER: u16 = 8;

#[derive(Clone, Debug)]
pub enum Message {
    Select(MailId),
    /// A card started being dragged.
    DragStart(MailId),
    /// A drag ended without a drop on a folder.
    DragCancel,
    ToggleThread(MailId),
    RowAction(MailId, RowAction),
    MenuSurface(cosmic::surface::Action<Message>),
    Step(isize),
    TurnPage(isize),
    OpenSelected,
    Scrolled(f32),
    ResumeDraft(uuid::Uuid),
    Refresh,
    Sort(SortOrder),
    ToggleUnreadOnly,
    AddAccount,
    Cached(u64, Option<remote::FolderContents>),
    Loaded(u64, remote::FolderContents),
    Download(u64, Option<remote::DownloadEvent>),
    Changed(Folder, MailId, Change, Result<(), remote::Error>),
}

/// A folder of one account: what a sidebar entry opens.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Place {
    pub account: uuid::Uuid,
    pub folder: Folder,
}

/// A row of the sidebar, in display order.
pub enum SidebarRow {
    /// An account's address, heading its folders.
    Account { id: uuid::Uuid, email: String },
    /// A folder; `id` is its entry in the navigation model.
    Folder {
        id: nav_bar::Id,
        label: String,
        icon: &'static str,
        indent: u16,
        active: bool,
        /// Unread messages in the folder, if the sidebar shows its count.
        unread: u32,
        place: Place,
        /// Whether the folder may be deleted from its menu.
        removal: Removal,
    },
}

enum Row {
    Account(uuid::Uuid, String),
    Folder(nav_bar::Id),
}

pub struct Mailbox {
    /// One entry per folder of every account. The sidebar is drawn from
    /// `rows`; the model gives each folder an ID the app shell can select.
    nav: nav_bar::Model,
    rows: Vec<Row>,
    accounts: Vec<(uuid::Uuid, String)>,
    custom_folders: Vec<CustomFolder>,
    place: Option<Place>,
    sort_order: SortOrder,
    selected: Option<usize>,
    list_id: widget::Id,
    row_ids: [widget::Id; MESSAGES_PER_PAGE],
    page: usize,
    list_offset: f32,
    request: u64,
    syncing: bool,
    sync_task: Option<cosmic::iced::task::Handle>,
    downloads: Downloads,
    headers: Downloads,
    status: Status,
    contents: remote::FolderContents,
    threads: RefCell<Option<Threads>>,
    expanded_threads: HashSet<MailId>,
    pending_changes: Vec<actions::PendingChange>,
    /// The server's count of unread messages, per folder that shows one.
    unread: HashMap<Place, u32>,
    /// The list shows only unread messages.
    unread_only: bool,
    /// Messages checked for a bulk action, in the order they were checked.
    checked: Vec<MailId>,
    /// Where a Shift+click range starts.
    anchor: Option<MailId>,
    /// Messages being dragged onto a folder.
    dragging: Vec<MailId>,
}

struct Page {
    index: usize,
    count: usize,
    drafts: std::ops::Range<usize>,
    messages: std::ops::Range<usize>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SortOrder {
    #[default]
    NewestFirst,
    OldestFirst,
}

impl SortOrder {
    const ALL: [Self; 2] = [Self::NewestFirst, Self::OldestFirst];

    fn label(self) -> String {
        match self {
            Self::NewestFirst => crate::fl!("mail-sort-newest-first"),
            Self::OldestFirst => crate::fl!("mail-sort-oldest-first"),
        }
    }
}

#[derive(Default)]
struct Downloads {
    active: usize,
    saved: usize,
    total: usize,
}

enum Status {
    NoAccounts,
    Loading,
    Loaded,
    SettingsError(crate::features::accounts::Error),
}

pub enum FetchActivity {
    Checking,
    Downloading { saved: usize, total: usize },
    FetchingHeaders { fetched: usize, total: usize },
}

pub enum Activity {
    Changing,
    NoAccounts,
    SettingsError,
    SyncFailed,
    Idle,
}

impl Mailbox {
    pub fn new() -> Self {
        Self {
            nav: nav_bar::Model::default(),
            rows: Vec::new(),
            accounts: Vec::new(),
            custom_folders: Vec::new(),
            place: None,
            sort_order: SortOrder::default(),
            selected: None,
            list_id: widget::Id::unique(),
            row_ids: std::array::from_fn(|_| widget::Id::unique()),
            page: 0,
            list_offset: 0.0,
            request: 0,
            syncing: false,
            sync_task: None,
            downloads: Downloads::default(),
            headers: Downloads::default(),
            status: Status::NoAccounts,
            contents: remote::FolderContents::default(),
            threads: RefCell::new(None),
            expanded_threads: HashSet::new(),
            pending_changes: Vec::new(),
            unread: HashMap::new(),
            unread_only: false,
            checked: Vec::new(),
            anchor: None,
            dragging: Vec::new(),
        }
    }

    pub fn fetch_activity(&self) -> Option<FetchActivity> {
        if self.headers.active > 0 {
            return Some(FetchActivity::FetchingHeaders {
                fetched: self.headers.saved,
                total: self.headers.total,
            });
        }
        if self.downloads.active > 0 && self.downloads.total > 0 {
            return Some(FetchActivity::Downloading {
                saved: self.downloads.saved,
                total: self.downloads.total,
            });
        }
        self.syncing.then_some(FetchActivity::Checking)
    }

    pub fn activity(&self) -> Activity {
        if !self.pending_changes.is_empty() {
            return Activity::Changing;
        }
        match self.status {
            Status::NoAccounts => Activity::NoAccounts,
            Status::SettingsError(_) => Activity::SettingsError,
            Status::Loaded if !self.contents.failures.is_empty() => Activity::SyncFailed,
            Status::Loading | Status::Loaded => Activity::Idle,
        }
    }

    pub fn reload(
        &mut self,
        accounts: &crate::features::accounts::Accounts,
    ) -> cosmic::Task<Message> {
        self.selected = None;
        self.page = 0;
        self.contents = remote::FolderContents::default();
        self.invalidate_threads();
        self.start_sync(accounts, true, true)
    }

    fn refresh_after_change(
        &mut self,
        accounts: &crate::features::accounts::Accounts,
    ) -> cosmic::Task<Message> {
        self.start_sync(accounts, false, true)
    }

    pub fn refresh(
        &mut self,
        accounts: &crate::features::accounts::Accounts,
    ) -> cosmic::Task<Message> {
        if self.syncing {
            return cosmic::Task::none();
        }
        self.start_sync(accounts, false, true)
    }

    pub fn poll_inbox(
        &mut self,
        accounts: &crate::features::accounts::Accounts,
    ) -> cosmic::Task<Message> {
        if self.syncing {
            return cosmic::Task::none();
        }
        self.start_sync(accounts, false, false)
    }

    pub fn is_current_request(&self, request: u64) -> bool {
        request == self.request
    }

    pub fn cancel_sync(&mut self) {
        if let Some(task) = self.sync_task.take() {
            task.abort();
            self.request += 1;
            self.syncing = false;
            self.downloads = Downloads::default();
            self.headers = Downloads::default();
        }
    }

    fn start_sync(
        &mut self,
        accounts: &crate::features::accounts::Accounts,
        show_cached: bool,
        prefetch: bool,
    ) -> cosmic::Task<Message> {
        self.cancel_sync();
        self.request += 1;
        self.syncing = false;
        self.downloads = Downloads::default();
        self.headers = Downloads::default();
        let saved = match accounts.usable() {
            Ok([]) => {
                self.status = Status::NoAccounts;
                return cosmic::Task::none();
            }
            Ok(accounts) => {
                let account = self.place.map(|place| place.account);
                let saved: Vec<_> = accounts
                    .iter()
                    .filter(|saved| Some(saved.id) == account)
                    .cloned()
                    .collect();
                if saved.is_empty() {
                    self.status = Status::NoAccounts;
                    return cosmic::Task::none();
                }
                saved
            }
            Err(error) => {
                self.status = Status::SettingsError(error);
                return cosmic::Task::none();
            }
        };
        if show_cached {
            self.status = Status::Loading;
        }
        self.syncing = true;
        let request = self.request;
        let (send, receive) = tokio::sync::mpsc::unbounded_channel();
        let progress = stream::unfold(receive, |mut receive| async move {
            receive.recv().await.map(|event| (Some(event), receive))
        })
        .chain(stream::once(async { None }));
        let cached = if show_cached {
            cosmic::Task::perform(
                remote::cached(saved.clone(), self.folder()),
                move |contents| Message::Cached(request, contents),
            )
        } else {
            cosmic::Task::none()
        };
        let sync = cosmic::Task::batch([
            cosmic::Task::perform(
                remote::load(saved, self.folder(), send, prefetch, true),
                move |contents| Message::Loaded(request, contents),
            ),
            cosmic::Task::run(progress, move |event| Message::Download(request, event)),
        ]);
        let (task, handle) = cached.chain(sync).abortable();
        self.sync_task = Some(handle);
        task
    }

    pub fn update_download(&mut self, request: u64, event: Option<remote::DownloadEvent>) {
        if request != self.request {
            return;
        }
        match event {
            Some(remote::DownloadEvent::HeadersStarted(total)) => {
                self.headers.active += 1;
                self.headers.total += total;
            }
            Some(remote::DownloadEvent::HeadersFetched(count)) => self.headers.saved += count,
            Some(remote::DownloadEvent::HeadersReady(_)) => {
                unreachable!("header batches are applied separately")
            }
            Some(remote::DownloadEvent::HeadersFinished) => self.headers.active -= 1,
            Some(remote::DownloadEvent::Started(total)) => {
                self.downloads.active += 1;
                self.downloads.total += total;
            }
            Some(remote::DownloadEvent::Saved(saved)) => self.downloads.saved += saved,
            Some(remote::DownloadEvent::Finished) => self.downloads.active -= 1,
            None => {
                self.downloads = Downloads::default();
                self.headers = Downloads::default();
            }
        }
    }

    pub fn apply_header_batch(&mut self, request: u64, mut batch: Vec<Mail>) -> Option<bool> {
        if request != self.request || !self.syncing {
            return None;
        }
        let incoming = batch.first()?.id.clone();
        let selection = self.selected().map(|mail| mail.id.clone());
        if matches!(self.status, Status::Loading) {
            self.contents = remote::FolderContents::default();
        }

        for pending in self
            .pending_changes
            .iter()
            .filter(|pending| pending.folder == self.folder())
        {
            pending.apply(&mut batch);
        }
        let received: HashSet<_> = batch.iter().map(|mail| &mail.id).collect();
        self.contents.messages.retain(|mail| {
            (mail.id.account != incoming.account
                || (mail.id.folder == incoming.folder
                    && mail.id.uid_validity == incoming.uid_validity))
                && !received.contains(&mail.id)
        });
        self.contents.messages.extend(batch);
        self.contents.sort();
        self.selected = selection.as_ref().and_then(|id| self.message_index(id));
        self.invalidate_threads();
        self.status = Status::Loaded;
        Some(selection.is_some() && self.selected.is_none())
    }

    pub fn finish_load(
        &mut self,
        request: u64,
        contents: Option<remote::FolderContents>,
        synced: bool,
    ) -> Option<bool> {
        if request != self.request {
            return None;
        }
        self.syncing = !synced;
        let mut contents = contents?;
        for pending in self
            .pending_changes
            .iter()
            .filter(|pending| pending.folder == self.folder())
        {
            pending.apply(&mut contents.messages);
        }
        let selection = self.selected().map(|mail| &mail.id);
        let selected =
            selection.and_then(|id| contents.messages.iter().position(|mail| &mail.id == id));
        let selection_removed = selection.is_some() && selected.is_none();
        self.selected = selected;
        self.contents = contents;
        self.invalidate_threads();
        self.status = Status::Loaded;
        Some(selection_removed)
    }

    pub fn nav_model(&self) -> &nav_bar::Model {
        &self.nav
    }

    /// The sidebar's rows: each account's address, then its folders.
    pub fn sidebar(&self) -> Vec<SidebarRow> {
        self.rows
            .iter()
            .filter_map(|row| match row {
                Row::Account(id, email) => Some(SidebarRow::Account {
                    id: *id,
                    email: email.clone(),
                }),
                Row::Folder(id) => {
                    let place = self.nav.data::<Place>(*id)?;
                    Some(SidebarRow::Folder {
                        id: *id,
                        label: self.nav.text(*id).unwrap_or_default().to_owned(),
                        icon: place.folder.icon(),
                        indent: self.nav.indent(*id).unwrap_or(0),
                        active: self.place == Some(*place),
                        unread: self.unread.get(place).copied().unwrap_or(0),
                        place: *place,
                        removal: match place.folder {
                            Folder::Custom(id) => id.get().removal,
                            _ => Removal::Protected,
                        },
                    })
                }
            })
            .collect()
    }

    /// The sidebar entry of `folder` in the open account.
    pub fn folder_id(&self, folder: Folder) -> Option<nav_bar::Id> {
        let place = Place {
            account: self.place?.account,
            folder,
        };
        self.nav
            .iter()
            .find(|&id| self.nav.data::<Place>(id) == Some(&place))
    }

    pub fn select_folder(&mut self, id: nav_bar::Id) -> bool {
        let Some(&place) = self.nav.data::<Place>(id) else {
            return false;
        };
        if Some(place) == self.place {
            return false;
        }
        self.nav.activate(id);
        self.place = Some(place);
        self.clear_checked();
        true
    }

    /// Opens `account`'s Inbox, as when the open folder is deleted. Returns
    /// whether the open folder changed, in which case the caller should
    /// reload.
    pub fn open_inbox(&mut self, account: uuid::Uuid) -> bool {
        let inbox = Place {
            account,
            folder: Folder::Inbox,
        };
        let id = self
            .nav
            .iter()
            .find(|&id| self.nav.data::<Place>(id) == Some(&inbox));
        id.is_some_and(|id| self.select_folder(id))
    }

    /// Sets the accounts shown in the sidebar, in order. Returns whether the
    /// open folder changed, in which case the caller should reload.
    pub fn set_accounts(&mut self, accounts: &[crate::features::accounts::Account]) -> bool {
        let accounts: Vec<_> = accounts
            .iter()
            .map(|account| (account.id, account.email.clone()))
            .collect();
        if accounts == self.accounts {
            return false;
        }
        self.accounts = accounts;
        self.rebuild()
    }

    /// Sets the custom folders listed under each account. Returns whether
    /// the open folder changed, in which case the caller should reload.
    pub fn set_custom_folders(&mut self, folders: Vec<CustomFolder>) -> bool {
        self.custom_folders = folders;
        self.rebuild()
    }

    /// The folders of `account` whose unread count the sidebar shows.
    pub fn unread_folders(&self, account: uuid::Uuid) -> Vec<Folder> {
        self.nav
            .iter()
            .filter_map(|id| self.nav.data::<Place>(id))
            .filter(|place| place.account == account && place.folder.shows_unread())
            .map(|place| place.folder)
            .collect()
    }

    /// Stores fresh unread counts for the accounts in `counts`, replacing
    /// theirs and keeping the last known counts of the others.
    pub fn set_unread(&mut self, counts: Vec<(uuid::Uuid, Vec<(Folder, u32)>)>) {
        for (account, folders) in counts {
            self.unread.retain(|place, _| place.account != account);
            self.unread.extend(
                folders
                    .into_iter()
                    .map(|(folder, count)| (Place { account, folder }, count)),
            );
        }
        let accounts = &self.accounts;
        self.unread
            .retain(|place, _| accounts.iter().any(|(id, _)| *id == place.account));
    }

    /// Rebuilds the sidebar: per account, its address, the standard folders
    /// and its custom folders. Keeps the open folder when it still exists,
    /// and otherwise opens the first account's Inbox.
    fn rebuild(&mut self) -> bool {
        self.nav.clear();
        self.rows.clear();
        let mut open = None;
        for (account, email) in &self.accounts {
            self.rows.push(Row::Account(*account, email.clone()));
            let custom = self
                .custom_folders
                .iter()
                .filter(|folder| folder.account == *account)
                .map(|folder| {
                    let depth = folder.label.matches(" / ").count();
                    let leaf = folder.label.rsplit(" / ").next().unwrap_or(&folder.label);
                    (
                        Folder::Custom(folder.clone().intern()),
                        leaf.to_owned(),
                        depth,
                    )
                });
            let standard = Folder::SIDEBAR
                .into_iter()
                .map(|folder| (folder, folder.label(), 0));
            for (folder, label, depth) in standard.chain(custom) {
                let place = Place {
                    account: *account,
                    folder,
                };
                let id = self
                    .nav
                    .insert()
                    .text(label)
                    .icon(widget::icon::from_name(folder.icon()))
                    .indent(u16::try_from(depth).unwrap_or(u16::MAX))
                    .data(place)
                    .id();
                self.rows.push(Row::Folder(id));
                if Some(place) == self.place {
                    open = Some(id);
                }
            }
        }
        let previous = self.place;
        let open = open.or_else(|| {
            let account = self.accounts.first()?.0;
            self.nav.iter().find(|&id| {
                self.nav.data::<Place>(id)
                    == Some(&Place {
                        account,
                        folder: Folder::Inbox,
                    })
            })
        });
        self.place = open.and_then(|id| self.nav.data::<Place>(id).copied());
        if let Some(id) = open {
            self.nav.activate(id);
        }
        if self.place != previous {
            self.clear_checked();
        }
        self.place != previous
    }

    pub fn folder(&self) -> Folder {
        self.place.map_or(Folder::Inbox, |place| place.folder)
    }

    /// The account whose folder is open.
    pub fn account(&self) -> Option<uuid::Uuid> {
        self.place.map(|place| place.account)
    }

    pub fn selected(&self) -> Option<&Mail> {
        self.selected.and_then(|id| self.contents.messages.get(id))
    }

    pub fn message_index(&self, id: &MailId) -> Option<usize> {
        self.contents
            .messages
            .iter()
            .position(|mail| mail.id == *id)
    }

    pub fn message(&self, id: &MailId) -> Option<&Mail> {
        self.message_index(id)
            .and_then(|index| self.contents.messages.get(index))
    }

    pub fn set_selection(&mut self, selection: Option<usize>) -> bool {
        if self.selected == selection
            || selection.is_some_and(|id| id >= self.contents.messages.len())
        {
            return false;
        }
        self.selected = selection;
        true
    }

    pub fn selection_for(&self, query: &str, drafts: usize) -> Option<usize> {
        if self.selected.is_none()
            && self
                .pending_changes
                .iter()
                .any(|pending| pending.removes_selection(self.folder()))
        {
            return None;
        }
        let mut visible = self.visible_messages(query, drafts);
        let first = visible.next()?.0;
        self.selected
            .filter(|&id| id == first || visible.any(|(visible_id, _)| visible_id == id))
            .or(Some(first))
    }

    pub fn remember_scroll(&mut self, offset: f32) {
        self.list_offset = offset;
    }

    pub fn restore_list_position(&mut self, query: &str, drafts: usize) -> cosmic::Task<Message> {
        let scroll = self.scroll_to(self.list_offset);
        let focus = self
            .visible_messages(query, drafts)
            .position(|(index, _)| Some(index) == self.selected)
            .map_or_else(cosmic::Task::none, |position| {
                widget::button::focus(self.row_ids[position].clone())
            });
        cosmic::Task::batch([scroll, focus])
    }

    fn page(&self, query: &str, drafts: usize) -> Page {
        self.page_for(drafts, self.thread_rows(query).len())
    }

    fn page_for(&self, drafts: usize, messages: usize) -> Page {
        let drafts = if self.folder() == Folder::Drafts {
            drafts
        } else {
            0
        };
        let total = drafts + messages;
        let count = total.div_ceil(MESSAGES_PER_PAGE).max(1);
        let index = self.page.min(count - 1);
        let start = index * MESSAGES_PER_PAGE;
        let end = (start + MESSAGES_PER_PAGE).min(total);
        Page {
            index,
            count,
            drafts: start.min(drafts)..end.min(drafts),
            messages: start.saturating_sub(drafts)..end.saturating_sub(drafts),
        }
    }

    fn visible_messages<'a>(
        &'a self,
        query: &'a str,
        drafts: usize,
    ) -> impl Iterator<Item = (usize, &'a Mail)> {
        let rows = self.thread_rows(query);
        let range = self.page_for(drafts, rows.len()).messages;
        rows.into_iter()
            .skip(range.start)
            .take(range.len())
            .map(|row| (row.index, row.mail))
    }

    pub fn turn_page(
        &mut self,
        query: &str,
        drafts: usize,
        direction: isize,
    ) -> Option<cosmic::Task<Message>> {
        let page = self.page(query, drafts);
        let next = page
            .index
            .saturating_add_signed(direction)
            .min(page.count - 1);
        if next == page.index {
            return None;
        }
        self.page = next;
        Some(self.scroll_to(0.0))
    }

    pub fn reset_page(&mut self) -> cosmic::Task<Message> {
        self.page = 0;
        self.scroll_to(0.0)
    }

    pub fn visible_sender_addresses<'a>(
        &'a self,
        query: &'a str,
        drafts: usize,
    ) -> impl Iterator<Item = &'a str> {
        self.visible_messages(query, drafts)
            .map(|(_, mail)| mail.address.as_str())
            .chain(self.selected().map(|mail| mail.address.as_str()))
    }

    pub fn set_sort_order(&mut self, order: SortOrder) -> cosmic::Task<Message> {
        if self.sort_order == order {
            return cosmic::Task::none();
        }
        self.sort_order = order;
        self.reset_page()
    }

    pub fn unread_only(&self) -> bool {
        self.unread_only
    }

    pub fn set_unread_only(&mut self, unread_only: bool) -> cosmic::Task<Message> {
        if self.unread_only == unread_only {
            return cosmic::Task::none();
        }
        self.unread_only = unread_only;
        self.reset_page()
    }

    fn invalidate_threads(&mut self) {
        self.threads.get_mut().take();
    }

    fn thread_rows(&self, query: &str) -> Vec<ThreadRow<'_>> {
        if !matches!(self.status, Status::Loaded) {
            return Vec::new();
        }
        let messages = &self.contents.messages;
        let mut threads = self.threads.borrow_mut();
        if threads
            .as_ref()
            .is_none_or(|threads| threads.message_count() != messages.len())
        {
            *threads = Some(Threads::new(messages));
        }
        let filter = Filter {
            query,
            unread_only: self.unread_only,
            starred_only: self.folder() == Folder::Starred,
            keep: self.selected,
        };
        threads
            .as_ref()
            .unwrap()
            .rows(messages, self.sort_order, &filter, &self.expanded_threads)
    }

    pub fn toggle_thread(&mut self, key: MailId, query: &str) -> Option<usize> {
        if self.expanded_threads.contains(&key) {
            let rows = self.thread_rows(query);
            let select_parent = rows
                .iter()
                .any(|row| Some(row.index) == self.selected && row.parent == Some(&key));
            let parent = select_parent
                .then(|| {
                    rows.iter()
                        .find(|row| {
                            row.summary
                                .as_ref()
                                .is_some_and(|summary| summary.key == &key)
                        })
                        .map(|row| row.index)
                })
                .flatten();
            self.expanded_threads.remove(&key);
            parent
        } else {
            self.expanded_threads.insert(key);
            None
        }
    }

    pub fn step_selection(
        &mut self,
        query: &str,
        drafts: usize,
        step: isize,
    ) -> (Option<usize>, cosmic::Task<Message>) {
        let rows = self.thread_rows(query);
        let page = self.page_for(drafts, rows.len());
        let Some(position) = rows
            .iter()
            .position(|row| Some(row.index) == self.selected)
            .filter(|position| page.messages.contains(position))
        else {
            return (self.selection_for(query, drafts), cosmic::Task::none());
        };
        let position = position.saturating_add_signed(step);
        let Some(id) = rows.get(position).map(|row| row.index) else {
            return (self.selected, cosmic::Task::none());
        };
        let drafts = if self.folder() == Folder::Drafts {
            drafts
        } else {
            0
        };
        drop(rows);
        self.page = (position + drafts) / MESSAGES_PER_PAGE;
        let scroll = match self.page.cmp(&page.index) {
            std::cmp::Ordering::Less => self.scroll_to(f32::MAX),
            std::cmp::Ordering::Greater => self.scroll_to(0.0),
            std::cmp::Ordering::Equal => cosmic::Task::none(),
        };
        (Some(id), scroll)
    }

    pub fn scroll_to(&mut self, offset: f32) -> cosmic::Task<Message> {
        self.list_offset = offset;
        scrollable::scroll_to(
            self.list_id.clone(),
            scrollable::AbsoluteOffset {
                x: None,
                y: Some(offset),
            },
        )
    }
}

#[cfg(test)]
mod tests {
    use super::actions::ChangeStart;
    use super::*;
    use crate::features::accounts::Account;
    use cosmic::iced::advanced::widget::{Tree, tree};

    fn account(email: &str) -> Account {
        Account {
            id: uuid::Uuid::new_v4(),
            email: email.into(),
            username: email.into(),
            imap_host: String::new(),
            imap_port: 993,
            online: true,
            microsoft_graph: false,
        }
    }

    /// The sidebar as text: account addresses as-is, folders as
    /// "<indent spaces><label>", and the open folder marked with "*".
    fn outline(mailbox: &Mailbox) -> Vec<String> {
        mailbox
            .sidebar()
            .into_iter()
            .map(|row| match row {
                SidebarRow::Account { email, .. } => email,
                SidebarRow::Folder {
                    label,
                    indent,
                    active,
                    ..
                } => format!(
                    "{}{}{label}",
                    if active { "*" } else { "" },
                    " ".repeat(usize::from(indent))
                ),
            })
            .collect()
    }

    #[test]
    fn sidebar_lists_each_accounts_folders_under_its_address() {
        let work = account("work@example.com");
        let home = account("home@example.com");
        let mut mailbox = Mailbox::new();
        assert!(mailbox.set_accounts(&[work.clone(), home.clone()]));
        assert!(!mailbox.set_custom_folders(vec![
            CustomFolder {
                account: home.id,
                path: "Projects".into(),
                label: "Projects".into(),
                ..Default::default()
            },
            CustomFolder {
                account: home.id,
                path: "Projects/2026".into(),
                label: "Projects / 2026".into(),
                ..Default::default()
            },
        ]));
        let standard: Vec<String> = Folder::SIDEBAR
            .iter()
            .map(|folder| folder.label())
            .collect();
        let mut expected = vec!["work@example.com".to_owned(), format!("*{}", standard[0])];
        expected.extend(standard[1..].iter().cloned());
        expected.push("home@example.com".to_owned());
        expected.extend(standard.iter().cloned());
        expected.extend(["Projects".to_owned(), " 2026".to_owned()]);
        assert_eq!(outline(&mailbox), expected);
        assert_eq!(mailbox.account(), Some(work.id));
        assert_eq!(mailbox.folder(), Folder::Inbox);
    }

    #[test]
    fn sidebar_keeps_the_open_folder_and_falls_back_when_it_goes() {
        let work = account("work@example.com");
        let home = account("home@example.com");
        let mut mailbox = Mailbox::new();
        mailbox.set_accounts(&[work.clone(), home.clone()]);

        // Open home's Sent, then go to its Trash with the folder shortcut.
        let sent = mailbox
            .nav
            .iter()
            .find(|&id| {
                mailbox.nav.data::<Place>(id)
                    == Some(&Place {
                        account: home.id,
                        folder: Folder::Sent,
                    })
            })
            .unwrap();
        assert!(mailbox.select_folder(sent));
        assert!(!mailbox.select_folder(sent));
        let trash = mailbox.folder_id(Folder::Trash).unwrap();
        assert!(mailbox.select_folder(trash));
        assert_eq!(
            (mailbox.account(), mailbox.folder()),
            (Some(home.id), Folder::Trash)
        );

        // Listing the same accounts again keeps it open.
        assert!(!mailbox.set_accounts(&[work.clone(), home.clone()]));
        assert_eq!(
            (mailbox.account(), mailbox.folder()),
            (Some(home.id), Folder::Trash)
        );

        // Removing that account opens the first remaining account's Inbox.
        assert!(mailbox.set_accounts(std::slice::from_ref(&work)));
        assert_eq!(
            (mailbox.account(), mailbox.folder()),
            (Some(work.id), Folder::Inbox)
        );

        // With no accounts, nothing is open.
        assert!(mailbox.set_accounts(&[]));
        assert_eq!(mailbox.account(), None);
        assert!(mailbox.sidebar().is_empty());
    }

    fn mail(uid: u32, subject: &str) -> Mail {
        Mail {
            id: MailId {
                account: uuid::Uuid::nil(),
                folder: "INBOX".into(),
                uid_validity: 1,
                graph_id: None,
                uid,
            },
            account_email: String::new(),
            unread: false,
            flagged: false,
            sender: String::new(),
            address: String::new(),
            recipients: None,
            subject: subject.into(),
            time: String::new(),
            timestamp: 4 - i64::from(uid),
            thread: None,
        }
    }

    #[test]
    fn streamed_headers_preserve_selection_and_ignore_old_requests() {
        let mut mailbox = Mailbox::new();
        mailbox.status = Status::Loading;
        mailbox.request = 3;
        mailbox.syncing = true;
        let first = mail(5, "First visible");
        let mut newer = first.clone();
        newer.id.uid = 6;
        newer.timestamp += 1;

        assert_eq!(
            mailbox.apply_header_batch(3, vec![first.clone()]),
            Some(false)
        );
        assert!(mailbox.set_selection(Some(0)));
        assert_eq!(
            mailbox.apply_header_batch(3, vec![newer.clone(), first.clone()]),
            Some(false)
        );
        assert_eq!(mailbox.contents.messages.len(), 2);
        assert_eq!(mailbox.contents.messages[0].id, newer.id);
        assert_eq!(mailbox.selected().unwrap().id, first.id);

        assert_eq!(
            mailbox.apply_header_batch(2, vec![mail(9, "Old request")]),
            None
        );
        mailbox.syncing = false;
        assert_eq!(
            mailbox.apply_header_batch(3, vec![mail(10, "Late batch")]),
            None
        );
        assert_eq!(mailbox.contents.messages.len(), 2);
    }

    #[test]
    fn threads_expand_by_reply_headers_and_keep_accounts_separate() {
        let mut mailbox = Mailbox::new();
        mailbox.status = Status::Loaded;
        let with_headers = |uid, subject, headers: &str| {
            let mut mail = mail(uid, subject);
            let parsed = mail_parser::MessageParser::new()
                .parse_headers(headers.as_bytes())
                .unwrap();
            mail.thread = Some(threads::ThreadHeaders::from_headers(&parsed));
            mail
        };
        let reply = with_headers(
            5,
            "Later reply",
            "Message-ID: <reply@example.org>\r\nReferences: <missing@example.org>\r\n",
        );
        let unrelated = mail(4, "Later reply");
        let earlier = with_headers(
            3,
            "Earlier reply",
            "Message-ID: <earlier@example.org>\r\nIn-Reply-To: <missing@example.org>\r\n",
        );
        let mut another_account = earlier.clone();
        another_account.id.account = uuid::Uuid::new_v4();
        mailbox.contents.messages = vec![reply, unrelated, earlier, another_account];

        let rows = mailbox.thread_rows("");
        assert_eq!(
            rows.iter().map(|row| row.index).collect::<Vec<_>>(),
            [0, 1, 3]
        );
        let thread = rows[0].summary.as_ref().unwrap();
        assert_eq!(thread.count, 2);
        let key = thread.key.clone();

        assert_eq!(mailbox.toggle_thread(key.clone(), ""), None);
        let rows = mailbox.thread_rows("");
        assert_eq!(
            rows.iter().map(|row| row.index).collect::<Vec<_>>(),
            [0, 2, 1, 3]
        );
        assert_eq!(rows[1].parent, Some(&key));
        assert!(mailbox.set_selection(Some(0)));
        assert_eq!(mailbox.step_selection("", 0, 1).0, Some(2));
        assert_eq!(mailbox.thread_rows("Earlier")[0].index, 2);

        assert!(mailbox.set_selection(Some(2)));
        assert_eq!(mailbox.toggle_thread(key, ""), Some(0));
        assert_eq!(mailbox.thread_rows("").len(), 3);
    }

    #[test]
    fn unread_filter_keeps_the_open_message_until_another_is_opened() {
        let mut mailbox = Mailbox::new();
        mailbox.status = Status::Loaded;
        let mut unread = mail(1, "Unread");
        unread.unread = true;
        let read = mail(2, "Read");
        let mut other = mail(3, "Other unread");
        other.unread = true;
        mailbox.contents.messages = vec![unread, read, other];
        let shown = |mailbox: &Mailbox, query: &str| -> Vec<usize> {
            mailbox
                .thread_rows(query)
                .iter()
                .map(|row| row.index)
                .collect()
        };

        let _ = mailbox.set_unread_only(true);
        assert_eq!(shown(&mailbox, ""), [0, 2]);
        assert_eq!(shown(&mailbox, "Other"), [2], "search still applies");

        // Opening and reading a message keeps it listed while it is open.
        assert!(mailbox.set_selection(Some(0)));
        mailbox.contents.messages[0].unread = false;
        assert_eq!(shown(&mailbox, ""), [0, 2]);
        assert!(mailbox.set_selection(Some(2)));
        assert_eq!(shown(&mailbox, ""), [2]);

        let _ = mailbox.set_unread_only(false);
        assert_eq!(shown(&mailbox, ""), [0, 1, 2]);
    }

    #[test]
    fn starred_view_dedupes_by_message_id_and_drops_unstarred() {
        let with_id = |uid, id: &str| {
            let mut mail = mail(uid, id);
            mail.flagged = true;
            mail.thread = Some(threads::ThreadHeaders {
                message_id: Some(id.into()),
                references: Vec::new(),
            });
            mail
        };
        // The same message under two Gmail labels, plus one without a
        // Message-ID, which is never treated as a copy.
        let mut messages = vec![with_id(1, "a@x"), with_id(2, "b@x"), with_id(3, "a@x")];
        let mut no_id = mail(4, "No ID");
        no_id.flagged = true;
        messages.extend([no_id.clone(), no_id]);
        dedupe_by_message_id(&mut messages);
        let uids: Vec<u32> = messages.iter().map(|mail| mail.id.uid).collect();
        assert_eq!(uids, [1, 2, 4, 4]);

        let mut mailbox = Mailbox::new();
        mailbox.status = Status::Loaded;
        mailbox.place = Some(Place {
            account: uuid::Uuid::nil(),
            folder: Folder::Starred,
        });
        mailbox.contents.messages = messages;
        mailbox.contents.messages[0].flagged = false;
        let shown: Vec<usize> = mailbox
            .thread_rows("")
            .iter()
            .map(|row| row.index)
            .collect();
        assert_eq!(shown, [1, 2, 3], "an unstarred message leaves the view");
    }

    #[test]
    fn starred_is_listed_after_inbox_without_an_unread_count() {
        let work = account("work@example.com");
        let mut mailbox = Mailbox::new();
        assert!(mailbox.set_accounts(&[work.clone()]));
        let folders: Vec<Folder> = mailbox
            .nav
            .iter()
            .filter_map(|id| mailbox.nav.data::<Place>(id))
            .map(|place| place.folder)
            .collect();
        assert_eq!(folders[..2], [Folder::Inbox, Folder::Starred]);
        assert!(!mailbox.unread_folders(work.id).contains(&Folder::Starred));
    }

    /// A loaded Inbox holding `count` messages, newest (uid 1) first.
    fn inbox_with(count: u32) -> Mailbox {
        let mut mailbox = Mailbox::new();
        mailbox.status = Status::Loaded;
        mailbox.place = Some(Place {
            account: uuid::Uuid::nil(),
            folder: Folder::Inbox,
        });
        mailbox.contents.messages = (1..=count).map(|uid| mail(uid, "Message")).collect();
        mailbox
    }

    fn checked_uids(mailbox: &Mailbox) -> Vec<u32> {
        mailbox.checked().iter().map(|mail| mail.id.uid).collect()
    }

    #[test]
    fn ctrl_and_shift_click_build_the_checked_set() {
        let mut mailbox = inbox_with(5);
        let id = |mailbox: &Mailbox, index: usize| mailbox.contents.messages[index].id.clone();
        assert!(mailbox.set_selection(Some(0)));

        // The first Ctrl+click adds to the open message.
        let third = id(&mailbox, 2);
        mailbox.extend_selection(&third, Extend::Toggle, "");
        assert_eq!(checked_uids(&mailbox), [1, 3]);
        assert!(mailbox.has_multiple_checked());
        // Ctrl+clicking it again removes it.
        mailbox.extend_selection(&third, Extend::Toggle, "");
        assert_eq!(checked_uids(&mailbox), [1]);
        assert!(!mailbox.has_multiple_checked());

        // Shift+click checks from the last Ctrl+click to the clicked message,
        // whichever way round, and a second Shift+click moves the far end.
        let second = id(&mailbox, 1);
        mailbox.extend_selection(&second, Extend::Toggle, "");
        let fifth = id(&mailbox, 4);
        mailbox.extend_selection(&fifth, Extend::Range, "");
        assert_eq!(checked_uids(&mailbox), [2, 3, 4, 5]);
        let first = id(&mailbox, 0);
        mailbox.extend_selection(&first, Extend::Range, "");
        assert_eq!(checked_uids(&mailbox), [1, 2]);

        // Opening another folder starts afresh.
        assert!(mailbox.clear_checked());
        assert!(!mailbox.clear_checked());
    }

    #[test]
    fn select_all_follows_filters_and_escape_clears() {
        let mut mailbox = inbox_with(4);
        mailbox.contents.messages[1].unread = true;
        mailbox.contents.messages[3].unread = true;
        mailbox.contents.messages[3].subject = "Invoice".into();

        mailbox.check_all("");
        assert_eq!(checked_uids(&mailbox), [1, 2, 3, 4]);
        mailbox.check_all("Invoice");
        assert_eq!(checked_uids(&mailbox), [4], "search narrows Ctrl+A");
        let _ = mailbox.set_unread_only(true);
        mailbox.check_all("");
        assert_eq!(
            checked_uids(&mailbox),
            [2, 4],
            "the unread filter narrows Ctrl+A"
        );

        assert!(mailbox.clear_checked(), "Esc clears the checked messages");
        assert!(mailbox.checked().is_empty());
    }

    #[test]
    fn bulk_changes_apply_to_each_checked_message_and_roll_back_individually() {
        let mut mailbox = inbox_with(3);
        mailbox.check_all("");
        let ids: Vec<MailId> = mailbox
            .checked()
            .iter()
            .map(|mail| mail.id.clone())
            .collect();

        // A bulk archive starts one change per checked message.
        for id in &ids {
            assert_eq!(
                mailbox.begin_change(id, Change::Move(Folder::Archive)),
                ChangeStart::Send
            );
        }
        assert!(mailbox.contents.messages.is_empty());

        // The server refuses one of them: only that one comes back.
        mailbox.finish_change(&ids[0], true);
        mailbox.finish_change(&ids[1], false);
        mailbox.finish_change(&ids[2], true);
        let left: Vec<u32> = mailbox
            .contents
            .messages
            .iter()
            .map(|mail| mail.id.uid)
            .collect();
        assert_eq!(left, [2]);
    }

    #[test]
    fn drag_moves_the_checked_set_or_only_the_dragged_card() {
        let mut mailbox = inbox_with(4);
        let ids: Vec<MailId> = mailbox
            .contents
            .messages
            .iter()
            .map(|mail| mail.id.clone())
            .collect();
        let uids = |dragged: Vec<MailId>| dragged.iter().map(|id| id.uid).collect::<Vec<_>>();

        // Nothing checked: only the dragged card.
        mailbox.start_drag(&ids[2]);
        assert_eq!(uids(mailbox.end_drag()), [3]);
        assert!(mailbox.end_drag().is_empty(), "a drag ends once");

        // Dragging a checked card takes every checked message.
        mailbox.extend_selection(&ids[0], Extend::Toggle, "");
        mailbox.extend_selection(&ids[1], Extend::Toggle, "");
        mailbox.extend_selection(&ids[3], Extend::Toggle, "");
        mailbox.start_drag(&ids[1]);
        assert_eq!(uids(mailbox.end_drag()), [1, 2, 4]);

        // Dragging a card outside the checked set takes only that card.
        mailbox.start_drag(&ids[2]);
        assert_eq!(uids(mailbox.end_drag()), [3]);
    }

    #[test]
    fn drop_targets_exclude_drafts_sent_starred_and_other_accounts() {
        let mailbox = inbox_with(1);
        let account = uuid::Uuid::nil();
        let at = |folder| Place { account, folder };
        let custom = CustomFolder {
            account,
            path: "Drop/Receipts".into(),
            label: "Drop / Receipts".into(),
            ..Default::default()
        }
        .intern();

        for folder in [
            Folder::Archive,
            Folder::Junk,
            Folder::Trash,
            Folder::Custom(custom),
        ] {
            assert!(mailbox.accepts_drop(at(folder)), "{folder:?} takes drops");
        }
        for folder in [Folder::Inbox, Folder::Drafts, Folder::Sent, Folder::Starred] {
            assert!(
                !mailbox.accepts_drop(at(folder)),
                "{folder:?} refuses drops"
            );
        }
        let other = Place {
            account: uuid::Uuid::from_u128(1),
            folder: Folder::Archive,
        };
        assert!(
            !mailbox.accepts_drop(other),
            "another account refuses drops"
        );
    }

    #[test]
    fn permanent_delete_removes_only_the_target_and_rolls_back_on_failure() {
        let mut mailbox = Mailbox::new();
        mailbox.place = Some(Place {
            account: uuid::Uuid::nil(),
            folder: Folder::Trash,
        });
        let target = mail(1, "Delete this");
        let other = mail(2, "Keep this");
        mailbox.contents.messages = vec![target.clone(), other.clone()];
        assert!(mailbox.set_selection(Some(0)));

        let change = Change::DeletePermanently;
        assert_eq!(mailbox.begin_change(&target.id, change), ChangeStart::Send);
        assert_eq!(mailbox.contents.messages.len(), 1);
        assert_eq!(mailbox.contents.messages[0].id, other.id);
        assert!(mailbox.finish_change(&target.id, false).restored_selection);
        assert_eq!(
            mailbox.selected().map(|message| &message.id),
            Some(&target.id)
        );

        assert_eq!(mailbox.begin_change(&target.id, change), ChangeStart::Send);
        mailbox.finish_change(&target.id, true);
        assert_eq!(mailbox.contents.messages.len(), 1);
        assert_eq!(mailbox.contents.messages[0].id, other.id);
    }

    #[test]
    fn optimistic_changes_survive_stale_sync_and_rollback_the_affected_message() {
        let mut first = mail(1, "First");
        first.unread = true;
        let second = mail(2, "Second");
        let server = remote::FolderContents {
            messages: vec![first.clone(), second.clone()],
            ..Default::default()
        };
        let mut mailbox = Mailbox::new();
        mailbox.contents = server.clone();
        mailbox.set_selection(Some(0));

        assert_eq!(
            mailbox.begin_change(&first.id, Change::Seen(true)),
            ChangeStart::Send
        );
        mailbox.syncing = true;
        mailbox.update_download(mailbox.request, Some(remote::DownloadEvent::Started(2)));
        assert!(matches!(mailbox.activity(), Activity::Changing));
        assert!(matches!(
            mailbox.fetch_activity(),
            Some(FetchActivity::Downloading { saved: 0, total: 2 })
        ));
        assert!(!mailbox.selected().unwrap().unread);
        mailbox.finish_load(mailbox.request, Some(server.clone()), true);
        assert!(!mailbox.selected().unwrap().unread);

        mailbox.set_selection(Some(1));
        assert_eq!(
            mailbox.begin_change(&second.id, Change::Flagged(true)),
            ChangeStart::Send
        );
        mailbox.finish_change(&first.id, false);
        assert!(mailbox.contents.messages[0].unread);
        assert!(mailbox.selected().unwrap().flagged);
        mailbox.finish_change(&second.id, true);

        mailbox.set_selection(Some(0));
        assert_eq!(
            mailbox.begin_change(&first.id, Change::Move(Folder::Archive)),
            ChangeStart::Send
        );
        assert_eq!(mailbox.contents.messages.len(), 1);
        mailbox.finish_load(mailbox.request, Some(server), true);
        assert_eq!(mailbox.selection_for("", 0), None);
        assert!(mailbox.finish_change(&first.id, false).restored_selection);
        assert_eq!(mailbox.selected().unwrap().id, first.id);
        assert_eq!(mailbox.contents.messages.len(), 2);

        mailbox.set_selection(Some(1));
        assert_eq!(
            mailbox.begin_change(&first.id, Change::Move(Folder::Trash)),
            ChangeStart::Send
        );
        assert_eq!(mailbox.selected().unwrap().id, second.id);
        assert!(!mailbox.finish_change(&first.id, false).restored_selection);
        assert_eq!(mailbox.selected().unwrap().id, second.id);
    }

    #[test]
    fn queued_mail_actions_preserve_latest_intent_and_rollback_independently() {
        let mut original = mail(1, "Queued message");
        original.unread = true;
        let id = original.id.clone();
        let mut mailbox = Mailbox::new();
        mailbox.contents.messages.push(original.clone());
        mailbox.set_selection(Some(0));

        assert_eq!(
            mailbox.begin_change(&id, Change::Seen(true)),
            ChangeStart::Send
        );
        assert_eq!(
            mailbox.begin_change(&id, Change::Seen(false)),
            ChangeStart::Queued
        );
        assert!(mailbox.selected().unwrap().unread);
        assert_eq!(
            mailbox.begin_change(&id, Change::Flagged(true)),
            ChangeStart::Queued
        );
        assert!(mailbox.selected().unwrap().flagged);
        assert!(matches!(
            mailbox.finish_change(&id, true).next,
            Some(Change::Seen(false))
        ));
        assert!(mailbox.selected().unwrap().unread);

        assert_eq!(
            mailbox.begin_change(&id, Change::Move(Folder::Archive)),
            ChangeStart::Queued
        );
        let stale = remote::FolderContents {
            messages: vec![original],
            ..Default::default()
        };
        mailbox.finish_load(mailbox.request, Some(stale), true);
        assert!(mailbox.contents.messages.is_empty());
        assert!(matches!(
            mailbox.finish_change(&id, false).next,
            Some(Change::Flagged(true))
        ));
        assert!(matches!(
            mailbox.finish_change(&id, true).next,
            Some(Change::Move(Folder::Archive))
        ));
        let finished = mailbox.finish_change(&id, false);
        assert!(finished.restored_selection);
        assert!(finished.next.is_none());
        let restored = mailbox.selected().unwrap();
        assert!(!restored.unread);
        assert!(restored.flagged);

        assert_eq!(
            mailbox.begin_change(&id, Change::Flagged(false)),
            ChangeStart::Send
        );
        assert_eq!(
            mailbox.begin_change(&id, Change::Flagged(true)),
            ChangeStart::Queued
        );
        assert!(mailbox.finish_change(&id, false).next.is_none());
        assert!(mailbox.selected().unwrap().flagged);

        let stale = mailbox.contents.clone();
        assert_eq!(
            mailbox.begin_change(&id, Change::Seen(false)),
            ChangeStart::Send
        );
        assert_eq!(
            mailbox.begin_change(&id, Change::Flagged(false)),
            ChangeStart::Queued
        );
        assert!(matches!(
            mailbox.finish_change(&id, true).next,
            Some(Change::Flagged(false))
        ));
        mailbox.finish_load(mailbox.request, Some(stale), true);
        assert!(mailbox.selected().unwrap().unread);
        assert!(!mailbox.selected().unwrap().flagged);
        mailbox.finish_change(&id, true);
    }

    #[test]
    fn pagination_reaches_all_matches_and_steps_across_pages() {
        let mut mailbox = Mailbox::new();
        mailbox.status = Status::Loaded;
        mailbox.contents.messages = (0..(MESSAGES_PER_PAGE * 4 + 2))
            .map(|index| {
                let subject = if index % 2 == 0 { "Match" } else { "Other" };
                mail(index as u32 + 1, subject)
            })
            .collect();

        let query = "Match";
        assert_eq!(mailbox.page(query, 0).count, 3);
        assert_eq!(
            mailbox.visible_messages(query, 0).count(),
            MESSAGES_PER_PAGE
        );
        assert!(mailbox.set_selection(Some((MESSAGES_PER_PAGE - 1) * 2)));
        let (selection, _) = mailbox.step_selection(query, 0, 1);
        assert_eq!(selection, Some(MESSAGES_PER_PAGE * 2));
        assert_eq!(mailbox.page(query, 0).index, 1);
        assert!(mailbox.set_selection(selection));
        let (selection, _) = mailbox.step_selection(query, 0, -1);
        assert_eq!(selection, Some((MESSAGES_PER_PAGE - 1) * 2));
        assert_eq!(mailbox.page(query, 0).index, 0);

        assert!(mailbox.turn_page(query, 0, 1).is_some());
        assert!(mailbox.turn_page(query, 0, 1).is_some());
        assert!(mailbox.turn_page(query, 0, 1).is_none());
        assert_eq!(mailbox.visible_messages(query, 0).count(), 1);
        mailbox.contents.messages.truncate(MESSAGES_PER_PAGE);
        assert_eq!(mailbox.page(query, 0).index, 0);
    }

    #[test]
    fn local_drafts_and_server_messages_share_the_page_limit() {
        let mut mailbox = Mailbox::new();
        mailbox.place = Some(Place {
            account: uuid::Uuid::nil(),
            folder: Folder::Drafts,
        });
        mailbox.status = Status::Loaded;
        mailbox.contents.messages = vec![mail(1, "Server draft")];
        let drafts = MESSAGES_PER_PAGE + 1;

        let page = mailbox.page("", drafts);
        assert_eq!(page.count, 2);
        assert_eq!(page.drafts.len(), MESSAGES_PER_PAGE);
        assert!(page.messages.is_empty());
        assert!(mailbox.turn_page("", drafts, 1).is_some());

        let page = mailbox.page("", drafts);
        assert_eq!(page.drafts, MESSAGES_PER_PAGE..drafts);
        assert_eq!(page.messages, 0..1);
    }

    #[test]
    fn filtering_and_sorting_preserve_message_button_state() {
        let mut mailbox = Mailbox::new();
        mailbox.status = Status::Loaded;
        mailbox.contents.messages = ["Other", "Match one", "Match two"]
            .into_iter()
            .enumerate()
            .map(|(index, subject)| mail(index as u32 + 1, subject))
            .collect();
        let mut state = Tree::new(mailbox.view("", &[], false, false, None, None).as_widget());

        for (query, order, pictures, expected) in [
            ("Match", SortOrder::NewestFirst, false, &[1, 2][..]),
            ("Match", SortOrder::OldestFirst, true, &[2, 1][..]),
            ("Nothing", SortOrder::OldestFirst, true, &[][..]),
            ("", SortOrder::OldestFirst, false, &[2, 1, 0][..]),
        ] {
            let _ = mailbox.set_sort_order(order);
            tree::NAMED.with(|named| *named.borrow_mut() = state.take_all_named());
            state.diff(
                mailbox
                    .view(query, &[], false, pictures, None, None)
                    .as_widget_mut(),
            );
            tree::NAMED.with(|named| named.borrow_mut().clear());

            assert!(
                mailbox
                    .visible_messages(query, 0)
                    .map(|(index, _)| index)
                    .eq(expected.iter().copied())
            );
            for (position, id) in mailbox.row_ids.iter().take(3).enumerate() {
                if position < expected.len() {
                    let button = state.find(id).expect("message button");
                    assert!(matches!(button.state, tree::State::Some(_)));
                } else {
                    assert!(state.find(id).is_none());
                }
            }
        }
    }
}
