//! The phones that get messages, in the file that Paseo uses, and the service that reaches them.

use std::path::{Path, PathBuf};

use futures_util::future::join_all;
use jiff::Timestamp;
use paseo_core::pushes::{Message, Phone, Phones, Preferences, from_address};
use serde::Deserialize;
use serde_json::{Value, json};
use url::Url;

use super::files;
use super::opencode::http::Api;

/// The service that Paseo's app uses. It passes messages on to Apple and Google.
const SERVICE: &str = "https://exp.host/--/api/v2/push/send";
/// The most messages that it takes at once.
const AT_ONCE: usize = 100;
/// What it says about an address that will never work again.
const GONE: [&str; 2] = ["DeviceNotRegistered", "InvalidCredentials"];

pub struct PhoneFile(PathBuf);

impl PhoneFile {
    pub fn new(home: &Path) -> Self {
        Self(home.join("push-tokens.json"))
    }

    /// What was saved. Entries that make no sense are left out, as in Paseo.
    pub fn load(&self, now: i64) -> anyhow::Result<Phones> {
        let Some(text) = files::read_optional(&self.0)? else {
            return Ok(Phones::default());
        };
        files::private_file(&self.0)?;
        let saved: Value = serde_json::from_str(&text)?;
        let list = |name: &str| saved.get(name).and_then(Value::as_array).into_iter();
        let phones = Phones::new(list("subscriptions").flatten().filter_map(read));
        let old: Vec<Phone> = list("tokens")
            .flatten()
            .filter_map(|token| from_address(token.as_str()?, &phones, now))
            .collect();
        if old.is_empty() {
            return Ok(phones);
        }
        let phones = Phones::new(phones.all().iter().cloned().chain(old));
        self.save(&phones)?;
        Ok(phones)
    }

    pub fn save(&self, phones: &Phones) -> anyhow::Result<()> {
        let phones: anyhow::Result<Vec<Value>> = phones.all().iter().map(write).collect();
        let saved = json!({ "subscriptions": phones? });
        Ok(files::write_private(&self.0, format!("{saved:#}\n"))?)
    }
}

fn read(saved: &Value) -> Option<Phone> {
    let token = saved.get("token")?.as_str()?.trim();
    let expires_at: Timestamp = saved.get("expiresAt")?.as_str()?.parse().ok()?;
    let preferences = saved.get("preferences");
    let preferences = preferences.filter(|raw| raw.is_object() || raw.is_array());
    (!token.is_empty()).then(|| Phone {
        token: token.into(),
        expires_at: expires_at.as_millisecond(),
        preferences: preferences.map(Preferences::read),
    })
}

fn write(phone: &Phone) -> anyhow::Result<Value> {
    let expires_at = Timestamp::from_millisecond(phone.expires_at)?;
    let mut saved = json!({ "token": phone.token, "expiresAt": format!("{expires_at:.3}") });
    if let Some(preferences) = &phone.preferences {
        saved["preferences"] = preferences.write();
    }
    Ok(saved)
}

/// Passes messages on to phones.
pub struct PushService(Url);

#[derive(Deserialize)]
struct Answer {
    data: Vec<Ticket>,
}

/// What became of one message.
#[derive(Deserialize)]
struct Ticket {
    status: String,
    message: Option<String>,
    details: Option<Details>,
}

#[derive(Deserialize)]
struct Details {
    error: Option<String>,
}

impl PushService {
    /// `other` takes the place of the real one, for tests.
    pub fn new(other: Option<&str>) -> Result<Self, url::ParseError> {
        Url::parse(other.unwrap_or(SERVICE)).map(Self)
    }

    /// Sends the message to every phone. Gives back the addresses that will never work again.
    pub async fn send(&self, tokens: &[String], message: &Message) -> Vec<String> {
        let batches = tokens.chunks(AT_ONCE);
        let gone = join_all(batches.map(|tokens| self.send_batch(tokens, message)));
        gone.await.into_iter().flatten().collect()
    }

    async fn send_batch(&self, tokens: &[String], message: &Message) -> Vec<String> {
        let messages = tokens.iter().map(|token| {
            json!({
                "to": token,
                "title": message.title,
                "body": message.body,
                "data": message.data,
                "sound": "default",
                // Android holds others back while the phone sleeps.
                "priority": "high",
            })
        });
        let answer = async {
            let mut api = Api::at(&self.0).map_err(|error| error.to_string())?;
            let json = api.add_header("accept", "application/json");
            json.map_err(|error| error.to_string())?;
            let answer = api.post::<Answer>("", &messages.collect()).await;
            answer.map_err(|error| error.reason())
        };
        let answer = match answer.await {
            Ok(answer) => answer,
            Err(error) => {
                tracing::error!(error, "messages did not reach the push service");
                return vec![];
            }
        };
        let mut gone = vec![];
        for (ticket, token) in answer.data.into_iter().zip(tokens) {
            if ticket.status != "error" {
                continue;
            }
            let reason = ticket.details.and_then(|details| details.error);
            // The address stays out of the log, because it is enough to send messages to the phone.
            tracing::error!(reason, message = ticket.message, "a phone got no message");
            if reason.is_some_and(|reason| GONE.contains(&reason.as_str())) {
                gone.push(token.clone());
            }
        }
        gone
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::os::unix::fs::MetadataExt;
    use std::sync::{Arc, Mutex};

    use axum::http::StatusCode;
    use axum::{Json, Router, routing::post};
    use tokio::net::TcpListener;

    use super::*;
    use crate::adapters::files::TestFolder;

    #[test]
    fn phones_are_kept_as_paseo_does() {
        let folder = TestFolder::new();
        let (file, path) = (PhoneFile::new(&folder.0), folder.0.join("push-tokens.json"));
        assert_eq!(file.load(0).unwrap(), Phones::default());
        let phones = Phones::default().renewed("p", Some(&json!({})), 0).unwrap();
        file.save(&phones).unwrap();
        let expected = r#"{
  "subscriptions": [
    {
      "token": "p",
      "expiresAt": "1970-01-03T00:00:00.000Z",
      "preferences": {
        "enabled": true,
        "hidePreviews": false,
        "events": {
          "agentPermission": true,
          "agentError": true,
          "agentFinished": false,
          "terminalNeedsInput": true,
          "terminalFinished": false
        },
        "plugins": {
          "enabled": true,
          "muted": []
        }
      }
    }
  ]
}
"#;
        assert_eq!(fs::read_to_string(&path).unwrap(), expected);
        assert_eq!(fs::metadata(&path).unwrap().mode() & 0o777, 0o600);
        assert_eq!(file.load(0).unwrap(), phones);
    }

    #[test]
    fn old_and_damaged_files_are_read() {
        let folder = TestFolder::new();
        let (file, path) = (PhoneFile::new(&folder.0), folder.0.join("push-tokens.json"));
        let old = json!({
            "tokens": [" a ", 1, ""],
            "subscriptions": [
                { "token": "b", "expiresAt": "1970-01-03T00:00:00Z", "preferences": null },
                { "token": "c", "expiresAt": "soon" },
                { "token": "d" },
                null,
            ],
        });
        fs::write(&path, old.to_string()).unwrap();
        let phones = file.load(5).unwrap();
        let tokens: Vec<_> = phones.all().iter().map(|phone| &*phone.token).collect();
        assert_eq!(tokens, ["b", "a"]);
        assert_eq!(phones.all()[0].preferences, None);
        assert_eq!(phones.all()[1].expires_at, 172_800_005);
        assert!(!fs::read_to_string(&path).unwrap().contains("tokens\""));
        fs::write(&path, "{").unwrap();
        assert!(file.load(5).is_err());
    }

    /// A service that keeps what it gets and gives the same answer each time.
    async fn service(status: u16, answer: Value) -> (PushService, Arc<Mutex<Vec<Value>>>) {
        let heard = Arc::new(Mutex::new(vec![]));
        let all = Arc::clone(&heard);
        let reply = move |Json(messages): Json<Value>| async move {
            all.lock().unwrap().push(messages);
            (StatusCode::from_u16(status).unwrap(), Json(answer))
        };
        let router = Router::new().route("/push", post(reply));
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/push", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, router).await });
        (PushService::new(Some(&url)).unwrap(), heard)
    }

    fn message() -> Message {
        Message {
            title: "Agent finished".into(),
            body: "Done".into(),
            data: json!({ "agentId": "a" }).as_object().unwrap().clone(),
        }
    }

    #[tokio::test]
    async fn addresses_that_are_gone_are_told() {
        let failed = |error: &str| json!({ "status": "error", "message": "m", "details": { "error": error } });
        let answer = json!({ "data": [
            { "status": "ok", "id": "1" },
            failed("DeviceNotRegistered"),
            failed("MessageRateExceeded"),
            failed("InvalidCredentials"),
            { "status": "error" },
        ] });
        let (service, heard) = service(200, answer).await;
        let tokens = ["a", "b", "c", "d", "e"].map(str::to_owned);
        assert_eq!(service.send(&tokens, &message()).await, ["b", "d"]);
        let heard = heard.lock().unwrap();
        let first = json!({
            "to": "a",
            "title": "Agent finished",
            "body": "Done",
            "data": { "agentId": "a" },
            "sound": "default",
            "priority": "high",
        });
        assert_eq!(heard[0][0], first);
        assert_eq!(heard[0].as_array().unwrap().len(), 5);
    }

    #[tokio::test]
    async fn many_phones_are_told_in_parts_and_a_failure_changes_nothing() {
        let (service, heard) = service(500, json!({ "data": [] })).await;
        let tokens: Vec<String> = (0..201).map(|n| n.to_string()).collect();
        assert!(service.send(&tokens, &message()).await.is_empty());
        let heard = heard.lock().unwrap();
        let mut sizes: Vec<_> = heard.iter().map(|m| m.as_array().unwrap().len()).collect();
        sizes.sort_unstable();
        assert_eq!(sizes, [1, 100, 100]);
    }
}
