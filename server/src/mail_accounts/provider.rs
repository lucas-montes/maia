//! What differs between Google and Microsoft when signing in.

use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Provider {
    Google,
    Microsoft,
}

/// Where a provider answers. Only tests use other addresses.
#[derive(Clone, Debug)]
pub struct Endpoints {
    pub authorize: String,
    pub token: String,
    /// Microsoft has none: its access ends when the token is forgotten, or from
    /// the account's own page.
    pub revoke: Option<String>,
    /// Says whose mailbox the sign-in was for.
    pub whoami: String,
}

impl Provider {
    pub const ALL: [Self; 2] = [Self::Google, Self::Microsoft];

    /// As stored in `mail_accounts.provider`.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Google => "google",
            Self::Microsoft => "microsoft",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|p| p.as_str() == text)
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Google => "Google",
            Self::Microsoft => "Microsoft",
        }
    }

    pub fn endpoints(self) -> Endpoints {
        match self {
            Self::Google => Endpoints {
                authorize: "https://accounts.google.com/o/oauth2/v2/auth".into(),
                token: "https://oauth2.googleapis.com/token".into(),
                revoke: Some("https://oauth2.googleapis.com/revoke".into()),
                whoami: "https://gmail.googleapis.com/gmail/v1/users/me/profile".into(),
            },
            Self::Microsoft => Endpoints {
                authorize: "https://login.microsoftonline.com/common/oauth2/v2.0/authorize".into(),
                token: "https://login.microsoftonline.com/common/oauth2/v2.0/token".into(),
                revoke: None,
                whoami: "https://graph.microsoft.com/v1.0/me?$select=mail,userPrincipalName".into(),
            },
        }
    }

    /// What maia cannot work without. Calendars are only read. Neither list
    /// asks to send mail, though Google's `gmail.modify` includes it.
    pub fn needed_scopes(self) -> &'static [&'static str] {
        match self {
            Self::Google => &[
                "https://www.googleapis.com/auth/gmail.modify",
                "https://www.googleapis.com/auth/calendar.events.readonly",
            ],
            Self::Microsoft => &[
                "Mail.ReadWrite",
                "Calendars.Read",
                "MailboxSettings.ReadWrite",
                "User.Read",
            ],
        }
    }

    pub fn scope(self) -> String {
        let mut scopes = self.needed_scopes().to_vec();
        if self == Self::Microsoft {
            // Google asks for a refresh token with `access_type` instead.
            scopes.push("offline_access");
        }
        scopes.join(" ")
    }

    pub fn authorize_extras(self) -> &'static [(&'static str, &'static str)] {
        match self {
            // Without `consent` Google leaves the refresh token out the second time.
            Self::Google => &[
                ("access_type", "offline"),
                ("prompt", "consent select_account"),
            ],
            Self::Microsoft => &[("response_mode", "query"), ("prompt", "select_account")],
        }
    }

    /// Both accept any port, but Google only documents the address and
    /// Microsoft only ignores the port of the name.
    pub fn redirect_uri(self, port: u16) -> String {
        let host = match self {
            Self::Google => "127.0.0.1",
            Self::Microsoft => "localhost",
        };
        format!("http://{host}:{port}{}", super::CALLBACK_PATH)
    }

    /// Whether `granted`, from a token answer, covers what maia needs: Google's
    /// consent page lets each permission be left out.
    pub fn covers(self, granted: &str) -> bool {
        // Microsoft may answer with `https://graph.microsoft.com/Mail.ReadWrite`.
        let last = |s: &str| s.rsplit('/').next().unwrap_or(s).to_lowercase();
        let granted: Vec<String> = granted.split_whitespace().map(last).collect();
        self.needed_scopes()
            .iter()
            .all(|s| granted.contains(&last(s)))
    }

    /// The address in a `whoami` answer.
    pub fn address(self, body: &Value) -> Option<String> {
        let field = |name: &str| {
            body.get(name)?
                .as_str()
                .map(str::trim)
                .filter(|a| a.contains('@'))
                .map(str::to_owned)
        };
        match self {
            Self::Google => field("emailAddress"),
            Self::Microsoft => field("mail").or_else(|| field("userPrincipalName")),
        }
    }
}

/// maia's own registration with a provider, from the secrets file:
/// `mail.google.{client_id, client_secret}` and `mail.microsoft.client_id`.
#[derive(Clone)]
pub struct Client {
    pub id: String,
    /// Google gives one even to a desktop app; Microsoft refuses one from it.
    pub secret: Option<String>,
}

impl Client {
    pub fn from_secrets(
        secrets: &maia_read::config::MailSecrets,
        provider: Provider,
    ) -> Option<Self> {
        let client = match provider {
            Provider::Google => secrets.google.as_ref(),
            Provider::Microsoft => secrets.microsoft.as_ref(),
        }?;
        let text = |v: &str| Some(v.trim()).filter(|v| !v.is_empty()).map(str::to_owned);
        Some(Self {
            id: text(&client.client_id)?,
            secret: if provider == Provider::Google {
                client.client_secret.as_deref().and_then(text)
            } else {
                None
            },
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_permission_left_out_is_noticed() {
        let all = Provider::Google.scope();
        assert!(Provider::Google.covers(&all));
        assert!(!Provider::Google.covers("https://www.googleapis.com/auth/gmail.modify"));
        assert!(Provider::Microsoft.covers(
            "https://graph.microsoft.com/mail.readwrite Calendars.Read MailboxSettings.ReadWrite User.Read openid"
        ));
        assert!(
            !Provider::Microsoft
                .covers("Mail.Read Calendars.Read MailboxSettings.ReadWrite User.Read")
        );
    }

    #[test]
    fn nothing_asks_to_send_mail_or_write_calendars() {
        for provider in Provider::ALL {
            let scope = provider.scope().to_lowercase();
            assert!(
                !scope.contains("send") && !scope.contains("calendars.readwrite"),
                "{scope}"
            );
        }
    }

    #[test]
    fn a_personal_microsoft_account_may_have_no_mail_field() {
        let me = json!({ "mail": null, "userPrincipalName": "me@example.com" });
        assert_eq!(
            Provider::Microsoft.address(&me).as_deref(),
            Some("me@example.com")
        );
        assert_eq!(Provider::Google.address(&me), None);
    }
}
