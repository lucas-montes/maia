//! The Settings screen's backend. Read-only.
//!
//! Everything is set in the host's NixOS configuration (`services.maia`),
//! rendered to `/etc/maia/config.json`, except the secrets, which are in the
//! hand-edited file it names (`secrets_file`). This shows what both say, and
//! for a secret only whether it is set.

use serde::Deserialize;
use serde_json::{json, Map, Value};

use maia_read::Config;

/// Envelope the webview reads, matching the other config-style commands.
#[derive(serde::Serialize)]
pub struct SettingsResult {
    success: bool,
    data: Option<Value>,
    error: Option<String>,
}

impl SettingsResult {
    fn ok(data: Value) -> Self {
        Self {
            success: true,
            data: Some(data),
            error: None,
        }
    }
    fn err(error: impl std::fmt::Display) -> Self {
        Self {
            success: false,
            data: None,
            error: Some(error.to_string()),
        }
    }
}

/// Read fresh rather than from [`Config::shared`], so the screen shows the
/// files as they are now, rebuilt or edited since the app opened.
fn load() -> Result<Config, String> {
    Config::load(None).map_err(|e| format!("{e:#}"))
}

/// The configuration, in the vocabulary of the module's options, so the screen
/// can name the option that sets each value.
fn effective(cfg: &Config) -> Value {
    let models: Map<String, Value> = cfg
        .models
        .iter()
        .map(|m| {
            (
                m.id.clone(),
                json!({
                    "provider": m.provider.as_str(),
                    "baseUrl": m.base_url.clone().unwrap_or_else(|| m.provider.default_base_url().to_string()),
                    "model": m.model,
                    "vision": m.vision,
                    "maxConcurrent": m.max_concurrent,
                    "requestsPerMinute": m.requests_per_minute,
                }),
            )
        })
        .collect();
    let path = |p: &std::path::Path| p.display().to_string();
    json!({
        "port": cfg.port(),
        "openFirewall": cfg.open_firewall,
        "baseCurrency": cfg.base_currency,
        "dataDir": cfg.db_path.parent().map(path),
        "database": path(&cfg.db_path),
        "mediaDir": path(&cfg.media_dir),
        "notesDir": cfg.notes_dir.as_deref().map(path),
        "archiveDir": path(&cfg.archive_dir),
        "statementsRoot": cfg.statements.dump.parent().map(path),
        "statementsIntakeDir": cfg.statements.intake.as_deref().map(path),
        "seedDir": cfg.seed_dir.as_deref().map(path),
        "trading212": {
            "enable": cfg.t212.enabled,
            "environment": cfg.t212.environment,
            "lookbackDays": cfg.t212.lookback_days,
        },
        "models": models,
        "tasks": {
            "receiptOcr": cfg.tasks.receipt_ocr,
            "receiptOcrBetter": cfg.tasks.receipt_ocr_better,
            "receiptMatching": cfg.tasks.receipt_matching,
            "statementExtraction": cfg.tasks.statement_extraction,
            "statementExtractionBetter": cfg.tasks.statement_extraction_better,
        },
        "receiptOcr": {
            "escalate": cfg.receipt_reading.escalate.as_str(),
            "minMissing": cfg.receipt_reading.min_missing,
        },
    })
}

/// Which secrets are set. Never their values.
fn secrets(cfg: &Config) -> Value {
    let models: Map<String, Value> = cfg
        .models
        .iter()
        .map(|m| (m.id.clone(), json!(!m.api_key.is_empty())))
        .collect();
    let google = cfg.mail.google.as_ref();
    json!({
        "syncApiKey": !cfg.api_key.is_empty(),
        "models": models,
        "trading212Key": !cfg.t212.api_key.is_empty(),
        "trading212Secret": !cfg.t212.api_secret.is_empty(),
        "googleClientId": google.is_some_and(|c| !c.client_id.trim().is_empty()),
        "googleClientSecret": google.and_then(|c| c.client_secret.as_deref()).is_some_and(|s| !s.trim().is_empty()),
        "microsoftClientId": cfg.mail.microsoft.as_ref().is_some_and(|c| !c.client_id.trim().is_empty()),
    })
}

#[tauri::command]
pub fn read_settings() -> SettingsResult {
    match load() {
        Ok(cfg) => SettingsResult::ok(json!({
            "secretsFile": cfg.secrets_file.display().to_string(),
            "effective": effective(&cfg),
            "secrets": secrets(&cfg),
        })),
        Err(e) => SettingsResult::err(e),
    }
}

// ---- Model test ----

#[derive(Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct ModelProbe {
    pub id: String,
}

/// Sends one tiny structured request to a configured model, with the key in
/// the secrets file, and reports how long it took or why it failed.
#[tauri::command]
pub async fn test_model(probe: ModelProbe) -> SettingsResult {
    let cfg = match load() {
        Ok(cfg) => cfg,
        Err(e) => return SettingsResult::err(e),
    };
    let Some(spec) = cfg.models.iter().find(|m| m.id == probe.id) else {
        return SettingsResult::err(format!("no model {} in the configuration", probe.id));
    };
    let model = ai::Model::from_spec(spec);
    let started = std::time::Instant::now();
    let answer = model
        .generate_json(
            "You are a connectivity check.".into(),
            "Answer with {\"ok\": true}.".into(),
            json!({ "type": "object", "properties": { "ok": { "type": "boolean" } }, "required": ["ok"] }),
        )
        .await;
    let latency_ms = started.elapsed().as_millis() as u64;
    match answer {
        Ok(Some(_)) => SettingsResult::ok(json!({ "ok": true, "latencyMs": latency_ms })),
        Ok(None) => SettingsResult::ok(json!({
            "ok": false, "latencyMs": latency_ms,
            "error": "it answered, but not with JSON — it may not support structured output",
        })),
        Err(e) => SettingsResult::ok(
            json!({ "ok": false, "latencyMs": latency_ms, "error": e.to_string() }),
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use maia_read::config::{File, Secrets};

    #[test]
    fn effective_speaks_the_module_vocabulary() {
        let file: File = serde_json::from_value(json!({
            "database": "/var/lib/maia/maia.db",
            "bind_addr": "0.0.0.0:3031",
            "open_firewall": true,
            "statements": { "root": "/home/u/.local/share/maia/statements", "intake_dir": "/home/u/in" },
            "models": { "flash": { "provider": "gemini", "model": "gemini-2.5-flash", "vision": true } },
            "tasks": { "receipt_ocr": ["flash"] }
        }))
        .unwrap();
        let e = effective(&Config::from_parts(file, Secrets::default()));
        assert_eq!(e["port"], 3031);
        assert_eq!(e["openFirewall"], true);
        assert_eq!(e["dataDir"], "/var/lib/maia");
        assert_eq!(e["statementsRoot"], "/home/u/.local/share/maia/statements");
        assert_eq!(e["statementsIntakeDir"], "/home/u/in");
        assert_eq!(
            e["models"]["flash"]["baseUrl"],
            "https://generativelanguage.googleapis.com/v1beta"
        );
        assert_eq!(e["tasks"]["receiptOcr"], json!(["flash"]));
    }

    #[test]
    fn secrets_are_reported_as_set_never_shown() {
        let file: File = serde_json::from_value(json!({
            "models": { "a": { "model": "x" }, "b": { "model": "y" } }
        }))
        .unwrap();
        let secrets: Secrets = serde_json::from_value(json!({
            "sync_api_key": "sync-value",
            "models": { "a": "ka" },
            "trading212": { "api_key": "tk" },
            "mail": { "google": { "client_id": "gid" } }
        }))
        .unwrap();
        let flags = secrets_flags(file, secrets);
        assert_eq!(flags["syncApiKey"], true);
        assert_eq!(flags["models"], json!({ "a": true, "b": false }));
        assert_eq!(flags["trading212Key"], true);
        assert_eq!(flags["trading212Secret"], false);
        assert_eq!(flags["googleClientId"], true);
        assert_eq!(flags["googleClientSecret"], false);
        assert_eq!(flags["microsoftClientId"], false);
        let text = flags.to_string();
        assert!(
            !text.contains("sync-value") && !text.contains("ka") && !text.contains("gid"),
            "values are never reported"
        );
    }

    fn secrets_flags(file: File, s: Secrets) -> Value {
        secrets(&Config::from_parts(file, s))
    }
}
