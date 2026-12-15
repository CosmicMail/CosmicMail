// SPDX-License-Identifier: GPL-3.0-only

use accounts::{
    Provider, Service,
    ui::{
        AccountRow, Form as AccountsForm, FormField, FormState, Labels, View as AccountsView,
        provider_label,
    },
};
use cosmic::iced::{Alignment, Length};
use cosmic::{Element, theme, widget};
use uuid::Uuid;

use crate::fl;

use super::{Accounts, Message};

/// What the accounts drawer shows.
pub enum Page {
    /// The library's panel: adding an account, finishing a sign-in, or the
    /// empty state when there are no accounts.
    Library,
    /// The list of accounts, each opening its own page.
    Overview,
    /// One account's own page.
    Account(Uuid),
}

pub fn page(app: &Accounts) -> Page {
    if app.auth.is_some() || app.adding_online || app.custom_form.is_some() {
        return Page::Library;
    }
    if let Some(id) = app.open_account() {
        return Page::Account(id);
    }
    if app.managed.is_empty() {
        Page::Library
    } else {
        Page::Overview
    }
}

/// The accounts list: one row per account, opening its page, and a button
/// to add another.
pub fn overview(app: &Accounts) -> Element<'_, Message> {
    let spacing = theme::spacing();
    let mut list = widget::column::with_capacity(app.managed.len()).spacing(spacing.space_xs);
    for account in &app.managed {
        let mut details = widget::column::with_capacity(2)
            .push(widget::text::body(account.email_or_identity().to_owned()))
            .push(widget::text::caption(provider_label(account.provider)));
        if !account.enabled {
            details = details.push(widget::text::caption(fl!("account-disabled")));
        }
        list = list.push(
            widget::button::custom(
                widget::row::with_capacity(3)
                    .spacing(spacing.space_s)
                    .align_y(Alignment::Center)
                    .push(provider_icon(account.provider))
                    .push(details.width(Length::Fill))
                    .push(widget::icon::from_name("go-next-symbolic").size(16)),
            )
            .class(theme::Button::ListItem(theme::active().cosmic().corner_radii.radius_s))
            .padding(spacing.space_s)
            .width(Length::Fill)
            .on_press(Message::OpenAccount(account.id)),
        );
    }
    widget::column::with_capacity(2)
        .spacing(spacing.space_m)
        .push(list)
        .push(
            widget::button::standard(fl!("account-add"))
                .leading_icon(widget::icon::from_name("list-add-symbolic"))
                .on_press(Message::AddOnlineOpen),
        )
        .into()
}

/// The top of an account's page: a way back, the account, and whether
/// Mail uses it.
pub fn account_header(app: &Accounts, id: Uuid) -> Element<'_, Message> {
    let spacing = theme::spacing();
    let Some(account) = app.managed_account(id) else {
        return widget::space::horizontal().width(Length::Shrink).into();
    };
    widget::column::with_capacity(2)
        .spacing(spacing.space_s)
        .push(
            widget::button::text(fl!("accounts"))
                .leading_icon(widget::icon::from_name("go-previous-symbolic"))
                .on_press(Message::CloseAccount),
        )
        .push(
            widget::row::with_capacity(3)
                .spacing(spacing.space_s)
                .align_y(Alignment::Center)
                .push(provider_icon(account.provider))
                .push(
                    widget::column::with_capacity(2)
                        .push(widget::text::title4(account.email_or_identity().to_owned()))
                        .push(widget::text::caption(provider_label(account.provider)))
                        .width(Length::Fill),
                ),
        )
        .push(
            widget::settings::section().add(
                widget::settings::item::builder(fl!("account-enabled")).control(
                    widget::toggler(account.enabled)
                        .on_toggle(move |enabled| Message::ToggleLink(id, enabled)),
                ),
            ),
        )
        .into()
}

/// How the account connects: reconnecting a Google or Microsoft account,
/// or editing a custom account's servers, username and password.
pub fn account_connection(app: &Accounts, id: Uuid) -> Element<'_, Message> {
    let Some(account) = app.managed_account(id) else {
        return widget::space::horizontal().width(Length::Shrink).into();
    };
    let section = widget::settings::section().title(fl!("account-connection"));
    let Some(form) = &app.edit_form else {
        return section
            .add(
                widget::settings::item::builder(fl!("accounts-reconnect"))
                    .description(fl!(
                        "account-reconnect-description",
                        provider = provider_label(account.provider)
                    ))
                    .control(
                        widget::button::standard(fl!("accounts-reconnect"))
                            .on_press_maybe((!app.busy).then_some(Message::Reconnect(id))),
                    ),
            )
            .into();
    };

    let field = |label: String, value: &str, field: FormField| {
        widget::settings::item::builder(label).flex_control(
            widget::text_input("", value.to_owned())
                .on_input(move |value| Message::EditFieldChanged(field, value))
                .on_submit(|_| Message::SaveEdit),
        )
    };
    section
        .add(field(fl!("account-username"), &form.username, FormField::Username))
        .add(
            widget::settings::item::builder(fl!("accounts-password"))
                .description(fl!("account-password-keep"))
                .flex_control(
                    widget::text_input::secure_input("", form.password.0.clone(), None, true)
                        .on_input(|value| Message::EditFieldChanged(FormField::Password, value))
                        .on_submit(|_| Message::SaveEdit),
                ),
        )
        .add(field(fl!("account-imap-host"), &form.imap_host, FormField::ImapHost))
        .add(field(fl!("account-imap-port"), &form.imap_port, FormField::ImapPort))
        .add(field(fl!("account-smtp-host"), &form.smtp_host, FormField::SmtpHost))
        .add(field(fl!("account-smtp-port"), &form.smtp_port, FormField::SmtpPort))
        .add(
            widget::settings::item::builder(fl!("account-starttls")).control(
                widget::toggler(form.smtp_starttls).on_toggle(Message::EditStartTlsChanged),
            ),
        )
        .add(
            widget::row::with_capacity(1).push(widget::space::horizontal()).push(
                widget::button::suggested(fl!("account-save-changes"))
                    .on_press_maybe((!app.busy).then_some(Message::SaveEdit)),
            ),
        )
        .into()
}

/// The button that removes an account from Mail.
pub fn account_remove(app: &Accounts, id: Uuid) -> Element<'_, Message> {
    widget::row::with_capacity(2)
        .push(widget::space::horizontal())
        .push(
            widget::button::destructive(fl!("account-remove"))
                .on_press_maybe((!app.busy).then_some(Message::RemoveOnline(id))),
        )
        .into()
}

fn provider_icon<'a>(provider: Provider) -> Element<'a, Message> {
    let name = match provider {
        Provider::Google | Provider::Microsoft => "goa-panel-symbolic",
        _ => "mail-unread-symbolic",
    };
    widget::icon::from_name(name).size(28).into()
}

/// Mail's account page is the shared embedded Accounts panel. The provider
/// picker contains Google, Microsoft, and the library's custom IMAP/SMTP form;
/// Mail no longer has a separate local account editor.
pub fn view(app: &Accounts) -> Element<'_, Message> {
    let rows: Vec<AccountRow<'_>> = app
        .managed
        .iter()
        .map(|account| AccountRow {
            id: account.id,
            provider: account.provider,
            label: account.email_or_identity().to_owned().into(),
            detail: provider_label(account.provider).into(),
            enabled: account.enabled,
            status: None,
        })
        .collect();

    let labels = Labels {
        title: fl!("online-accounts").into(),
        checking: fl!("account-loading").into(),
        empty: fl!("account-empty").into(),
        no_providers: fl!("accounts-no-providers").into(),
        add: fl!("account-add").into(),
        add_title: fl!("accounts-add-title").into(),
        add_body: fl!("accounts-add-body").into(),
        back: fl!("account-back").into(),
        finish_title: fl!("accounts-finish-title").into(),
        finish_body: &finish_body,
        open_browser_again: fl!("accounts-open-browser").into(),
        cancel: fl!("account-cancel").into(),
        reconnect: fl!("accounts-reconnect").into(),
        remove: fl!("accounts-remove").into(),
        sync: "Sync".into(),
        url: fl!("account-server").into(),
        email: fl!("account-email").into(),
        username: fl!("account-username").into(),
        password: fl!("accounts-password").into(),
        imap_host: fl!("account-imap-host").into(),
        imap_port: fl!("account-imap-port").into(),
        smtp_host: fl!("account-smtp-host").into(),
        smtp_port: fl!("account-smtp-port").into(),
        starttls: fl!("account-starttls").into(),
        connect: fl!("accounts-connect").into(),
        sign_in: &provider_action,
    };

    let form = app.custom_form.as_ref().map(|form| AccountsForm {
        state: FormState {
            provider: Provider::CustomImapSmtp,
            service: Service::Mail,
            url: "",
            email: &form.email,
            username: &form.username,
            password: &form.password.0,
            imap_host: &form.imap_host,
            imap_port: &form.imap_port,
            smtp_host: &form.smtp_host,
            smtp_port: &form.smtp_port,
            base_dn: "",
            starttls: form.smtp_starttls,
        },
        on_change: &change_field,
        on_starttls: Some(&toggle_starttls),
        on_submit: &submit_custom,
        on_cancel: &cancel_custom,
    });

    accounts::ui::view(AccountsView {
        service: Service::Mail,
        accounts: rows,
        pending: app.auth.as_ref(),
        loading: app.discovering,
        adding: app.adding_online,
        providers: None,
        form,
        footer: None,
        labels,
        on_add_open: &open_add,
        on_add_close: &close_add,
        on_open_url: &open_browser,
        on_add: &add_provider,
        on_cancel: &cancel_auth,
        on_remove: &remove,
        on_reconnect: &reconnect,
        on_toggle: &toggle_link,
        on_sync: None,
    })
}

fn finish_body(provider: Provider) -> String {
    fl!("accounts-finish-body", provider = provider_label(provider))
}

fn provider_action(provider: Provider) -> String {
    match provider {
        Provider::CustomImapSmtp => fl!("accounts-custom-imap-smtp"),
        provider => fl!("accounts-sign-in", provider = provider_label(provider)),
    }
}

fn open_add() -> Message {
    Message::AddOnlineOpen
}

fn close_add() -> Message {
    Message::AddOnlineClose
}

fn open_browser() -> Message {
    Message::OpenBrowser
}

fn add_provider(provider: Provider) -> Message {
    match provider {
        Provider::CustomImapSmtp => Message::AddCustomImapSmtp,
        provider => Message::AddProvider(provider),
    }
}

fn cancel_auth(state: &str) -> Message {
    Message::CancelAuth(state.to_owned())
}

fn reconnect(id: Uuid) -> Message {
    Message::Reconnect(id)
}

fn remove(id: Uuid) -> Message {
    Message::RemoveOnline(id)
}

fn toggle_link(id: Uuid, enabled: bool) -> Message {
    Message::ToggleLink(id, enabled)
}

fn change_field(field: accounts::ui::FormField, value: String) -> Message {
    Message::CustomFieldChanged(field, value)
}

fn toggle_starttls(enabled: bool) -> Message {
    Message::CustomStartTlsChanged(enabled)
}

fn submit_custom() -> Message {
    Message::SubmitCustomImapSmtp
}

fn cancel_custom() -> Message {
    Message::CancelCustomForm
}
