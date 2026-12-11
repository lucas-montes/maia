//! Signing in against a made-up provider on this machine.

use std::net::SocketAddr;

use axum::{
    Form, Json, Router,
    extract::State,
    http::StatusCode,
    routing::{get, post},
};
use serde_json::json;
use tokio::net::TcpListener;

use super::*;
use crate::{Config, server::create_router};

/// What the provider answers next, and the forms it was sent.
#[derive(Clone, Default)]
struct Fake(Arc<Mutex<FakeState>>);

#[derive(Default)]
struct FakeState {
    /// Status and body of the next token answers; then a plain good one.
    next: Vec<(u16, Value)>,
    asked: Vec<HashMap<String, String>>,
    revoked: Vec<String>,
    expires_in: u64,
}

async fn fake_token(
    State(fake): State<Fake>,
    Form(form): Form<HashMap<String, String>>,
) -> (StatusCode, Json<Value>) {
    let (status, body) = {
        let mut f = fake.0.lock().unwrap();
        f.asked.push(form);
        let n = f.asked.len();
        if f.next.is_empty() {
            let scope = format!(
                "{} {}",
                Provider::Google.scope(),
                Provider::Microsoft.scope()
            );
            let body = json!({ "access_token": format!("access-{n}"), "refresh_token": format!("refresh-{n}"),
                               "expires_in": f.expires_in, "scope": scope });
            (200, body)
        } else {
            f.next.remove(0)
        }
    };
    // Long enough for a second caller to arrive.
    tokio::time::sleep(Duration::from_millis(20)).await;
    (StatusCode::from_u16(status).unwrap(), Json(body))
}

struct Setup {
    app: AppState,
    fake: Fake,
    base: String,
    dir: PathBuf,
}

impl Drop for Setup {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

async fn serve(router: Router) -> SocketAddr {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(
            listener,
            router.into_make_service_with_connect_info::<SocketAddr>(),
        )
        .await
        .unwrap()
    });
    address
}

impl Setup {
    async fn new() -> Self {
        Self::with_clients(json!({ "google": { "client_id": "gid", "client_secret": "gsecret" },
                                   "microsoft": { "client_id": "mid", "client_secret": "never sent" } }))
        .await
    }

    async fn with_clients(clients: Value) -> Self {
        let fake = Fake::default();
        fake.0.lock().unwrap().expires_in = 3600;
        let provider = Router::new()
            .route("/token", post(fake_token))
            .route("/me", get(|| async { Json(json!({ "emailAddress": "Me@example.com", "mail": "me@example.com" })) }))
            .route(
                "/revoke",
                post(|State(fake): State<Fake>, Form(form): Form<HashMap<String, String>>| async move {
                    fake.0.lock().unwrap().revoked.push(form["token"].clone());
                }),
            )
            .with_state(fake.clone());
        let at = serve(provider).await;
        let endpoints = Provider::ALL
            .into_iter()
            .map(|p| {
                let e = Endpoints {
                    authorize: format!("http://{at}/authorize"),
                    token: format!("http://{at}/token"),
                    revoke: p.endpoints().revoke.map(|_| format!("http://{at}/revoke")),
                    whoami: format!("http://{at}/me"),
                };
                (p, e)
            })
            .collect();

        let dir = std::env::temp_dir().join(format!("maia-accounts-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let clients = serde_json::from_value(clients).unwrap();
        let mut app = AppState::new(
            Config::new(":memory:".into(), "key".into()),
            db::init_memory().unwrap(),
        );
        app.accounts = Arc::new(Accounts::with_endpoints(
            clients,
            dir.join("mail_tokens.json"),
            endpoints,
        ));
        let base = format!("http://{}", serve(create_router(app.clone())).await);
        Self {
            app,
            fake,
            base,
            dir,
        }
    }

    /// Asks maia for a sign-in and returns the parameters the browser would carry.
    async fn start(&self, provider: &str) -> HashMap<String, String> {
        let answer: Value = reqwest::Client::new()
            .post(format!("{}/mail-accounts/connect", self.base))
            .bearer_auth("key")
            .json(&json!({ "provider": provider }))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        let url = reqwest::Url::parse(answer["url"].as_str().unwrap()).unwrap();
        url.query_pairs().into_owned().collect()
    }

    /// The browser coming back, without a sync key.
    async fn come_back(&self, query: &[(&str, &str)]) -> (u16, String) {
        let url = format!("{}{CALLBACK_PATH}", self.base);
        let answer = reqwest::Client::new()
            .get(url)
            .query(query)
            .send()
            .await
            .unwrap();
        (answer.status().as_u16(), answer.text().await.unwrap())
    }

    async fn connect(&self, provider: &str) -> String {
        let sent = self.start(provider).await;
        let (status, page) = self
            .come_back(&[("state", &sent["state"]), ("code", "the-code")])
            .await;
        assert_eq!(status, 200, "{page}");
        self.accounts()
            .into_iter()
            .find(|a| a.provider == provider)
            .unwrap()
            .id
    }

    fn accounts(&self) -> Vec<maia_read::mail::Account> {
        maia_read::mail::accounts(&self.app.db.get().unwrap()).unwrap()
    }

    fn answer_next(&self, status: u16, body: Value) {
        self.fake.0.lock().unwrap().next.push((status, body));
    }

    fn asked(&self) -> Vec<HashMap<String, String>> {
        self.fake.0.lock().unwrap().asked.clone()
    }

    fn saved(&self, id: &str) -> Option<String> {
        self.app.accounts.tokens().unwrap().get(id).unwrap()
    }
}

#[tokio::test]
async fn a_sign_in_connects_the_account_once() {
    let s = Setup::new().await;
    let sent = s.start("google").await;
    assert_eq!(
        (sent["client_id"].as_str(), sent["access_type"].as_str()),
        ("gid", "offline")
    );
    assert!(sent["redirect_uri"].ends_with(CALLBACK_PATH));

    let back = [("state", sent["state"].as_str()), ("code", "the-code")];
    let (status, page) = s.come_back(&back).await;
    assert_eq!(status, 200);
    assert!(
        page.contains("Me@example.com is connected")
            && !page.contains("access-")
            && !page.contains("refresh-")
    );

    // The code was traded with the verifier of the challenge the browser carried.
    let traded = &s.asked()[0];
    let challenge = BASE64_URL_SAFE_NO_PAD.encode(Sha256::digest(&traded["code_verifier"]));
    assert_eq!(challenge, sent["code_challenge"]);
    assert_eq!(
        (traded["code"].as_str(), traded["client_secret"].as_str()),
        ("the-code", "gsecret")
    );
    assert_eq!(traded["redirect_uri"], sent["redirect_uri"]);

    // The same address again is refused, and so is one maia never gave out.
    assert_eq!(s.come_back(&back).await.0, 400);
    assert_eq!(
        s.come_back(&[("state", "made-up"), ("code", "x")]).await.0,
        400
    );
    assert_eq!(s.come_back(&[("code", "x")]).await.0, 400);
    assert_eq!((s.asked().len(), s.accounts().len()), (1, 1));
}

#[tokio::test]
async fn a_sign_in_left_too_long_is_refused() {
    let s = Setup::new().await;
    let sent = s.start("google").await;
    let Some(long_ago) = Instant::now().checked_sub(SIGN_IN_TIME) else {
        return;
    };
    s.app
        .accounts
        .pending
        .lock()
        .unwrap()
        .get_mut(&sent["state"])
        .unwrap()
        .started = long_ago;
    assert_eq!(
        s.come_back(&[("state", &sent["state"]), ("code", "x")])
            .await
            .0,
        400
    );
    assert!(s.asked().is_empty());
}

#[tokio::test]
async fn a_refused_or_partial_sign_in_connects_nothing() {
    let s = Setup::new().await;
    let sent = s.start("microsoft").await;
    let (status, page) = s
        .come_back(&[("state", &sent["state"]), ("error", "access_denied")])
        .await;
    assert!(
        status == 400 && page.contains("did not give maia access"),
        "{page}"
    );

    let sent = s.start("google").await;
    let some =
        json!({ "access_token": "a", "refresh_token": "r", "expires_in": 9, "scope": "openid" });
    s.answer_next(200, some);
    let (status, page) = s
        .come_back(&[("state", &sent["state"]), ("code", "x")])
        .await;
    assert!(status == 400 && page.contains("every permission"), "{page}");

    let sent = s.start("google").await;
    s.answer_next(400, json!({ "error": "<b>bad</b>" }));
    let (status, page) = s
        .come_back(&[("state", &sent["state"]), ("code", "x")])
        .await;
    assert!(status == 400 && !page.contains("<b>"), "{page}");
    assert!(s.accounts().is_empty() && !s.dir.join("mail_tokens.json").exists());
}

#[tokio::test]
async fn an_access_token_is_kept_until_it_is_about_to_end() {
    let s = Setup::new().await;
    let id = s.connect("microsoft").await;
    assert_eq!(access_token(&s.app, &id).await.unwrap(), "access-1");
    assert_eq!(s.asked().len(), 1);
    assert!(
        !s.asked()[0].contains_key("client_secret"),
        "Microsoft refuses one from a desktop app"
    );
}

#[tokio::test]
async fn two_callers_share_one_refresh_and_the_new_refresh_token_is_saved() {
    let s = Setup::new().await;
    s.fake.0.lock().unwrap().expires_in = 60;
    let id = s.connect("microsoft").await;
    s.fake.0.lock().unwrap().expires_in = 3600;
    let (a, b) = tokio::join!(access_token(&s.app, &id), access_token(&s.app, &id));
    assert_eq!(
        (a.unwrap().as_str(), b.unwrap().as_str()),
        ("access-2", "access-2")
    );
    assert_eq!(s.asked().len(), 2);
    assert_eq!(s.asked()[1]["refresh_token"], "refresh-1");
    assert_eq!(s.saved(&id).as_deref(), Some("refresh-2"));
}

#[tokio::test]
async fn a_refresh_without_a_new_refresh_token_keeps_the_old_one() {
    let s = Setup::new().await;
    s.fake.0.lock().unwrap().expires_in = 0;
    let id = s.connect("google").await;
    s.answer_next(200, json!({ "access_token": "fresh", "expires_in": 3600 }));
    assert_eq!(access_token(&s.app, &id).await.unwrap(), "fresh");
    assert_eq!(s.saved(&id).as_deref(), Some("refresh-1"));
}

#[tokio::test]
async fn a_dead_sign_in_asks_to_reconnect_and_a_bad_day_does_not() {
    let s = Setup::new().await;
    s.fake.0.lock().unwrap().expires_in = 0;
    let id = s.connect("google").await;
    s.answer_next(503, json!({ "error": "invalid_grant" }));
    assert!(matches!(
        access_token(&s.app, &id).await,
        Err(TokenError::Other(_))
    ));
    assert_eq!(s.accounts()[0].status, "connected");

    s.answer_next(400, json!({ "error": "invalid_grant" }));
    assert!(matches!(
        access_token(&s.app, &id).await,
        Err(TokenError::Reconnect)
    ));
    assert_eq!(s.accounts()[0].status, "reconnect");

    // Signing in again mends the same account.
    assert_eq!(s.connect("google").await, id);
    assert_eq!(
        (s.accounts().len(), s.accounts()[0].status.as_str()),
        (1, "connected")
    );
}

#[tokio::test]
async fn disconnecting_forgets_the_token_and_deletes_the_events() {
    let s = Setup::new().await;
    let id = s.connect("google").await;
    s.app
        .db
        .get()
        .unwrap()
        .execute_batch(&format!(
            "INSERT INTO tasks (id, date, title, done, carry_over, sort_order, created_at, updated_at)
                VALUES ('event', 1, 'Standup', 0, 0, 0, 1, 1), ('own', 1, 'Own', 0, 0, 0, 1, 1);
             INSERT INTO task_events VALUES ('event', '{id}', 'e', 1);"
        ))
        .unwrap();
    let remove = || {
        reqwest::Client::new()
            .delete(format!("{}/mail-accounts/{id}", s.base))
            .bearer_auth("key")
            .send()
    };
    assert_eq!(remove().await.unwrap().status(), 200);
    assert!(s.accounts().is_empty());
    assert_eq!(s.saved(&id), None);
    assert_eq!(s.fake.0.lock().unwrap().revoked, ["refresh-1"]);
    let gone: Vec<String> = {
        let conn = s.app.db.get().unwrap();
        let mut stmt = conn
            .prepare("SELECT id FROM tasks WHERE deleted_at IS NOT NULL")
            .unwrap();
        stmt.query_map([], |r| r.get(0))
            .unwrap()
            .map(Result::unwrap)
            .collect()
    };
    assert_eq!(gone, ["event"]);
    assert_eq!(remove().await.unwrap().status(), 404);
}

#[cfg(unix)]
#[tokio::test]
async fn the_token_file_is_private_and_a_broken_one_is_left_alone() {
    use std::os::unix::fs::PermissionsExt;
    let s = Setup::new().await;
    let id = s.connect("google").await;
    let path = s.dir.join("mail_tokens.json");
    assert_eq!(
        std::fs::metadata(&path).unwrap().permissions().mode() & 0o777,
        0o600
    );

    std::fs::write(&path, "{ \"secret").unwrap();
    let error = s
        .app
        .accounts
        .tokens()
        .unwrap()
        .set(&id, "new")
        .unwrap_err();
    assert!(!format!("{error:#}").contains("secret"));
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "{ \"secret");
}

#[tokio::test]
async fn the_key_is_needed_and_the_network_is_kept_out() {
    use axum::extract::ConnectInfo;
    let s = Setup::new().await;
    let list = reqwest::get(format!("{}/mail-accounts", s.base))
        .await
        .unwrap();
    assert_eq!(list.status(), 401);

    // The same routes, asked by another machine that has the key.
    let peer: SocketAddr = "192.168.1.20:5000".parse().unwrap();
    let router = create_router(s.app.clone()).layer(axum::Extension(ConnectInfo(peer)));
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    let client = reqwest::Client::new();
    for path in ["/mail-accounts", CALLBACK_PATH] {
        let answer = client
            .get(format!("{base}{path}"))
            .bearer_auth("key")
            .send()
            .await
            .unwrap();
        assert_eq!(answer.status(), 403, "{path}");
    }
    let tasks = client
        .get(format!("{base}/tasks"))
        .bearer_auth("key")
        .send()
        .await
        .unwrap();
    assert_eq!(tasks.status(), 200, "the phone's routes are untouched");
}

#[tokio::test]
async fn without_a_client_id_there_is_nothing_to_open() {
    let s = Setup::with_clients(json!({})).await;
    let client = reqwest::Client::new();
    let answer = client
        .post(format!("{}/mail-accounts/connect", s.base))
        .bearer_auth("key")
        .json(&json!({ "provider": "google" }))
        .send()
        .await
        .unwrap();
    assert_eq!(answer.status(), 409);
    let list: Value = client
        .get(format!("{}/mail-accounts", s.base))
        .bearer_auth("key")
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(
        list["ready"],
        json!({ "google": false, "microsoft": false })
    );
}
