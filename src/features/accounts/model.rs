// SPDX-License-Identifier: GPL-3.0-only

use accounts::{ImapSmtpSettings, SecretString};
use lettre::Address;
use std::fmt;
use url::Host;
use uuid::Uuid;

use super::Error;

#[derive(Clone, Debug)]
pub struct Account {
    pub id: Uuid,
    pub email: String,
    pub username: String,
    pub imap_host: String,
    pub imap_port: u16,
    pub online: bool,
    pub microsoft_graph: bool,
}

#[derive(Clone, Default)]
pub struct Password(pub String);

impl fmt::Debug for Password {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("Password([redacted])")
    }
}

/// Host-side state for the shared Accounts custom mail form.
#[derive(Clone, Debug, Default)]
pub struct MailForm {
    pub email: String,
    pub username: String,
    pub imap_host: String,
    pub imap_port: String,
    pub smtp_host: String,
    pub smtp_port: String,
    pub smtp_starttls: bool,
    pub password: Password,
}

impl MailForm {
    pub fn new() -> Self {
        Self {
            imap_port: "993".into(),
            smtp_port: "587".into(),
            smtp_starttls: true,
            ..Self::default()
        }
    }

    /// A form holding a saved custom IMAP/SMTP account's details, for
    /// editing. The password is left empty: an empty password keeps the
    /// saved one.
    pub fn editing(account: &accounts::Account) -> Option<Self> {
        let accounts::Endpoint::ImapSmtp(settings) = &account.endpoint else {
            return None;
        };
        (account.provider == accounts::Provider::CustomImapSmtp).then(|| Self {
            email: account.email_or_identity().to_owned(),
            username: account.username.clone(),
            imap_host: settings.imap_host.clone(),
            imap_port: settings.imap_port.to_string(),
            smtp_host: settings.smtp_host.clone(),
            smtp_port: settings.smtp_port.to_string(),
            smtp_starttls: settings.smtp_starttls,
            password: Password::default(),
        })
    }

    /// Checks an edited account: the username is required, and the password
    /// is `None` when left empty, to keep the saved one.
    pub fn validate_edit(
        &self,
    ) -> Result<(ImapSmtpSettings, String, Option<SecretString>), Error> {
        let username = self.username.trim();
        if username.is_empty() || username.contains(['\r', '\n', '\0']) {
            return Err(Error::Username);
        }
        if self.password.0.contains(['\r', '\n', '\0']) {
            return Err(Error::Password);
        }
        Ok((
            ImapSmtpSettings {
                imap_host: host(&self.imap_host).ok_or(Error::ImapSettings)?,
                imap_port: port(&self.imap_port).ok_or(Error::ImapSettings)?,
                imap_tls: true,
                smtp_host: host(&self.smtp_host).ok_or(Error::SmtpSettings)?,
                smtp_port: port(&self.smtp_port).ok_or(Error::SmtpSettings)?,
                smtp_starttls: self.smtp_starttls,
            },
            username.to_owned(),
            (!self.password.0.is_empty()).then(|| SecretString::new(self.password.0.clone())),
        ))
    }

    pub fn validate(&self) -> Result<(ImapSmtpSettings, String, SecretString), Error> {
        let email = self.email.trim();
        email.parse::<Address>().map_err(|_| Error::Email)?;

        let username = self.username.trim();
        if username.contains(['\r', '\n', '\0']) {
            return Err(Error::Username);
        }
        if self.password.0.contains(['\r', '\n', '\0']) {
            return Err(Error::Password);
        }

        Ok((
            ImapSmtpSettings {
                imap_host: host(&self.imap_host).ok_or(Error::ImapSettings)?,
                imap_port: port(&self.imap_port).ok_or(Error::ImapSettings)?,
                imap_tls: true,
                smtp_host: host(&self.smtp_host).ok_or(Error::SmtpSettings)?,
                smtp_port: port(&self.smtp_port).ok_or(Error::SmtpSettings)?,
                smtp_starttls: self.smtp_starttls,
            },
            if username.is_empty() {
                email.to_owned()
            } else {
                username.to_owned()
            },
            SecretString::new(self.password.0.clone()),
        ))
    }
}

fn host(value: &str) -> Option<String> {
    let value = value.trim();
    if value.is_empty() || value.contains(['/', '\\', '@', '?', '#', '%']) {
        return None;
    }
    match Host::parse(value).ok()? {
        Host::Domain(host) => Some(host),
        Host::Ipv4(address) => Some(address.to_string()),
        Host::Ipv6(address) => Some(address.to_string()),
    }
}

fn port(value: &str) -> Option<u16> {
    value.trim().parse().ok().filter(|&value| value != 0)
}
