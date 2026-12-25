//! The form of the protocol from July 2026. There is no `initialize` any more: each request says in
//! its `_meta` which form it has and who sent it, and its headers repeat a part of it.

use std::sync::LazyLock;

use axum::http::{HeaderMap, StatusCode};
use base64::Engine;
use base64::alphabet;
use base64::engine::general_purpose::GeneralPurpose;
use base64::engine::{DecodePaddingMode, GeneralPurposeConfig};
use serde_json::{Map, Value, json};

use super::super::{Toolbox, arguments};
use super::{
    Body, Mistake, NO_METHOD, Reply, WRONG_PARAMS, answer_one, capabilities, header, id_of,
    refuse_for, this_server,
};

const VERSION: &str = "2026-07-28";
const DISAGREE: i64 = -32020;
const NO_VERSION: i64 = -32022;

const VERSION_KEY: &str = "io.modelcontextprotocol/protocolVersion";
const CAPABILITIES_KEY: &str = "io.modelcontextprotocol/clientCapabilities";
const SERVER_KEY: &str = "io.modelcontextprotocol/serverInfo";
const LISTENING_KEY: &str = "io.modelcontextprotocol/subscriptionId";

pub const NO_BATCH: &str = "Bad Request: JSON-RPC batches may not contain requests for protocol \
                            revision 2026-07-28 or later";

/// What each request has to say about itself.
static ABOUT: LazyLock<Value> = LazyLock::new(|| {
    let text = json!({ "type": "string" });
    let yes_or_no = json!({ "type": "boolean" });
    let any_names = json!({ "type": "object", "propertyNames": {} });
    let more = json!({
        "type": "object",
        "propertyNames": {},
        "additionalProperties": any_names,
    });
    let icon = json!({
        "type": "object",
        "required": ["src"],
        "properties": {
            "src": text,
            "mimeType": text,
            "sizes": { "type": "array", "items": text },
            "theme": { "enum": ["light", "dark"] },
        },
    });
    let client = json!({
        "type": "object",
        "required": ["name", "version"],
        "properties": {
            "name": text,
            "title": text,
            "icons": { "type": "array", "items": icon },
            "version": text,
            "websiteUrl": text,
            "description": text,
        },
    });
    let form = json!({ "type": "object", "properties": { "applyDefaults": yes_or_no } });
    let abilities = json!({
        "type": "object",
        "properties": {
            "experimental": more,
            "sampling": {
                "type": "object",
                "properties": { "context": any_names, "tools": any_names },
            },
            "elicitation": {
                "type": "object",
                "properties": { "form": form, "url": any_names },
            },
            "roots": { "type": "object", "properties": { "listChanged": yes_or_no } },
            "extensions": more,
        },
    });
    let levels = [
        "debug",
        "info",
        "notice",
        "warning",
        "error",
        "critical",
        "alert",
        "emergency",
    ];
    json!({
        "required": [VERSION_KEY],
        "properties": {
            VERSION_KEY: text,
            "io.modelcontextprotocol/clientInfo": client,
            CAPABILITIES_KEY: abilities,
            "io.modelcontextprotocol/logLevel": { "enum": levels },
        },
    })
});

/// What a client may want to hear about later.
static LATER: LazyLock<Value> = LazyLock::new(|| {
    let yes_or_no = json!({ "type": "boolean" });
    json!({
        "properties": {
            "toolsListChanged": yes_or_no,
            "promptsListChanged": yes_or_no,
            "resourcesListChanged": yes_or_no,
            "resourceSubscriptions": { "type": "array", "items": { "type": "string" } },
        },
    })
});

/// A request or a notification in the newer form.
pub struct Message {
    /// The form that it claims to have, which this server need not know.
    version: String,
    method: String,
    /// A notification has none.
    id: Option<Value>,
    params: Option<Value>,
}

/// One valid message, sorted by its form.
pub enum Form {
    Older(Value),
    Newer(Message),
}

/// Whether a message says that it has the newer form, right or wrong.
pub fn is_claimed(message: &Value) -> bool {
    message["params"]["_meta"].get(VERSION_KEY).is_some()
}

/// The body decides about the form. The headers must not say anything else.
pub fn sort(headers: &HeaderMap, message: Value) -> Result<Form, Reply> {
    let refuse = |mistake| Err(refused(mistake, id_of(&message)));
    let Some(method) = message["method"].as_str() else {
        return Ok(Form::Older(message));
    };
    let is_request = message.get("id").is_some();
    let meta = message["params"]["_meta"].as_object();
    let claimed = meta.and_then(|meta| meta.get(VERSION_KEY));
    let mistake = meta.and_then(|meta| mistake_in(meta, is_request));
    let header_version = header(headers, "mcp-protocol-version");
    let newer = header_version.filter(|version| is_new(version));

    if is_request && method == "initialize" {
        let is_good = claimed.and_then(Value::as_str).is_some_and(is_new) && mistake.is_none();
        if !is_good {
            let Some(version) = newer else {
                return Ok(Form::Older(message));
            };
            let problem = "an initialize request (legacy handshake) was sent with a modern \
                           MCP-Protocol-Version header";
            return refuse(disagree(version, problem));
        }
    }
    let (body, envelope) = match is_request {
        true => ("body", "body envelope"),
        false => ("notification body", "notification envelope"),
    };
    let version = match (claimed, newer) {
        (Some(claimed), _) => {
            if let Some((key, problem)) = mistake {
                let message = format!(
                    "Invalid _meta envelope for protocol revision {VERSION}: {key}: {problem}"
                );
                let data = json!({ "envelope": { "key": key, "problem": problem } });
                return refuse(Mistake::new(WRONG_PARAMS, message).with(data));
            }
            let claimed = claimed.as_str().unwrap_or_default();
            if let Some(version) = header_version.filter(|version| *version != claimed) {
                let problem = format!(
                    "the {envelope} names protocol version {claimed} but the \
                     MCP-Protocol-Version header names {version}"
                );
                return refuse(disagree(version, &problem));
            }
            claimed
        }
        (None, Some(version)) if is_request => {
            let missing: Vec<_> = match meta {
                None => vec!["_meta"],
                Some(meta) => {
                    let keys = [VERSION_KEY, CAPABILITIES_KEY].into_iter();
                    keys.filter(|key| !meta.contains_key(*key)).collect()
                }
            };
            let message = format!(
                "Invalid params: the MCP-Protocol-Version header names protocol revision \
                 {version}, but the request is missing the required per-request envelope key(s): \
                 {}",
                missing.join(", ")
            );
            let data = json!({ "envelope": { "missing": missing } });
            return refuse(Mistake::new(WRONG_PARAMS, message).with(data));
        }
        (None, Some(version)) => version,
        (None, None) => return Ok(Form::Older(message)),
    };
    // Paseo looks at this header of an older notification only after its version.
    let header_method = header(headers, "mcp-method").filter(|_| is_request || is_new(version));
    if let Some(named) = header_method.filter(|named| *named != method) {
        let problem =
            format!("the {body} names method {method} but the Mcp-Method header names {named}");
        return refuse(disagree(named, &problem));
    }
    Ok(Form::Newer(Message {
        version: version.to_owned(),
        method: method.to_owned(),
        id: message.get("id").cloned(),
        params: message.get("params").cloned(),
    }))
}

pub async fn answer(headers: &HeaderMap, message: Message, toolbox: &dyn Toolbox) -> Reply {
    let Message {
        version,
        method,
        id,
        params,
    } = message;
    let refuse = |mistake| refused(mistake, id.as_ref().unwrap_or(&Value::Null));
    if version != VERSION {
        let message = format!("Unsupported protocol version: {version}");
        let data = json!({ "supported": [VERSION], "requested": version });
        return refuse(Mistake::new(NO_VERSION, message).with(data));
    }
    let Some(id) = &id else {
        return Reply {
            status: StatusCode::ACCEPTED,
            body: Body::Empty,
        };
    };
    if let Some(mistake) = mistake_in_headers(headers, &method, params.as_ref()) {
        return refuse(mistake);
    }
    let found = match &*method {
        "subscriptions/listen" => return listen(id, params.as_ref()),
        "server/discover" => Ok(json!({
            "supportedVersions": [VERSION],
            "capabilities": capabilities(),
        })),
        "tools/list" | "tools/call" => answer_one(&method, params, toolbox).await,
        _ => Err(Mistake::new(NO_METHOD, "Method not found")),
    };
    let (status, body) = match found {
        Ok(mut result) => {
            result["resultType"] = "complete".into();
            if method != "tools/call" {
                // For how long, and for whom, the client may keep this.
                result["ttlMs"] = 0.into();
                result["cacheScope"] = "private".into();
            }
            result["_meta"] = json!({ SERVER_KEY: this_server() });
            let body = json!({ "result": result, "jsonrpc": "2.0", "id": id });
            (StatusCode::OK, body)
        }
        Err(mistake) => {
            let status = match mistake.code {
                NO_METHOD => StatusCode::NOT_FOUND,
                _ => StatusCode::OK,
            };
            let body = json!({ "jsonrpc": "2.0", "id": id, "error": mistake.written() });
            (status, body)
        }
    };
    Reply {
        status,
        body: Body::Json(body.to_string()),
    }
}

/// Promises to say when the list of tools changes. As in Paseo, it never does, because the tools
/// are looked up again for each request.
fn listen(id: &Value, params: Option<&Value>) -> Reply {
    let wanted = params.and_then(|params| params["notifications"].as_object());
    let wanted = wanted.filter(|wanted| arguments::first_mistake(&LATER, wanted).is_none());
    let Some(wanted) = wanted else {
        let message = "Invalid params: 'notifications' is required and must be a valid \
                       SubscriptionFilter";
        return refuse_for(StatusCode::OK, Mistake::new(WRONG_PARAMS, message), id);
    };
    let has_tools = wanted.get("toolsListChanged") == Some(&Value::Bool(true));
    let promised = match has_tools {
        true => json!({ "toolsListChanged": true }),
        false => json!({}),
    };
    let params = json!({ "notifications": promised, "_meta": { LISTENING_KEY: id } });
    let method = "notifications/subscriptions/acknowledged";
    let promise = event(&json!({ "jsonrpc": "2.0", "method": method, "params": params }));
    let body = if has_tools {
        Body::Listening(promise)
    } else {
        let meta = json!({ LISTENING_KEY: id, SERVER_KEY: this_server() });
        let result = json!({ "resultType": "complete", "_meta": meta });
        let end = event(&json!({ "jsonrpc": "2.0", "id": id, "result": result }));
        Body::Events(promise + &end)
    };
    Reply {
        status: StatusCode::OK,
        body,
    }
}

fn event(message: &Value) -> String {
    format!("event: message\ndata: {message}\n\n")
}

/// The original compares them as text too.
fn is_new(version: &str) -> bool {
    version >= VERSION
}

/// The first thing that is wrong with what a message says about itself. For a notification, only
/// the version counts.
fn mistake_in(meta: &Map<String, Value>, is_request: bool) -> Option<(String, String)> {
    if !is_request {
        let first = arguments::first_mistake(&ABOUT, meta)?;
        return Some(first).filter(|(key, _)| key == VERSION_KEY);
    }
    if !meta.contains_key(CAPABILITIES_KEY) {
        return Some((CAPABILITIES_KEY.into(), "missing".into()));
    }
    arguments::first_mistake(&ABOUT, meta)
}

fn mistake_in_headers(
    headers: &HeaderMap,
    method: &str,
    params: Option<&Value>,
) -> Option<Mistake> {
    let missing = |problem: String| Some(disagree("(missing)", &problem));
    if header(headers, "mcp-protocol-version").is_none() {
        return missing(format!(
            "the body envelope names protocol version {VERSION} but the required \
             MCP-Protocol-Version header is absent"
        ));
    }
    if header(headers, "mcp-method").is_none() {
        return missing(format!(
            "the body names method {method} but the required Mcp-Method header is absent"
        ));
    }
    let field = match method {
        "tools/call" | "prompts/get" => "name",
        "resources/read" => "uri",
        "tasks/get" | "tasks/update" | "tasks/cancel" => "taskId",
        _ => return None,
    };
    let name = params.and_then(|params| params[field].as_str());
    let carries = |name| format!("the body carries params.{field}=\"{name}\"");
    let Some(header) = header(headers, "mcp-name") else {
        let carries = carries(name?);
        return missing(format!(
            "{carries} but the required Mcp-Name header is absent"
        ));
    };
    let Some(named) = decoded(header) else {
        let problem = "the Mcp-Name header carries an invalid Base64 sentinel value";
        return Some(disagree(header, problem));
    };
    let name = name.filter(|name| *name != named)?;
    let problem = format!(
        "{} but the Mcp-Name header names \"{named}\"",
        carries(name)
    );
    Some(disagree(header, &problem))
}

/// A header can only hold simple text, so the client may have put other text in this form.
fn decoded(header: &str) -> Option<String> {
    let inner = header.strip_prefix("=?base64?");
    let Some(inner) = inner.and_then(|inner| inner.strip_suffix("?=")) else {
        return Some(header.to_owned());
    };
    // JavaScript does not mind bits that are left over.
    let rules = GeneralPurposeConfig::new()
        .with_decode_allow_trailing_bits(true)
        .with_decode_padding_mode(DecodePaddingMode::RequireCanonical);
    let bytes = GeneralPurpose::new(&alphabet::STANDARD, rules).decode(inner);
    String::from_utf8(bytes.ok()?).ok()
}

fn disagree(header: &str, problem: &str) -> Mistake {
    let message = format!("Bad Request: the request headers and body disagree: {problem}");
    let data = json!({ "mismatch": { "header": header, "body": problem } });
    Mistake::new(DISAGREE, message).with(data)
}

fn refused(mistake: Mistake, id: &Value) -> Reply {
    tracing::error!(reason = mistake.message, "Agent MCP transport error");
    refuse_for(StatusCode::BAD_REQUEST, mistake, id)
}
