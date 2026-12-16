// SPDX-License-Identifier: GPL-3.0-only

use crate::config::{Config, MessageActions};
use crate::features::{
    accounts::{self, Accounts},
    avatars::Avatars,
    composer::{self, Composer},
    mailbox::{self, Mailbox},
    reader::{self, Reader},
    search::{self, Search},
};
use crate::fl;
use bulk::BulkAction;
use cosmic::Application;
use cosmic::app::{Task, context_drawer};
use cosmic::cosmic_config::{self, CosmicConfigEntry};
use cosmic::iced::{Length, Subscription, window};
use cosmic::prelude::*;
use cosmic::widget::{self, about::About, menu, nav_bar, pane_grid};
mod bulk;
mod shortcuts;
mod sidebar;
#[cfg(target_os = "linux")]
mod tray;

const SIDEBAR_COLLAPSE_WIDTH: f32 = 900.0;
const SINGLE_PANE_WIDTH: f32 = 600.0;

#[derive(Clone, Copy)]
enum Pane {
    Messages,
    Reader,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ContextPage {
    Settings,
    Accounts,
    About,
    Shortcuts,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum MenuAction {
    Open(ContextPage),
    /// Opens one account's settings page.
    AccountSettings(uuid::Uuid),
    Quit,
}

impl menu::Action for MenuAction {
    type Message = Message;

    fn message(&self) -> Message {
        match self {
            Self::Open(page) => Message::ToggleContextPage(*page),
            Self::AccountSettings(id) => Message::OpenAccountSettings(*id),
            Self::Quit => Message::ExitRequested,
        }
    }
}

#[derive(Clone, Debug)]
pub enum Message {
    Accounts(accounts::Message),
    AccountsAvailability(Result<Vec<uuid::Uuid>, accounts::Error>),
    AccountsChanged,
    Search(search::Message),
    Shortcut(shortcuts::Action),
    List(mailbox::Message),
    Reader(reader::Message),
    CloseToast(widget::ToastId),
    ResolvePermanentDelete(bool),
    /// Ctrl, Shift, Alt or Super were pressed or released.
    Modifiers(cosmic::iced::keyboard::Modifiers),
    /// An action on every checked message, from the bulk actions pane.
    Bulk(BulkAction),
    /// Dragged messages entered a folder that takes them, or left it.
    DropHover(Option<mailbox::Place>),
    /// Dragged messages were dropped on a folder.
    DropOn(mailbox::Place),
    /// A folder row was clicked: open it as the sidebar does.
    OpenFolder(nav_bar::Id),
    /// "Delete folder" was chosen: ask to confirm.
    RequestDeleteFolder(mailbox::Place),
    FolderMessageCount(mailbox::Place, Option<u32>),
    ResolveDeleteFolder(bool),
    FolderDeleted(mailbox::Place, Result<(), mailbox::remote::Error>),
    MenuSurface(cosmic::surface::Action<Message>),
    OpenAccountSettings(uuid::Uuid),
    RowComposeLoaded {
        request: uuid::Uuid,
        action: mailbox::ComposeAction,
        mail: Box<mailbox::Mail>,
        result: Result<reader::ComposeDetails, mailbox::remote::Error>,
    },
    Composer(composer::Message),
    ResizePanes(pane_grid::ResizeEvent),
    ToggleContextPage(ContextPage),
    CloseContext,
    ExitRequested,
    CloseWindow,
    WindowOpened,
    WindowFocused(window::Id),
    WindowClosed(window::Id),
    CheckInbox,
    InboxChecked(bool),
    WindowCloseRequested(window::Id),
    LaunchUrl(String),
    SetLoadRemoteImages(bool),
    SetShowSenderPictures(bool),
    SetHideFooter(bool),
    SetFetchSenderPhotos(bool),
    SenderPhoto(String, Option<cosmic::iced::widget::image::Handle>),
    SetMessageActions(usize),
    CustomFolders(Vec<mailbox::CustomFolder>),
    SendAsInput(uuid::Uuid, String),
    SendAsSave(uuid::Uuid),
    ConfigUpdated(Config),
    #[cfg(target_os = "linux")]
    Tray(tray::Event),
    UnreadCounts(Vec<(uuid::Uuid, Vec<(mailbox::Folder, u32)>)>),
}

pub struct AppModel {
    core: cosmic::Core,
    about: About,
    context_page: ContextPage,
    config: Config,
    config_handler: Option<cosmic_config::Config>,
    config_error: bool,
    accounts: Accounts,
    mailbox: Mailbox,
    avatars: Avatars,
    reader: Reader,
    toasts: widget::Toasts<Message>,
    row_compose_request: Option<uuid::Uuid>,
    /// Messages in Trash waiting for permanent deletion to be confirmed.
    permanent_delete: Option<Vec<mailbox::MailId>>,
    /// The folder that dragged messages are over, to highlight it.
    drop_hover: Option<mailbox::Place>,
    /// The keyboard modifiers held, so a click can extend the selection.
    modifiers: cosmic::iced::keyboard::Modifiers,
    /// A folder waiting for its deletion to be confirmed, with its number
    /// of messages once the server reports it.
    folder_delete: Option<(mailbox::Place, Option<u32>)>,
    search: Search,
    composer: Composer,
    /// Unsaved send-as text per account, and whether it failed to validate.
    send_as_inputs: std::collections::BTreeMap<uuid::Uuid, (String, bool)>,
    panes: pane_grid::State<Pane>,
    narrow: bool,
    compact_sidebar: bool,
    checking_inbox: bool,
    inbox_check_failed: bool,
    inbox_retry_at: tokio::time::Instant,
    /// Unread counts are being fetched.
    counting_unread: bool,
    /// Something changed while they were fetched; fetch them again after.
    unread_stale: bool,
}

pub struct Flags;

impl cosmic::app::CosmicFlags for Flags {
    type SubCommand = String;
    type Args = Vec<String>;
}

impl cosmic::Application for AppModel {
    type Executor = cosmic::executor::Default;
    type Flags = Flags;
    type Message = Message;

    const APP_ID: &'static str = crate::config::APP_ID;

    fn core(&self) -> &cosmic::Core {
        &self.core
    }

    fn core_mut(&mut self) -> &mut cosmic::Core {
        &mut self.core
    }

    fn init(core: cosmic::Core, _: Flags) -> (Self, Task<Message>) {
        let (mut panes, list) = pane_grid::State::new(Pane::Messages);
        let (_, divider) = panes
            .split(pane_grid::Axis::Vertical, list, Pane::Reader)
            .expect("the message list pane exists");
        panes.resize(divider, 0.4);

        let config_handler = cosmic_config::Config::new(Self::APP_ID, Config::VERSION).ok();
        let (config, config_error) = match config_handler.as_ref().map(Config::get_entry) {
            Some(Ok(config)) => (config, false),
            Some(Err((_, config))) => (config, true),
            None => (Config::default(), true),
        };

        let mut composer = Composer::default();
        composer.set_send_as(config.send_as.clone());

        let mut app = Self {
            core,
            about: About::default()
                .name(fl!("app-title"))
                .comments(fl!("about-description"))
                .author("KirkDiamond")
                .icon(widget::icon::from_svg_bytes(include_bytes!(
                    "../resources/icons/hicolor/scalable/apps/icon.svg"
                )))
                .version(env!("CARGO_PKG_VERSION"))
                .license(env!("CARGO_PKG_LICENSE"))
                .license_url("https://www.gnu.org/licenses/gpl-3.0.html")
                .links([
                    (fl!("repository"), env!("CARGO_PKG_REPOSITORY")),
                    (
                        fl!("about-releases"),
                        concat!(env!("CARGO_PKG_REPOSITORY"), "/releases"),
                    ),
                    (
                        fl!("about-report-issue"),
                        concat!(env!("CARGO_PKG_REPOSITORY"), "/issues"),
                    ),
                    (
                        fl!("about-developer", name = "KirkDiamond"),
                        "https://github.com/KirkDiamond",
                    ),
                ]),
            context_page: ContextPage::Settings,
            config,
            config_handler,
            config_error,
            accounts: Accounts::new(),
            mailbox: Mailbox::new(),
            avatars: Avatars::default(),
            reader: Reader::new(),
            toasts: widget::Toasts::new(Message::CloseToast),
            row_compose_request: None,
            permanent_delete: None,
            modifiers: cosmic::iced::keyboard::Modifiers::empty(),
            drop_hover: None,
            folder_delete: None,
            search: Search::new(),
            composer,
            send_as_inputs: Default::default(),
            panes,
            narrow: false,
            compact_sidebar: false,
            checking_inbox: false,
            inbox_check_failed: false,
            inbox_retry_at: tokio::time::Instant::now(),
            counting_unread: false,
            unread_stale: false,
        };
        let open = app.open_window();
        let load = app.reload_mail();
        // Load the saved accounts themselves, not only which ones are
        // enabled: without the list, startup showed no accounts until the
        // manager next reported a change.
        let discover = app.update(Message::Accounts(accounts::Message::Discover));
        let availability = Task::perform(accounts::enabled_ids(), |result| {
            Message::AccountsAvailability(result).into()
        });
        (app, Task::batch([open, load, discover, availability]))
    }

    fn header_start(&self) -> Vec<Element<'_, Message>> {
        let menu_bar = menu::bar(vec![menu::Tree::with_children(
            Element::from(widget::tooltip(
                widget::button::icon(widget::icon::from_name("open-menu-symbolic"))
                    .padding([4, 12])
                    .class(cosmic::theme::Button::MenuRoot)
                    .name(fl!("app-menu")),
                widget::text(fl!("app-menu")),
                widget::tooltip::Position::Bottom,
            )),
            menu::items(
                &shortcuts::menu_bindings(),
                vec![
                    menu::Item::Button(
                        fl!("manage-accounts"),
                        None,
                        MenuAction::Open(ContextPage::Accounts),
                    ),
                    menu::Item::Button(
                        fl!("settings"),
                        None,
                        MenuAction::Open(ContextPage::Settings),
                    ),
                    menu::Item::Button(
                        fl!("keyboard-shortcuts"),
                        None,
                        MenuAction::Open(ContextPage::Shortcuts),
                    ),
                    menu::Item::Button(fl!("about"), None, MenuAction::Open(ContextPage::About)),
                    menu::Item::Button(fl!("mail-quit"), None, MenuAction::Quit),
                ],
            ),
        )])
        .item_width(menu::ItemWidth::Uniform(280))
        .window_id_maybe(self.core.main_window_id())
        .on_surface_action(Message::MenuSurface);
        vec![menu_bar.into()]
    }

    fn header_center(&self) -> Vec<Element<'_, Message>> {
        vec![self.search.view(self.narrow).map(Message::Search)]
    }

    fn header_end(&self) -> Vec<Element<'_, Message>> {
        vec![self.composer.new_message_button().map(Message::Composer)]
    }

    fn context_drawer(&self) -> Option<context_drawer::ContextDrawer<'_, Message>> {
        if !self.core.window.show_context {
            return None;
        }
        let mut drawer = match self.context_page {
            ContextPage::Settings => {
                context_drawer::context_drawer(self.settings(), Message::CloseContext)
                    .title(fl!("settings"))
            }
            ContextPage::Accounts => {
                { context_drawer::context_drawer(self.accounts_page(), Message::CloseContext) }
                    .title(fl!("accounts"))
            }
            ContextPage::Shortcuts => {
                context_drawer::context_drawer(shortcuts::view(), Message::CloseContext)
                    .title(fl!("keyboard-shortcuts"))
            }
            ContextPage::About => context_drawer::about(
                &self.about,
                |url| Message::LaunchUrl(url.to_owned()),
                Message::CloseContext,
            )
            .title(fl!("about")),
        };
        drawer.content = widget::toaster(&self.toasts, drawer.content);
        Some(drawer)
    }

    fn nav_model(&self) -> Option<&nav_bar::Model> {
        Some(self.mailbox.nav_model())
    }

    fn nav_bar(&self) -> Option<Element<'_, cosmic::Action<Message>>> {
        if !self.core.nav_bar_active() {
            return None;
        }
        Some(sidebar::view(
            &self.mailbox,
            self.core.is_condensed(),
            self.core.main_window_id(),
            self.drop_hover,
        ))
    }

    fn on_nav_select(&mut self, id: nav_bar::Id) -> Task<Message> {
        if !self.mailbox.select_folder(id) {
            return Task::none();
        }
        self.search.clear();
        self.reload_mail()
    }

    fn on_window_resize(&mut self, id: window::Id, width: f32, _: f32) {
        if !self.core.main_window_is(id) {
            return;
        }
        let compact = width < SIDEBAR_COLLAPSE_WIDTH;
        if compact != self.compact_sidebar {
            self.core.nav_bar_set_toggled(!compact);
            self.compact_sidebar = compact;
        }
        self.narrow = width < SINGLE_PANE_WIDTH;
    }

    fn subscription(&self) -> Subscription<Message> {
        let photos = self
            .sender_photos()
            .map_or_else(Subscription::none, |avatars| {
                avatars
                    .subscription(self.mailbox.visible_sender_addresses(
                        self.search.query(),
                        self.composer.draft_count(self.mailbox.account()),
                    ))
                    .map(|(address, photo)| Message::SenderPhoto(address, photo))
            });
        Subscription::batch([
            photos,
            accounts::changes().map(|()| Message::AccountsChanged),
            self.composer
                .subscription(self.core.main_window_id())
                .map(Message::Composer),
            cosmic::iced::time::every(std::time::Duration::from_secs(60))
                .map(|_| Message::CheckInbox),
            cosmic::iced::window::close_requests().map(Message::WindowCloseRequested),
            cosmic::iced::event::listen_with(|event, _, id| {
                matches!(event, cosmic::iced::Event::Window(window::Event::Focused))
                    .then_some(Message::WindowFocused(id))
            }),
            cosmic::iced::event::listen_with(|event, _, _| match event {
                cosmic::iced::Event::Keyboard(cosmic::iced::keyboard::Event::ModifiersChanged(
                    modifiers,
                )) => Some(Message::Modifiers(modifiers)),
                _ => None,
            }),
            self.reader.subscription().map(Message::Reader),
            #[cfg(target_os = "linux")]
            tray::subscription().map(Message::Tray),
            shortcuts::subscription(
                self.core.main_window_id(),
                if self.core.window.show_context
                    && self.context_page == ContextPage::Accounts
                    && self.accounts.is_editing()
                {
                    shortcuts::Scope::Account
                } else if self.composer.is_open() {
                    shortcuts::Scope::Composer
                } else {
                    shortcuts::Scope::Mail
                },
            )
            .map(Message::Shortcut),
            self.watch_config(Self::APP_ID)
                .map(|update| Message::ConfigUpdated(update.config)),
        ])
    }

    fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Accounts(accounts::Message::Notify(message)) => {
                return self.mail_action_error(message);
            }
            Message::Accounts(message) => {
                let add = matches!(
                    &message,
                    accounts::Message::AddOnlineOpen
                        | accounts::Message::AddCustomImapSmtp
                        | accounts::Message::AddProvider(_)
                        | accounts::Message::Reconnect(_)
                );
                let reload = matches!(
                    &message,
                    accounts::Message::CustomImapSmtpAdded(Ok(_))
                        | accounts::Message::AuthCompleted(Ok(_))
                        | accounts::Message::RemovedOnline(Ok(()))
                        | accounts::Message::ToggleFinished(Ok(_))
                );
                let before = self.accounts.usable_ids();
                let update = self
                    .accounts
                    .update(message)
                    .map(|message| Message::Accounts(message).into());
                if add {
                    self.context_page = ContextPage::Accounts;
                    self.set_show_context(true);
                    return update;
                }
                // Discovering the saved accounts can change which accounts
                // are usable; load their mail and folders as soon as it does.
                let changed = self.accounts.usable_ids() != before;
                return if reload {
                    Task::batch([update, self.reload_mail()])
                } else if changed {
                    Task::batch([update, self.reload_mail(), self.discover_folders()])
                } else {
                    update
                };
            }
            Message::AccountsChanged => {
                return Task::batch([
                    Task::perform(accounts::enabled_ids(), |result| {
                        Message::AccountsAvailability(result).into()
                    }),
                    self.update(Message::Accounts(accounts::Message::Discover)),
                ]);
            }
            Message::AccountsAvailability(result) => {
                let before: std::collections::HashSet<_> =
                    self.accounts.usable_ids().into_iter().collect();
                if let Ok(ids) = result {
                    self.accounts.set_usable_online(ids);
                }
                let after: std::collections::HashSet<_> =
                    self.accounts.usable_ids().into_iter().collect();
                return if before == after {
                    Task::none()
                } else {
                    Task::batch([
                        self.reload_mail(),
                        self.discover_folders(),
                        self.refresh_unread(),
                    ])
                };
            }
            Message::Search(message) => return self.update_search(message),
            Message::Shortcut(action) => return self.update_shortcut(action),
            Message::List(message) => return self.update_list(message),
            Message::Reader(message) => return self.update_reader(message),
            Message::RowComposeLoaded {
                request,
                action,
                mail,
                result,
            } => {
                if self.row_compose_request != Some(request) || self.core.main_window_id().is_none()
                {
                    return Task::none();
                }
                self.row_compose_request = None;
                let details = match result {
                    Ok(details) => details,
                    Err(error) => return self.mail_action_error(error.text()),
                };
                let task = match action {
                    mailbox::ComposeAction::Reply => {
                        let address = details.reply_address.as_deref().unwrap_or(&mail.address);
                        if address.is_empty() {
                            return self.mail_action_error(fl!("mail-no-reply-address"));
                        }
                        self.composer.reply(
                            &mail,
                            address,
                            details.message_id.as_deref(),
                            &details.text,
                            &details.addressed_to,
                        )
                    }
                    mailbox::ComposeAction::Forward => {
                        self.composer
                            .forward(&mail, &details.text, &details.addressed_to)
                    }
                };
                return task.map(|message| Message::Composer(message).into());
            }
            Message::ResolvePermanentDelete(confirmed) => {
                if let Some(ids) = self.permanent_delete.take()
                    && confirmed
                    && self.mailbox.folder() == mailbox::Folder::Trash
                {
                    self.mailbox.clear_checked();
                    let tasks: Vec<_> = ids
                        .into_iter()
                        .map(|id| self.change_mail(id, mailbox::Change::DeletePermanently))
                        .collect();
                    return Task::batch(tasks);
                }
            }
            Message::Modifiers(modifiers) => self.modifiers = modifiers,
            Message::Bulk(action) => return self.bulk(action),
            Message::DropHover(place) => self.drop_hover = place,
            Message::DropOn(place) => {
                self.drop_hover = None;
                let ids = self.mailbox.end_drag();
                if ids.is_empty() || !self.mailbox.accepts_drop(place) {
                    return Task::none();
                }
                if ids.len() > 1 {
                    self.mailbox.clear_checked();
                }
                let tasks: Vec<_> = ids
                    .into_iter()
                    .map(|id| self.change_mail(id, mailbox::Change::Move(place.folder)))
                    .collect();
                return Task::batch(tasks);
            }
            Message::OpenFolder(id) => {
                return Task::done(cosmic::Action::Cosmic(cosmic::app::Action::NavBar(id)));
            }
            Message::RequestDeleteFolder(place) => {
                let Some(account) = self.usable_account(place.account) else {
                    return Task::none();
                };
                self.folder_delete = Some((place, None));
                return Task::perform(
                    mailbox::remote::folder_message_count(account, place.folder),
                    move |count| Message::FolderMessageCount(place, count).into(),
                );
            }
            Message::FolderMessageCount(place, count) => {
                if let Some((pending, known)) = &mut self.folder_delete
                    && *pending == place
                {
                    *known = count;
                }
            }
            Message::ResolveDeleteFolder(confirmed) => {
                let Some((place, _)) = self.folder_delete.take() else {
                    return Task::none();
                };
                let Some(account) = self.usable_account(place.account).filter(|_| confirmed) else {
                    return Task::none();
                };
                return Task::perform(
                    mailbox::remote::delete_folder(account, place.folder),
                    move |result| Message::FolderDeleted(place, result).into(),
                );
            }
            Message::FolderDeleted(place, result) => {
                if let Err(error) = result {
                    return self
                        .mail_action_error(fl!("folder-delete-failed", error = error.text()));
                }
                // Leave the deleted folder for its account's Inbox, rather
                // than the first account's, before the folder list changes.
                let was_open = self.mailbox.account() == Some(place.account)
                    && self.mailbox.folder() == place.folder;
                let reopen = if was_open && self.mailbox.open_inbox(place.account) {
                    self.search.clear();
                    self.reload_mail()
                } else {
                    Task::none()
                };
                return Task::batch([reopen, self.discover_folders(), self.refresh_unread()]);
            }
            Message::CloseToast(id) => self.toasts.remove(id),
            Message::MenuSurface(action) => return cosmic::surface::surface_task(action),
            Message::Composer(message) => {
                if matches!(
                    message,
                    composer::Message::Open | composer::Message::OpenDraft(_)
                ) {
                    self.row_compose_request = None;
                }
                // A new message is sent from the account open in the sidebar.
                let message = match message {
                    composer::Message::Open => composer::Message::OpenFrom(self.mailbox.account()),
                    message => message,
                };
                return self
                    .composer
                    .update(message, &self.accounts.usable().unwrap_or_default())
                    .map(|message| Message::Composer(message).into());
            }
            Message::ResizePanes(event) => self.panes.resize(event.split, event.ratio),
            Message::ToggleContextPage(page) => {
                let show = self.context_page != page || !self.core.window.show_context;
                self.context_page = page;
                self.set_show_context(show);
                if show && page == ContextPage::Accounts {
                    // The app menu opens the list of accounts, not the page
                    // of whichever account was open last.
                    let _ = self.accounts.update(accounts::Message::CloseAccount);
                    return self.update(Message::Accounts(accounts::Message::Discover));
                }
            }
            Message::OpenAccountSettings(id) => {
                self.context_page = ContextPage::Accounts;
                self.set_show_context(true);
                return Task::batch([
                    self.update(Message::Accounts(accounts::Message::OpenAccount(id))),
                    self.update(Message::Accounts(accounts::Message::Discover)),
                ]);
            }
            Message::WindowFocused(id) => {
                if self.core.main_window_is(id)
                    && self.core.window.show_context
                    && self.context_page == ContextPage::Accounts
                {
                    return self.update(Message::Accounts(accounts::Message::Discover));
                }
            }
            Message::CloseContext => self.set_show_context(false),
            Message::WindowCloseRequested(id) => {
                if self.core.main_window_is(id) {
                    return self.update(Message::CloseWindow);
                }
            }
            Message::CloseWindow => {
                if self.composer.prepare_to_exit()
                    && let Some(id) = self.core.main_window_id()
                {
                    return window::close(id);
                }
            }
            Message::WindowClosed(id) => {
                if self.core.main_window_is(id) {
                    self.core.set_main_window_id(None);
                    self.reader.release_window();
                    self.permanent_delete = None;
                    self.folder_delete = None;
                    self.row_compose_request = None;
                    self.mailbox.cancel_sync();
                    return self.check_inbox();
                }
            }
            Message::WindowOpened => {
                let Some(id) = self.core.main_window_id() else {
                    return Task::none();
                };
                let title = self.set_window_title(fl!("app-title"), id);
                let refresh = self
                    .mailbox
                    .refresh(&self.accounts)
                    .map(|message| Message::List(message).into());
                return Task::batch([title, refresh, self.load_body()]);
            }
            Message::CheckInbox => {
                return Task::batch([
                    self.check_inbox(),
                    self.refresh_unread(),
                    Task::perform(accounts::enabled_ids(), |result| {
                        Message::AccountsAvailability(result).into()
                    }),
                ]);
            }
            Message::UnreadCounts(counts) => {
                self.counting_unread = false;
                self.mailbox.set_unread(counts);
                if std::mem::take(&mut self.unread_stale) {
                    return self.refresh_unread();
                }
            }
            Message::InboxChecked(success) => {
                self.checking_inbox = false;
                self.inbox_check_failed = !success;
                if !success {
                    self.inbox_retry_at =
                        tokio::time::Instant::now() + std::time::Duration::from_secs(120);
                }
            }
            #[cfg(target_os = "linux")]
            Message::Tray(tray::Event::Open) => return self.open_window(),
            #[cfg(target_os = "linux")]
            Message::Tray(tray::Event::Quit) => return self.update(Message::ExitRequested),
            Message::ExitRequested => {
                return if self.composer.prepare_to_exit() {
                    self.mailbox.cancel_sync();
                    cosmic::iced::exit()
                } else {
                    Task::none()
                };
            }
            Message::LaunchUrl(url) => {
                let _ = open::that_detached(url);
            }
            Message::SetLoadRemoteImages(_)
            | Message::SetShowSenderPictures(_)
            | Message::SetHideFooter(_)
            | Message::SetFetchSenderPhotos(_)
            | Message::SetMessageActions(_) => {
                let Some(handler) = &self.config_handler else {
                    return Task::none();
                };
                let mut config = self.config.clone();
                let result = match message {
                    Message::SetLoadRemoteImages(enabled) => {
                        config.set_load_remote_images(handler, enabled)
                    }
                    Message::SetHideFooter(hidden) => config.set_hide_footer(handler, hidden),
                    Message::SetShowSenderPictures(enabled) => {
                        config.set_show_recipient_pictures(handler, enabled)
                    }
                    Message::SetFetchSenderPhotos(enabled) => {
                        config.set_fetch_sender_photos(handler, enabled)
                    }
                    Message::SetMessageActions(index) => {
                        let Some(&style) = MessageActions::ALL.get(index) else {
                            return Task::none();
                        };
                        config.set_message_actions(handler, style)
                    }
                    _ => unreachable!(),
                };
                self.config_error = result.is_err();
                if !self.config_error {
                    self.apply_config(config);
                }
            }
            Message::CustomFolders(mut folders) => {
                // Drop folders of accounts removed while they were listed.
                let usable = self.accounts.usable_vec();
                folders.retain(|folder| usable.iter().any(|a| a.id == folder.account));
                let accounts_changed = self.mailbox.set_accounts(&usable);
                let reload = if self.mailbox.set_custom_folders(folders) || accounts_changed {
                    self.reload_mail()
                } else {
                    Task::none()
                };
                return Task::batch([reload, self.refresh_unread()]);
            }
            Message::SendAsInput(account, text) => {
                self.send_as_inputs.insert(account, (text, false));
            }
            Message::SendAsSave(account) => {
                let Some(handler) = &self.config_handler else {
                    return Task::none();
                };
                let Some((text, invalid)) = self.send_as_inputs.get_mut(&account) else {
                    return Task::none();
                };
                let Some(addresses) = parse_send_as(text) else {
                    *invalid = true;
                    return Task::none();
                };
                let mut send_as = self.config.send_as.clone();
                if addresses.is_empty() {
                    send_as.remove(&account);
                } else {
                    send_as.insert(account, addresses);
                }
                let mut config = self.config.clone();
                self.config_error = config.set_send_as(handler, send_as).is_err();
                if !self.config_error {
                    self.send_as_inputs.remove(&account);
                    self.apply_config(config);
                }
            }
            Message::ConfigUpdated(config) => self.apply_config(config),
            Message::SenderPhoto(address, photo) => {
                if self.sender_photos().is_some() {
                    self.avatars.save(address, photo);
                }
            }
        }
        Task::none()
    }

    fn view(&self) -> Element<'_, Message> {
        let list = || {
            self.mailbox
                .view(
                    self.search.query(),
                    &self.composer.draft_rows(self.mailbox.account()),
                    self.composer.draft_read_error(),
                    self.config.show_recipient_pictures,
                    self.sender_photos(),
                    self.core.main_window_id(),
                )
                .map(Message::List)
        };
        let reader = || {
            if self.mailbox.has_multiple_checked() {
                return self.bulk_pane();
            }
            widget::container(
                self.reader
                    .view(
                        self.mailbox.selected(),
                        self.mailbox.folder(),
                        self.narrow,
                        &self.config,
                        self.sender_photos(),
                    )
                    .map(Message::Reader),
            )
            .padding([0, 0, mailbox::CONTENT_GUTTER, 0])
            .width(Length::Fill)
            .height(Length::Fill)
            .into()
        };
        let content: Element<_> = if self.narrow {
            if self.reader.is_open() || self.mailbox.has_multiple_checked() {
                reader()
            } else {
                list()
            }
        } else {
            pane_grid::PaneGrid::new(&self.panes, |_, pane, _| {
                pane_grid::Content::new(match pane {
                    Pane::Messages => list(),
                    Pane::Reader => reader(),
                })
            })
            .width(Length::Fill)
            .height(Length::Fill)
            .spacing(5)
            .min_size(200)
            .on_resize(8, Message::ResizePanes)
            .into()
        };

        if self.core.window.show_context {
            content
        } else {
            widget::toaster(&self.toasts, content).into()
        }
    }

    fn footer(&self) -> Option<Element<'_, Message>> {
        if self.config.hide_footer {
            return None;
        }

        use mailbox::{Activity, FetchActivity};

        let activity = self.mailbox.activity();
        let label = match activity {
            Activity::Changing => Some(fl!("mail-change-working")),
            _ if self.composer.is_sending() => Some(fl!("message-sending")),
            Activity::NoAccounts => Some(fl!("mail-status-no-accounts")),
            Activity::SettingsError => Some(fl!("account-error-settings")),
            Activity::SyncFailed => Some(fl!("mail-status-sync-failed")),
            Activity::Idle if self.inbox_check_failed => Some(fl!("mail-status-inbox-failed")),
            Activity::Idle => None,
        };
        let status: Element<_> = match label {
            Some(label) => widget::text::caption(label).width(Length::Fill).into(),
            None => widget::space::horizontal().width(Length::Fill).into(),
        };

        let fetching = match self.mailbox.fetch_activity() {
            Some(FetchActivity::FetchingHeaders { fetched, total }) => Some((
                fl!("mail-header-progress", fetched = fetched, total = total),
                widget::determinate_linear(fetched as f32 / total as f32),
            )),
            Some(FetchActivity::Downloading { saved, total }) => Some((
                fl!("mail-download-progress", saved = saved, total = total),
                widget::determinate_linear(saved as f32 / total as f32),
            )),
            Some(FetchActivity::Checking) => {
                Some((fl!("mail-refresh-syncing"), widget::indeterminate_linear()))
            }
            None if self.checking_inbox => {
                Some((fl!("mail-checking-inbox"), widget::indeterminate_linear()))
            }
            None if self.reader.is_loading() || self.row_compose_request.is_some() => {
                Some((fl!("mail-body-loading"), widget::indeterminate_linear()))
            }
            None => None,
        };

        let fetch_status = fetching
            .map(|(label, progress)| (label, Some(progress)))
            .or_else(|| {
                (matches!(activity, Activity::Changing | Activity::Idle)
                    && !self.inbox_check_failed)
                    .then(|| (fl!("mail-status-idle"), None))
            })
            .map(|(label, progress)| {
                widget::row::with_capacity(2)
                    .push(
                        widget::text::caption(label)
                            .align_x(cosmic::iced::alignment::Horizontal::Right)
                            .width(Length::Fill),
                    )
                    .push_maybe(progress.map(|bar| bar.width(Length::Fixed(80.0))))
                    .align_y(cosmic::iced::Alignment::Center)
                    .spacing(12)
                    .width(Length::Fill)
            });

        Some(
            widget::container(
                widget::row::with_capacity(2)
                    .push(status)
                    .push_maybe(fetch_status)
                    .align_y(cosmic::iced::Alignment::Center)
                    .spacing(12),
            )
            .padding([0, mailbox::CONTENT_GUTTER])
            .into(),
        )
    }

    fn on_app_exit(&mut self) -> Option<Message> {
        Some(Message::CloseWindow)
    }

    fn on_close_requested(&self, id: window::Id) -> Option<Message> {
        self.core
            .main_window_is(id)
            .then_some(Message::WindowClosed(id))
    }

    #[cfg(target_os = "linux")]
    fn dbus_activation(&mut self, message: cosmic::dbus_activation::Message) -> Task<Message> {
        if let cosmic::dbus_activation::Details::ActivateAction { action, .. } = message.msg
            && action == "quit"
        {
            return self.update(Message::ExitRequested);
        }
        self.open_window()
    }

    fn on_escape(&mut self) -> Task<Message> {
        if self.permanent_delete.take().is_some() || self.folder_delete.take().is_some() {
            return Task::none();
        }
        if self.core.window.show_context
            && self.context_page == ContextPage::Accounts
            && self.accounts.is_editing()
        {
            return self.update(Message::Accounts(accounts::Message::CancelCustomForm));
        }
        if self.core.window.show_context
            && self.context_page == ContextPage::Accounts
            && self.accounts.is_adding_online()
        {
            return self.update(Message::Accounts(accounts::Message::AddOnlineClose));
        }
        if self.composer.is_open() {
            return self.update(Message::Composer(composer::Message::Close));
        }
        if self.core.window.show_context {
            self.set_show_context(false);
            return Task::none();
        }
        if self.mailbox.clear_checked() {
            return Task::none();
        }
        self.update_reader(reader::Message::BackToList)
    }

    fn dialog(&self) -> Option<Element<'_, Message>> {
        if self.permanent_delete.is_some() {
            return Some(
                widget::dialog()
                    .title(fl!("mail-delete-permanently"))
                    .control(widget::text::body(match self.permanent_delete.as_deref() {
                        Some([_]) | None => fl!("mail-delete-permanently-confirm"),
                        Some(ids) => fl!("mail-delete-permanently-confirm-many", count = ids.len()),
                    }))
                    .secondary_action(
                        widget::button::standard(fl!("compose-cancel"))
                            .on_press(Message::ResolvePermanentDelete(false)),
                    )
                    .primary_action(
                        widget::button::destructive(fl!("mail-delete-permanently"))
                            .on_press(Message::ResolvePermanentDelete(true)),
                    )
                    .into(),
            );
        }
        if let Some((place, count)) = &self.folder_delete {
            let name = place.folder.label();
            let body = match count {
                Some(count) => fl!("folder-delete-confirm", name = name, count = count),
                None => fl!("folder-delete-confirm-unknown", name = name),
            };
            return Some(
                widget::dialog()
                    .title(fl!("folder-delete-title"))
                    .control(widget::text::body(body))
                    .secondary_action(
                        widget::button::standard(fl!("compose-cancel"))
                            .on_press(Message::ResolveDeleteFolder(false)),
                    )
                    .primary_action(
                        widget::button::destructive(fl!("folder-delete"))
                            .on_press(Message::ResolveDeleteFolder(true)),
                    )
                    .into(),
            );
        }
        self.composer
            .dialog(&self.accounts.usable().unwrap_or_default())
            .map(|dialog| dialog.map(Message::Composer))
    }
}

impl AppModel {
    fn sender_photos(&self) -> Option<&Avatars> {
        (self.core.main_window_id().is_some()
            && self.config.show_recipient_pictures
            && self.config.fetch_sender_photos)
            .then_some(&self.avatars)
    }

    fn settings(&self) -> Element<'_, Message> {
        let mut preferences = widget::settings::section().title(fl!("mail-display")).add(
            widget::settings::item::builder(fl!("mail-show-remote-images")).control(
                widget::toggler(self.config.load_remote_images).on_toggle_maybe(
                    self.config_handler
                        .as_ref()
                        .map(|_| Message::SetLoadRemoteImages),
                ),
            ),
        );
        preferences = preferences.add(
            widget::settings::item::builder(fl!("mail-hide-footer")).control(
                widget::toggler(self.config.hide_footer)
                    .on_toggle_maybe(self.config_handler.as_ref().map(|_| Message::SetHideFooter)),
            ),
        );
        let selected = MessageActions::ALL
            .iter()
            .position(|&style| style == self.config.message_actions);
        preferences = preferences.add(
            widget::settings::item::builder(fl!("message-actions")).control(widget::dropdown(
                MessageActions::ALL.map(MessageActions::label).to_vec(),
                selected,
                Message::SetMessageActions,
            )),
        );
        preferences = preferences.add(
            widget::settings::item::builder(fl!("show-sender-pictures")).control(
                widget::toggler(self.config.show_recipient_pictures).on_toggle_maybe(
                    self.config_handler
                        .as_ref()
                        .map(|_| Message::SetShowSenderPictures),
                ),
            ),
        );
        preferences = preferences
            .add(
                widget::settings::item::builder(fl!("fetch-sender-photos")).control(
                    widget::toggler(self.config.fetch_sender_photos).on_toggle_maybe(
                        self.config_handler
                            .as_ref()
                            .map(|_| Message::SetFetchSenderPhotos),
                    ),
                ),
            )
            .add(widget::text::caption(fl!(
                "fetch-sender-photos-description"
            )));
        if self.config_error {
            preferences = preferences.add(widget::text::body(fl!("settings-error")));
        }

        let accounts = widget::settings::section().title(fl!("accounts")).add(
            widget::settings::item::builder(fl!("manage-accounts"))
                .description(fl!("accounts-add-description"))
                .control(
                    widget::button::standard(fl!("open"))
                        .on_press(Message::ToggleContextPage(ContextPage::Accounts)),
                ),
        );

        widget::column::with_capacity(2)
            .spacing(cosmic::theme::spacing().space_m)
            .push(preferences)
            .push(accounts)
            .into()
    }

    /// The accounts drawer: the account list, one account's page, or the
    /// library's panel for adding an account or finishing a sign-in.
    fn accounts_page(&self) -> Element<'_, Message> {
        match accounts::page(&self.accounts) {
            accounts::Page::Library => accounts::view(&self.accounts).map(Message::Accounts),
            accounts::Page::Overview => accounts::overview(&self.accounts).map(Message::Accounts),
            accounts::Page::Account(id) => widget::column::with_capacity(4)
                .spacing(cosmic::theme::spacing().space_m)
                .push(accounts::account_header(&self.accounts, id).map(Message::Accounts))
                .push(self.send_as_section(id))
                .push(accounts::account_connection(&self.accounts, id).map(Message::Accounts))
                .push(accounts::account_remove(&self.accounts, id).map(Message::Accounts))
                .into(),
        }
    }

    /// The extra From addresses of one account.
    fn send_as_section(&self, id: uuid::Uuid) -> Element<'_, Message> {
        let (text, invalid) = match self.send_as_inputs.get(&id) {
            Some((text, invalid)) => (text.clone(), *invalid),
            None => (
                self.config
                    .send_as
                    .get(&id)
                    .map(|addresses| addresses.join(", "))
                    .unwrap_or_default(),
                false,
            ),
        };
        let saving = self.config_handler.is_some();
        let mut input = widget::text_input("alias@example.com", text)
            .on_input(move |text| Message::SendAsInput(id, text));
        if saving {
            input = input.on_submit(move |_| Message::SendAsSave(id));
        }
        let mut item = widget::settings::item::builder(fl!("send-as-addresses"))
            .description(fl!("send-as-description"));
        if invalid {
            item = item.description(fl!("send-as-invalid"));
        }
        let changed = self.send_as_inputs.contains_key(&id);
        widget::settings::section()
            .title(fl!("send-as"))
            .add(item.flex_control(input))
            .add(
                widget::row::with_capacity(2)
                    .push(widget::space::horizontal())
                    .push(
                        widget::button::standard(fl!("account-save-changes"))
                            .on_press_maybe((saving && changed).then_some(Message::SendAsSave(id))),
                    ),
            )
            .into()
    }

    fn apply_config(&mut self, config: Config) {
        self.composer.set_send_as(config.send_as.clone());
        if self.config.load_remote_images != config.load_remote_images {
            self.reader.set_remote_images(config.load_remote_images);
        }
        self.config = config;
    }

    fn update_shortcut(&mut self, action: shortcuts::Action) -> Task<Message> {
        use mailbox::{ComposeAction, RowAction};
        use shortcuts::Action;

        if self.permanent_delete.is_some() || self.folder_delete.is_some() {
            return Task::none();
        }
        let message = match action {
            Action::Menu(action) => menu::Action::message(&action),
            Action::NewMessage => Message::Composer(composer::Message::Open),
            Action::Search => Message::Search(search::Message::Focus),
            Action::Refresh => Message::List(mailbox::Message::Refresh),
            Action::CloseWindow => Message::CloseWindow,
            Action::Folder(folder) => {
                return self
                    .mailbox
                    .folder_id(folder)
                    .map_or_else(Task::none, |id| self.on_nav_select(id));
            }
            Action::Step(direction) => Message::List(mailbox::Message::Step(direction)),
            Action::OpenMessage => Message::List(mailbox::Message::OpenSelected),
            Action::Send => Message::Composer(composer::Message::Send),
            Action::Attach => Message::Composer(composer::Message::Attach),
            Action::SaveDraft => Message::Composer(composer::Message::Autosave),
            Action::DiscardDraft => Message::Composer(composer::Message::ConfirmDiscard(true)),
            Action::CloseDialog => return self.on_escape(),
            Action::TestAccount => return Task::none(),
            Action::SaveAccount if self.accounts.is_editing() => {
                Message::Accounts(accounts::Message::SubmitCustomImapSmtp)
            }
            Action::SaveAccount => return Task::none(),
            Action::SelectAll => {
                self.mailbox.check_all(self.search.query());
                return Task::none();
            }
            action if self.mailbox.has_multiple_checked() => {
                let bulk = match action {
                    Action::ToggleRead => BulkAction::ToggleRead,
                    Action::ToggleStar => BulkAction::ToggleStar,
                    Action::Move(folder) => BulkAction::Move(folder),
                    _ => return Task::none(),
                };
                return self.bulk(bulk);
            }
            action => {
                let Some(mail) = self.mailbox.selected() else {
                    return Task::none();
                };
                let row_action = match action {
                    Action::Reply => RowAction::Compose(ComposeAction::Reply),
                    Action::Forward => RowAction::Compose(ComposeAction::Forward),
                    Action::CopySender if !mail.address.is_empty() => RowAction::CopySender,
                    Action::ToggleRead => RowAction::Change(mailbox::Change::Seen(mail.unread)),
                    Action::ToggleStar => {
                        RowAction::Change(mailbox::Change::Flagged(!mail.flagged))
                    }
                    Action::Move(mailbox::Folder::Trash)
                        if self.mailbox.folder() == mailbox::Folder::Trash =>
                    {
                        RowAction::ConfirmPermanentDelete
                    }
                    Action::Move(folder) if self.mailbox.folder() != folder => {
                        RowAction::Change(mailbox::Change::Move(folder))
                    }
                    _ => return Task::none(),
                };
                return self.update_row(mail.id.clone(), row_action);
            }
        };
        self.update(message)
    }

    fn update_search(&mut self, message: search::Message) -> Task<Message> {
        match message {
            search::Message::Changed(query) => {
                self.search.set_query(query);
                self.refresh_list()
            }
            search::Message::Focus => self
                .search
                .focus()
                .map(|message| Message::Search(message).into()),
            search::Message::Submit => self.open_selected(),
        }
    }

    fn update_list(&mut self, message: mailbox::Message) -> Task<Message> {
        match message {
            mailbox::Message::DragStart(id) => {
                self.mailbox.start_drag(&id);
                return Task::none();
            }
            mailbox::Message::DragCancel => {
                self.drop_hover = None;
                self.mailbox.end_drag();
                return Task::none();
            }
            mailbox::Message::Changed(folder, id, change, result) => {
                let outcome =
                    self.mailbox
                        .complete_change(&self.accounts, folder, id, change, result);
                let toast = outcome
                    .error
                    .map_or_else(Task::none, |error| self.mail_action_error(error.text()));
                let reader = if outcome.reload_reader {
                    self.reader.set_open(true);
                    self.load_body()
                } else {
                    Task::none()
                };
                return Task::batch([
                    outcome.task.map(|message| Message::List(message).into()),
                    toast,
                    reader,
                    self.refresh_unread(),
                ]);
            }
            mailbox::Message::RowAction(id, action) => return self.update_row(id, action),
            mailbox::Message::MenuSurface(action) => {
                return cosmic::surface::surface_task(action.map(Message::List));
            }
            mailbox::Message::ToggleThread(key) => {
                let query = self.search.query();
                let selection = self.mailbox.toggle_thread(key, query).or_else(|| {
                    self.mailbox
                        .selection_for(query, self.composer.draft_count(self.mailbox.account()))
                });
                return self.select(selection);
            }
            mailbox::Message::Select(id) => {
                let extend = if self.modifiers.control() {
                    Some(mailbox::Extend::Toggle)
                } else if self.modifiers.shift() {
                    Some(mailbox::Extend::Range)
                } else {
                    None
                };
                if let Some(extend) = extend {
                    self.mailbox
                        .extend_selection(&id, extend, self.search.query());
                    return Task::none();
                }
                self.mailbox.clear_checked();
                let Some(index) = self.mailbox.message_index(&id) else {
                    return Task::none();
                };
                let task = self.select(Some(index));
                return Task::batch([task, self.open_selected()]);
            }
            mailbox::Message::Step(direction) => {
                let (selection, scroll) = self.mailbox.step_selection(
                    self.search.query(),
                    self.composer.draft_count(self.mailbox.account()),
                    direction,
                );
                let task = Task::batch([
                    self.select(selection),
                    scroll.map(|message| Message::List(message).into()),
                ]);
                return if self.narrow {
                    task
                } else {
                    Task::batch([task, self.open_selected()])
                };
            }
            mailbox::Message::TurnPage(direction) => {
                let Some(scroll) = self.mailbox.turn_page(
                    self.search.query(),
                    self.composer.draft_count(self.mailbox.account()),
                    direction,
                ) else {
                    return Task::none();
                };
                self.reader.set_open(false);
                return Task::batch([
                    self.select(self.mailbox.selection_for(
                        self.search.query(),
                        self.composer.draft_count(self.mailbox.account()),
                    )),
                    scroll.map(|message| Message::List(message).into()),
                ]);
            }
            mailbox::Message::OpenSelected => return self.open_selected(),
            mailbox::Message::Scrolled(offset) => self.mailbox.remember_scroll(offset),
            mailbox::Message::ResumeDraft(id) => {
                return self.update(Message::Composer(composer::Message::OpenDraft(id)));
            }
            mailbox::Message::Refresh => {
                let refresh = self
                    .mailbox
                    .refresh(&self.accounts)
                    .map(|message| Message::List(message).into());
                return Task::batch([refresh, self.discover_folders()]);
            }
            mailbox::Message::Sort(order) => {
                let scroll = self.mailbox.set_sort_order(order);
                return Task::batch([
                    self.select(self.mailbox.selection_for(
                        self.search.query(),
                        self.composer.draft_count(self.mailbox.account()),
                    )),
                    scroll.map(|message| Message::List(message).into()),
                ]);
            }
            mailbox::Message::ToggleUnreadOnly => {
                let scroll = self.mailbox.set_unread_only(!self.mailbox.unread_only());
                return Task::batch([
                    self.select(self.mailbox.selection_for(
                        self.search.query(),
                        self.composer.draft_count(self.mailbox.account()),
                    )),
                    scroll.map(|message| Message::List(message).into()),
                ]);
            }
            mailbox::Message::AddAccount => {
                return self.update(Message::Accounts(accounts::Message::AddOnlineOpen));
            }
            mailbox::Message::Download(
                request,
                Some(mailbox::remote::DownloadEvent::HeadersReady(batch)),
            ) => {
                if let Some(selection_removed) = self.mailbox.apply_header_batch(request, batch) {
                    let selection = self.mailbox.selection_for(
                        self.search.query(),
                        self.composer.draft_count(self.mailbox.account()),
                    );
                    if selection_removed && selection.is_none() {
                        self.reader.set_open(false);
                        return self.load_body();
                    }
                    return self.select(selection);
                }
            }
            mailbox::Message::Download(request, event) => {
                self.mailbox.update_download(request, event)
            }
            mailbox::Message::Cached(request, contents) => {
                if self.mailbox.finish_load(request, contents, false).is_some() {
                    return self.select(self.mailbox.selection_for(
                        self.search.query(),
                        self.composer.draft_count(self.mailbox.account()),
                    ));
                }
            }
            mailbox::Message::Loaded(request, contents) => {
                if self.mailbox.is_current_request(request)
                    && self.mailbox.folder() == mailbox::Folder::Inbox
                {
                    self.inbox_check_failed = !contents.failures.is_empty();
                    if self.inbox_check_failed {
                        self.inbox_retry_at =
                            tokio::time::Instant::now() + std::time::Duration::from_secs(120);
                    }
                }
                if let Some(selection_removed) =
                    self.mailbox.finish_load(request, Some(contents), true)
                {
                    let selection = self.mailbox.selection_for(
                        self.search.query(),
                        self.composer.draft_count(self.mailbox.account()),
                    );
                    if selection_removed && selection.is_none() {
                        self.reader.set_open(false);
                        return self.load_body();
                    }
                    return self.select(selection);
                }
            }
        }
        Task::none()
    }

    fn update_row(&mut self, id: mailbox::MailId, action: mailbox::RowAction) -> Task<Message> {
        use mailbox::RowAction;

        let Some(mail) = self.mailbox.message(&id) else {
            return self.mail_action_error(fl!("mail-unavailable"));
        };
        match action {
            RowAction::Open => {
                let task = self.select(self.mailbox.message_index(&id));
                Task::batch([task, self.open_selected()])
            }
            RowAction::Change(change) => self.change_mail(id, change),
            RowAction::ConfirmPermanentDelete => {
                if self.mailbox.folder() == mailbox::Folder::Trash {
                    self.permanent_delete = Some(vec![id]);
                }
                Task::none()
            }
            RowAction::CopySender => cosmic::iced::clipboard::write(mail.address.clone()),
            RowAction::ComposeToSender => {
                self.row_compose_request = None;
                self.composer
                    .compose_to(mail.address.clone(), Some(id.account))
                    .map(|message| Message::Composer(message).into())
            }
            RowAction::Compose(action) => {
                let Some(account) = self
                    .accounts
                    .usable_vec()
                    .into_iter()
                    .find(|account| account.id == id.account)
                else {
                    return self.mail_action_error(fl!("mail-unavailable"));
                };
                let mail = Box::new(mail.clone());
                let request = uuid::Uuid::new_v4();
                self.row_compose_request = Some(request);
                Task::perform(
                    async move {
                        let bytes = mailbox::remote::body(account, id).await?;
                        tokio::task::spawn_blocking(move || reader::ComposeDetails::parse(&bytes))
                            .await
                            .map_err(|_| mailbox::remote::Error::Fetch)
                    },
                    move |result| {
                        Message::RowComposeLoaded {
                            request,
                            action,
                            mail,
                            result,
                        }
                        .into()
                    },
                )
            }
        }
    }

    fn update_reader(&mut self, message: reader::Message) -> Task<Message> {
        match message {
            reader::Message::Wake => {}
            reader::Message::BackToList => {
                self.reader.set_open(false);
                return self
                    .mailbox
                    .restore_list_position(
                        self.search.query(),
                        self.composer.draft_count(self.mailbox.account()),
                    )
                    .map(|message| Message::List(message).into());
            }
            reader::Message::ShowRemoteImages => self.reader.set_remote_images(true),
            reader::Message::SetTheme(id, dark) => self.reader.set_theme(id, dark),
            reader::Message::SaveAttachment(request, index) => {
                return self
                    .reader
                    .save_attachment(request, index)
                    .map(|message| Message::Reader(message).into());
            }
            reader::Message::AttachmentSaved(Err(())) => {
                return self.mail_action_error(fl!("mail-save-attachment-failed"));
            }
            reader::Message::AttachmentSaved(Ok(())) => {}
            reader::Message::Retry => return self.load_body(),
            reader::Message::Loaded(request, result) => {
                self.reader
                    .finish_load(request, result, self.config.load_remote_images);
            }
            reader::Message::Reply => {
                self.row_compose_request = None;
                if let Some(mail) = self.mailbox.selected() {
                    return self
                        .composer
                        .reply(
                            mail,
                            self.reader.reply_address(mail),
                            self.reader.message_id(),
                            self.reader.forward_text(),
                            self.reader.addressed_to(),
                        )
                        .map(|message| Message::Composer(message).into());
                }
            }
            reader::Message::Forward => {
                self.row_compose_request = None;
                if let Some(mail) = self.mailbox.selected() {
                    return self
                        .composer
                        .forward(mail, self.reader.forward_text(), self.reader.addressed_to())
                        .map(|message| Message::Composer(message).into());
                }
            }
            reader::Message::CopyAddress(address) => {
                return cosmic::iced::clipboard::write(address);
            }
            reader::Message::OpenMailto(url) => {
                let account = self.mailbox.selected().map(|mail| mail.id.account);
                return self
                    .composer
                    .compose_mailto(&url, account, self.reader.addressed_to())
                    .map(|message| Message::Composer(message).into());
            }
            reader::Message::ComposeTo(address) => {
                let account = self.mailbox.selected().map(|mail| mail.id.account);
                return self
                    .composer
                    .compose_to(address, account)
                    .map(|message| Message::Composer(message).into());
            }
            reader::Message::ConfirmPermanentDelete => {
                if let Some(mail) = self.mailbox.selected() {
                    return self
                        .update_row(mail.id.clone(), mailbox::RowAction::ConfirmPermanentDelete);
                }
            }
            reader::Message::Change(change) => return self.change_selected(change),
        }
        Task::none()
    }

    fn open_window(&mut self) -> Task<Message> {
        if let Some(id) = self.core.main_window_id() {
            return window::gain_focus(id);
        }
        let settings = window::Settings {
            size: cosmic::iced::Size::new(1400.0, 900.0),
            min_size: Some(cosmic::iced::Size::new(360.0, 180.0)),
            decorations: false,
            transparent: true,
            exit_on_close_request: false,
            #[cfg(target_os = "linux")]
            platform_specific: window::settings::PlatformSpecific {
                application_id: Self::APP_ID.to_owned(),
                ..Default::default()
            },
            ..Default::default()
        };
        let (id, open) = window::open(settings);
        self.core.set_main_window_id(Some(id));
        open.map(|_| Message::WindowOpened.into())
    }

    fn check_inbox(&mut self) -> Task<Message> {
        if self.checking_inbox || tokio::time::Instant::now() < self.inbox_retry_at {
            return Task::none();
        }
        // An open inbox is refreshed in place; every other account's inbox
        // is still checked, so new mail is noticed and notified for all.
        let open_inbox = (self.mailbox.folder() == mailbox::Folder::Inbox)
            .then(|| self.mailbox.account())
            .flatten();
        let refresh = if open_inbox.is_some() {
            self.mailbox
                .poll_inbox(&self.accounts)
                .map(|message| Message::List(message).into())
        } else {
            Task::none()
        };
        let others: Vec<_> = self
            .accounts
            .usable_vec()
            .into_iter()
            .filter(|account| Some(account.id) != open_inbox)
            .collect();
        if others.is_empty() {
            return refresh;
        }
        self.checking_inbox = true;
        Task::batch([
            refresh,
            Task::perform(mailbox::remote::poll_inbox(others), |success| {
                Message::InboxChecked(success).into()
            }),
        ])
    }

    /// Fetches the unread count of every folder that shows one. If a fetch
    /// is already running, fetches again once it finishes.
    fn refresh_unread(&mut self) -> Task<Message> {
        if self.counting_unread {
            self.unread_stale = true;
            return Task::none();
        }
        let targets: Vec<_> = self
            .accounts
            .usable_vec()
            .into_iter()
            .map(|account| {
                let folders = self.mailbox.unread_folders(account.id);
                (account, folders)
            })
            .collect();
        if targets.is_empty() {
            // Drops the counts of removed accounts.
            self.mailbox.set_unread(Vec::new());
            return Task::none();
        }
        self.counting_unread = true;
        Task::perform(mailbox::remote::unread_counts(targets), |counts| {
            Message::UnreadCounts(counts).into()
        })
    }

    fn discover_folders(&self) -> Task<Message> {
        Task::perform(
            mailbox::custom_folders(self.accounts.usable_vec()),
            |folders| Message::CustomFolders(folders).into(),
        )
    }

    fn reload_mail(&mut self) -> Task<Message> {
        self.mailbox.set_accounts(&self.accounts.usable_vec());
        let reload = self.mailbox.reload(&self.accounts);
        self.reader.set_open(false);
        Task::batch([
            reload.map(|message| Message::List(message).into()),
            self.load_body(),
            self.mailbox
                .scroll_to(0.0)
                .map(|message| Message::List(message).into()),
        ])
    }

    fn refresh_list(&mut self) -> Task<Message> {
        self.reader.set_open(false);
        let scroll = self.mailbox.reset_page();
        Task::batch([
            self.select(self.mailbox.selection_for(
                self.search.query(),
                self.composer.draft_count(self.mailbox.account()),
            )),
            scroll.map(|message| Message::List(message).into()),
        ])
    }

    fn select(&mut self, selection: Option<usize>) -> Task<Message> {
        if self.mailbox.set_selection(selection) {
            self.load_body()
        } else {
            Task::none()
        }
    }

    fn load_body(&mut self) -> Task<Message> {
        if self.core.main_window_id().is_none() {
            return Task::none();
        }
        self.reader
            .load(self.mailbox.selected(), &self.accounts)
            .map(|message| Message::Reader(message).into())
    }

    fn open_selected(&mut self) -> Task<Message> {
        let Some(mail) = self.mailbox.selected() else {
            return Task::none();
        };
        self.reader.set_open(true);
        if mail.unread {
            self.change_selected(mailbox::Change::Seen(true))
        } else {
            Task::none()
        }
    }

    fn change_selected(&mut self, change: mailbox::Change) -> Task<Message> {
        if let Some(mail) = self.mailbox.selected() {
            self.change_mail(mail.id.clone(), change)
        } else {
            Task::none()
        }
    }

    fn change_mail(&mut self, id: mailbox::MailId, change: mailbox::Change) -> Task<Message> {
        let (request, closes_reader) = self.mailbox.request_change(&self.accounts, id, change);
        let request = request.map(|message| Message::List(message).into());
        if closes_reader {
            self.reader.set_open(false);
            return Task::batch([request, self.load_body()]);
        }
        request
    }

    /// The usable account with `id`, if it still exists.
    fn usable_account(&self, id: uuid::Uuid) -> Option<accounts::Account> {
        self.accounts
            .usable_vec()
            .into_iter()
            .find(|account| account.id == id)
    }

    fn mail_action_error(&mut self, error: String) -> Task<Message> {
        self.toasts
            .push(widget::Toast::new(error))
            .map(cosmic::action::app)
    }
}

/// Parses comma- or whitespace-separated send-as addresses, or `None` if any
/// of them is not a valid email address.
fn parse_send_as(text: &str) -> Option<Vec<String>> {
    let mut addresses: Vec<String> = Vec::new();
    for address in text
        .split([',', ';', ' ', '\n'])
        .map(str::trim)
        .filter(|a| !a.is_empty())
    {
        address.parse::<lettre::Address>().ok()?;
        if !addresses
            .iter()
            .any(|known| known.eq_ignore_ascii_case(address))
        {
            addresses.push(address.to_owned());
        }
    }
    Some(addresses)
}

#[cfg(test)]
mod tests {
    use super::parse_send_as;

    #[test]
    fn send_as_addresses_are_split_deduplicated_and_validated() {
        assert_eq!(
            parse_send_as(" a@icloud.com, b@example.com;A@icloud.com \n"),
            Some(vec!["a@icloud.com".into(), "b@example.com".into()])
        );
        assert_eq!(parse_send_as(""), Some(Vec::new()));
        assert_eq!(parse_send_as("a@icloud.com, not-an-address"), None);
    }
}
