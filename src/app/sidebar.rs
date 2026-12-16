// SPDX-License-Identifier: GPL-3.0-only

//! The sidebar: each account's address with an options menu, then that
//! account's standard and custom folders.

use super::{ContextPage, MenuAction, Message};
use crate::features::mailbox::{Mailbox, SidebarRow};
use crate::fl;
use cosmic::cosmic_theme::palette::WithAlpha;
use cosmic::iced::{Alignment, Background, Color, Length, window};
use cosmic::widget::{self, button, menu};
use cosmic::{Element, theme};
use std::collections::HashMap;

/// Width of the sidebar when the window is wide enough to show it beside
/// the mail.
const WIDTH: f32 = 256.0;
/// Extra indent per level of a nested folder.
const INDENT: u16 = 16;

pub fn view(
    mailbox: &Mailbox,
    condensed: bool,
    window_id: Option<window::Id>,
) -> Element<'_, cosmic::Action<Message>> {
    let spacing = theme::active().cosmic().spacing;

    let rows = mailbox.sidebar();
    let mut column = widget::column::with_capacity(rows.len() * 2).spacing(spacing.space_xxs);
    for (index, row) in rows.into_iter().enumerate() {
        match row {
            SidebarRow::Account { id, email } => {
                if index > 0 {
                    column = column.push(
                        widget::container(widget::divider::horizontal::default())
                            .padding([spacing.space_xs, spacing.space_s]),
                    );
                }
                column = column.push(
                    widget::row::with_capacity(2)
                        .push(widget::text::heading(email).width(Length::Fill))
                        .push(account_menu(id, window_id).map(cosmic::Action::App))
                        .align_y(Alignment::Center)
                        .spacing(spacing.space_xxs)
                        .padding([0, 0, 0, spacing.space_s]),
                );
            }
            SidebarRow::Folder {
                id,
                label,
                icon,
                indent,
                active,
                unread,
            } => {
                let mut content = widget::row::with_capacity(3)
                    .push(widget::icon::from_name(icon).size(16))
                    .push(widget::text::body(label).width(Length::Fill))
                    .align_y(Alignment::Center)
                    .spacing(spacing.space_s);
                if unread > 0 {
                    content = content.push(widget::text::caption_heading(unread.to_string()));
                }
                column = column.push(
                    widget::button::custom(content)
                        .width(Length::Fill)
                        .height(32)
                        .padding([0, spacing.space_s, 0, spacing.space_s + indent * INDENT])
                        .class(folder_style(active))
                        .on_press(cosmic::Action::Cosmic(cosmic::app::Action::NavBar(id))),
                );
            }
        }
    }

    let width = if condensed {
        Length::Fill
    } else {
        Length::Fixed(WIDTH)
    };
    let list = widget::scrollable(widget::container(column).padding(spacing.space_xxs))
        .class(cosmic::style::iced::Scrollable::Minimal)
        .height(Length::Fill);
    widget::container(list)
        .width(width)
        .height(Length::Fill)
        .class(theme::Container::custom(widget::nav_bar::nav_bar_style))
        .into()
}

/// The "⋯" button at the end of an account's row and its menu. The menu is a
/// placeholder for account-specific actions such as email rules.
fn account_menu(account: uuid::Uuid, window_id: Option<window::Id>) -> Element<'static, Message> {
    menu::bar(vec![menu::Tree::with_children(
        Element::from(widget::tooltip(
            widget::button::icon(widget::icon::from_name("view-more-symbolic"))
                .padding(4)
                .name(fl!("account-menu")),
            widget::text(fl!("account-menu")),
            widget::tooltip::Position::Bottom,
        )),
        menu::items(
            &HashMap::new(),
            vec![
                menu::Item::ButtonDisabled(
                    fl!("account-menu-rules"),
                    None,
                    MenuAction::Open(ContextPage::Accounts),
                ),
                menu::Item::Divider,
                menu::Item::Button(
                    fl!("account-menu-settings"),
                    None,
                    MenuAction::AccountSettings(account),
                ),
            ],
        ),
    )])
    .item_width(menu::ItemWidth::Uniform(240))
    .window_id_maybe(window_id)
    .on_surface_action(Message::MenuSurface)
    .into()
}

/// A folder row styled like COSMIC's navigation bar: the open folder and the
/// hovered one get a light background and the accent colour.
fn folder_style(active: bool) -> theme::Button {
    theme::Button::Custom {
        active: Box::new(move |_, theme| folder_appearance(theme, active, false)),
        disabled: Box::new(move |theme| folder_appearance(theme, active, false)),
        hovered: Box::new(move |_, theme| folder_appearance(theme, active, true)),
        pressed: Box::new(move |_, theme| folder_appearance(theme, active, true)),
    }
}

fn folder_appearance(theme: &cosmic::Theme, active: bool, hovered: bool) -> button::Style {
    let cosmic = theme.cosmic();
    let background = match (active, hovered) {
        (_, true) => Some(0.3),
        (true, false) => Some(0.2),
        (false, false) => None,
    }
    .map(|alpha| Background::Color(cosmic.palette.neutral_5.with_alpha(alpha).into()));
    let text = (active || hovered).then(|| Color::from(cosmic.accent_text_color()));
    button::Style {
        shadow_offset: cosmic::iced::Vector::ZERO,
        background,
        overlay: None,
        border_radius: cosmic.corner_radii.radius_s.into(),
        border_width: 0.0,
        border_color: Color::TRANSPARENT,
        outline_width: 0.0,
        outline_color: Color::TRANSPARENT,
        icon_color: text,
        text_color: text,
    }
}
