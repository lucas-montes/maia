//! Signing in to Outlook and Gmail accounts, and keeping them signed in.
//!
//! The desktop asks for a sign-in address ([`Accounts::start`]) and opens it in
//! the browser. The provider sends the browser back to [`CALLBACK_PATH`] with a
//! code, which [`finish`] trades for tokens. From then on [`access_token`] is
//! how the rest of the server gets to the account. No token leaves the server.

pub mod provider;
mod tokens;

use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use anyhow::{Context, anyhow, bail};
use base64::{Engine, prelude::BASE64_URL_SAFE_NO_PAD};
use rusqlite::{OptionalExtension, Transaction, TransactionBehavior, params};
use serde::Deserialize;
use serde_json::Value;
use sha2::{Digest, Sha256};

use crate::{db, server::AppState};
use maia_read::config::MailSecrets;
use provider::{Client, Endpoints, Provider};
use tokens::TokenFile;

/// Registered with Microsoft, so it cannot change on its own.
pub const CALLBACK_PATH: &str = "/accounts/callback";

/// How long the user has to get through the provider's pages.
const SIGN_IN_TIME: Duration = Duration::from_secs(10 * 60);

/// An access token this close to its end is renewed rather than used.
const RENEW_BEFORE: Duration = Duration::from_secs(2 * 60);

pub struct Accounts {
    /// maia's registrations, from the secrets file.
    clients: MailSecrets,
    tokens: TokenFile,
    endpoints: HashMap<Provider, Endpoints>,
    /// Sign-ins under way, by their `state`.
    pending: Mutex<HashMap<String, Pending>>,
    /// One per account, held while its tokens change: two refreshes at once
    /// would each spend the other's refresh token.
    slots: Mutex<HashMap<String, Slot>>,
}

type Slot = Arc<tokio::sync::Mutex<Option<Access>>>;

struct Access {
    token: String,
    expires: Instant,
}

struct Pending {
    provider: Provider,
    verifier: String,
    redirect_uri: String,
    client: Client,
    started: Instant,
}

/// Why there is no access token.
#[derive(Debug, thiserror::Error)]
pub enum TokenError {
    /// The provider no longer accepts the sign-in. The account now says so.
    #[error("the account has to be connected again")]
    Reconnect,
    /// Anything that may pass: no network, a provider having a bad day.
    #[error(transparent)]
    Other(#[from] anyhow::Error),
}

#[derive(Deserialize)]
struct TokenAnswer {
    access_token: String,
    expires_in: u64,
    refresh_token: Option<String>,
    #[serde(default)]
    scope: String,
}

impl Accounts {
    pub fn new(clients: MailSecrets, tokens: PathBuf) -> Self {
        Self::with_endpoints(
            clients,
            tokens,
            Provider::ALL
                .into_iter()
                .map(|p| (p, p.endpoints()))
                .collect(),
        )
    }

    pub fn with_endpoints(
        clients: MailSecrets,
        tokens: PathBuf,
        endpoints: HashMap<Provider, Endpoints>,
    ) -> Self {
        Self {
            clients,
            tokens: TokenFile::new(tokens),
            endpoints,
            pending: Mutex::default(),
            slots: Mutex::default(),
        }
    }

    pub fn client(&self, provider: Provider) -> Option<Client> {
        Client::from_secrets(&self.clients, provider)
    }

    fn tokens(&self) -> anyhow::Result<&TokenFile> {
        Ok(&self.tokens)
    }

    fn slot(&self, account: &str) -> Slot {
        self.slots
            .lock()
            .unwrap()
            .entry(account.to_string())
            .or_default()
            .clone()
    }

    /// The address to open in the browser. `None` when maia has no client id
    /// for this provider.
    pub fn start(&self, provider: Provider, port: u16) -> anyhow::Result<Option<String>> {
        let Some(client) = self.client(provider) else {
            return Ok(None);
        };
        self.tokens()?;
        let (state, verifier) = (random(), random());
        let redirect_uri = provider.redirect_uri(port);
        let challenge = BASE64_URL_SAFE_NO_PAD.encode(Sha256::digest(&verifier));
        let mut url = reqwest::Url::parse(&self.endpoints[&provider].authorize)?;
        url.query_pairs_mut()
            .append_pair("client_id", &client.id)
            .append_pair("response_type", "code")
            .append_pair("redirect_uri", &redirect_uri)
            .append_pair("scope", &provider.scope())
            .append_pair("state", &state)
            .append_pair("code_challenge", &challenge)
            .append_pair("code_challenge_method", "S256")
            .extend_pairs(provider.authorize_extras());

        let mut pending = self.pending.lock().unwrap();
        pending.retain(|_, p| p.started.elapsed() < SIGN_IN_TIME);
        pending.insert(
            state,
            Pending {
                provider,
                verifier,
                redirect_uri,
                client,
                started: Instant::now(),
            },
        );
        Ok(Some(url.into()))
    }

    /// The sign-in `state` belongs to, which can be taken once.
    fn take(&self, state: &str) -> Option<Pending> {
        let pending = self.pending.lock().unwrap().remove(state)?;
        (pending.started.elapsed() < SIGN_IN_TIME).then_some(pending)
    }
}

/// 244 random bits, in characters a URL and a PKCE verifier may hold.
fn random() -> String {
    format!(
        "{}{}",
        uuid::Uuid::new_v4().simple(),
        uuid::Uuid::new_v4().simple()
    )
}

/// What the provider sends the browser back with.
#[derive(Deserialize)]
pub struct Callback {
    #[serde(default)]
    state: String,
    code: Option<String>,
    error: Option<String>,
}

/// Ends a sign-in. Returns the address that is now connected, or what to tell
/// the user.
pub async fn finish(app: &AppState, callback: Callback) -> Result<String, String> {
    let Some(pending) = app.accounts.take(&callback.state) else {
        return Err("This sign-in has expired or was already used.".into());
    };
    let name = pending.provider.name();
    let code = match (callback.code, callback.error.as_deref()) {
        (Some(code), None) => code,
        (_, Some("access_denied")) => {
            return Err(format!(
                "You did not give maia access to the {name} account."
            ));
        }
        (_, error) => {
            tracing::warn!(provider = name, error, "sign-in refused");
            return Err(format!("{name} refused the sign-in."));
        }
    };
    connect(app, pending, &code).await.map_err(|e| {
        tracing::warn!(provider = name, error = format!("{e:#}"), "sign-in failed");
        format!("{e}")
    })
}

async fn connect(app: &AppState, pending: Pending, code: &str) -> anyhow::Result<String> {
    let Pending {
        provider,
        verifier,
        redirect_uri,
        client,
        ..
    } = pending;
    let name = provider.name();
    let form = [
        ("grant_type", "authorization_code"),
        ("code", code),
        ("redirect_uri", &redirect_uri),
        ("code_verifier", &verifier),
    ];
    let answer = match ask_for_token(app, provider, &client, &form).await? {
        Ok(answer) => answer,
        Err(refusal) => {
            return Err(anyhow!(refusal).context(format!("{name} did not accept the sign-in.")));
        }
    };
    if !provider.covers(&answer.scope) {
        bail!("maia needs every permission {name} lists. Connect again and leave them all ticked.");
    }
    let refresh = answer
        .refresh_token
        .with_context(|| format!("{name} did not give lasting access."))?;

    let endpoints = &app.accounts.endpoints[&provider];
    let who = app
        .http
        .get(&endpoints.whoami)
        .bearer_auth(&answer.access_token)
        .send()
        .await;
    let who = match who.and_then(|r| r.error_for_status()) {
        Ok(r) => r.json::<Value>().await,
        Err(e) => Err(e),
    }
    .with_context(|| format!("{name} did not say which account this is. Is its API turned on?"))?;
    let address = provider
        .address(&who)
        .with_context(|| format!("This {name} account has no mail address."))?;

    let existing: Option<String> = app
        .db
        .get()?
        .query_row(
            "SELECT id FROM mail_accounts WHERE provider = ?1 AND address = ?2",
            params![provider.as_str(), address],
            |r| r.get(0),
        )
        .optional()?;
    let id = existing.unwrap_or_else(|| uuid::Uuid::now_v7().to_string());
    let slot = app.accounts.slot(&id);
    let mut access = slot.lock().await;
    app.accounts
        .tokens()?
        .set(&id, &refresh)
        .context("The sign-in could not be saved.")?;
    let now = db::server_time_ms();
    app.db.get()?.execute(
        "INSERT INTO mail_accounts (id, provider, address, created_at, updated_at) VALUES (?1, ?2, ?3, ?4, ?4) \
         ON CONFLICT (provider, address) DO UPDATE SET status = 'connected', last_error = NULL, updated_at = ?4",
        params![id, provider.as_str(), address, now],
    )?;
    *access = Some(Access::new(answer.access_token, answer.expires_in));
    tracing::info!(provider = name, account = %id, "mail account connected");
    Ok(address)
}

impl Access {
    fn new(token: String, expires_in: u64) -> Self {
        Self {
            token,
            expires: Instant::now() + Duration::from_secs(expires_in),
        }
    }

    fn lasts(&self) -> bool {
        self.expires.saturating_duration_since(Instant::now()) > RENEW_BEFORE
    }
}

/// A token for the account's API, renewed when it is about to end.
pub async fn access_token(app: &AppState, account: &str) -> Result<String, TokenError> {
    let slot = app.accounts.slot(account);
    let mut access = slot.lock().await;
    if let Some(access) = access.as_ref().filter(|a| a.lasts()) {
        return Ok(access.token.clone());
    }
    *access = None;

    let provider: Option<String> = app
        .db
        .get()
        .map_err(anyhow::Error::from)?
        .query_row(
            "SELECT provider FROM mail_accounts WHERE id = ?1",
            params![account],
            |r| r.get(0),
        )
        .optional()
        .map_err(anyhow::Error::from)?;
    let provider = provider
        .as_deref()
        .and_then(Provider::parse)
        .context("no such mail account")?;
    let client = app
        .accounts
        .client(provider)
        .with_context(|| format!("maia has no client id for {}", provider.name()))?;
    let tokens = app.accounts.tokens()?;
    let Some(refresh) = tokens.get(account)? else {
        return Err(reconnect(app, account, "no saved sign-in")?);
    };

    let form = [
        ("grant_type", "refresh_token"),
        ("refresh_token", refresh.as_str()),
    ];
    let answer = match ask_for_token(app, provider, &client, &form).await? {
        Ok(answer) => answer,
        Err(refusal) if refusal.ends_the_sign_in() => {
            return Err(reconnect(app, account, &refusal.error)?);
        }
        Err(refusal) => return Err(TokenError::Other(refusal.into())),
    };
    // Microsoft sends a new one each time, and the old one stops working.
    if let Some(renewed) = answer.refresh_token.filter(|t| *t != refresh) {
        tokens.set(account, &renewed)?;
    }
    let token = answer.access_token.clone();
    *access = Some(Access::new(answer.access_token, answer.expires_in));
    Ok(token)
}

/// Marks the account as signed out, for the desktop to show.
fn reconnect(app: &AppState, account: &str, why: &str) -> anyhow::Result<TokenError> {
    tracing::warn!(account, why, "mail account has to be connected again");
    app.db.get()?.execute(
        "UPDATE mail_accounts SET status = 'reconnect', updated_at = ?2 WHERE id = ?1",
        params![account, db::server_time_ms()],
    )?;
    Ok(TokenError::Reconnect)
}

/// The provider's `error` code. Its description is left out: it can be a page
/// long and is written for developers.
#[derive(Debug, thiserror::Error)]
#[error("token request refused: {error}")]
struct Refusal {
    error: String,
}

impl Refusal {
    /// Trying again with the same refresh token cannot work.
    fn ends_the_sign_in(&self) -> bool {
        // `unauthorized_client`: the token was given to another client id.
        [
            "invalid_grant",
            "interaction_required",
            "consent_required",
            "unauthorized_client",
        ]
        .contains(&self.error.as_str())
    }
}

/// The outer error is one that may pass, the inner one the provider's answer.
async fn ask_for_token(
    app: &AppState,
    provider: Provider,
    client: &Client,
    form: &[(&str, &str)],
) -> anyhow::Result<Result<TokenAnswer, Refusal>> {
    let name = provider.name();
    let mut form = form.to_vec();
    form.push(("client_id", &client.id));
    if let Some(secret) = &client.secret {
        form.push(("client_secret", secret));
    }
    let response = app
        .http
        .post(&app.accounts.endpoints[&provider].token)
        .form(&form)
        .send()
        .await
        .with_context(|| format!("{name} could not be reached."))?;
    let status = response.status();
    let body = response
        .bytes()
        .await
        .with_context(|| format!("{name} could not be reached."))?;
    if status.is_success() {
        // Without the parse error, which can quote a token.
        return serde_json::from_slice(&body)
            .map(Ok)
            .map_err(|_| anyhow!("{name} gave an unexpected answer."));
    }
    let error = serde_json::from_slice::<Value>(&body)
        .ok()
        .and_then(|b| b.get("error")?.as_str().map(str::to_owned));
    match error {
        Some(error) if status.is_client_error() => Ok(Err(Refusal { error })),
        _ => bail!("{name} answered {status}."),
    }
}

/// Forgets an account: its sign-in, its mail, and the tasks its events became.
/// False when there is no such account.
pub async fn disconnect(app: &AppState, account: &str) -> anyhow::Result<bool> {
    // Waits for a refresh under way, which would save a token again.
    let slot = app.accounts.slot(account);
    let mut access = slot.lock().await;
    let provider: Option<String> = app
        .db
        .get()?
        .query_row(
            "SELECT provider FROM mail_accounts WHERE id = ?1",
            params![account],
            |r| r.get(0),
        )
        .optional()?;
    let Some(provider) = provider else {
        app.accounts.slots.lock().unwrap().remove(account);
        return Ok(false);
    };

    // The token first: if the rest fails the account is still listed, and
    // disconnecting it can be tried again.
    let tokens = app.accounts.tokens()?;
    let refresh = tokens.get(account)?;
    tokens.remove(account)?;
    *access = None;
    {
        let conn = app.db.get()?;
        let tx = Transaction::new_unchecked(&conn, TransactionBehavior::Immediate)?;
        crate::handlers::tasks::delete_events_of(&tx, account)?;
        tx.execute("DELETE FROM mail_accounts WHERE id = ?1", params![account])?;
        tx.commit()?;
    }
    app.accounts.slots.lock().unwrap().remove(account);

    // A courtesy: without the token maia has no access either way.
    let revoke =
        Provider::parse(&provider).and_then(|p| app.accounts.endpoints[&p].revoke.as_ref());
    if let (Some(url), Some(token)) = (revoke, refresh) {
        let answer = app.http.post(url).form(&[("token", token)]).send().await;
        if let Err(error) = answer.and_then(|r| r.error_for_status()) {
            tracing::warn!(account, %error, "the provider did not confirm the sign-out");
        }
    }
    Ok(true)
}

#[cfg(test)]
mod tests;
