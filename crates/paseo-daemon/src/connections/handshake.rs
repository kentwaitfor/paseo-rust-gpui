//! Whether a client may come in, and how it is told when it may not.

use paseo_core::access::{Admission, Credential, Refusal, admit};
use paseo_protocol::{WSHelloMessage, WSHelloMessageAuth, WSHelloRejectedMessage};

use super::Goodbye;
use crate::passwords::Passwords;

/// `trusted` clients already showed who they are.
pub async fn check(
    hello: &WSHelloMessage,
    passwords: &Passwords,
    trusted: bool,
) -> Result<(), Refusal> {
    let credential = hello.auth.as_ref().map(|auth| match auth {
        WSHelloMessageAuth::Password(auth) => Credential::Password(auth.password.clone()),
        WSHelloMessageAuth::LocalCredential(_) => Credential::Other,
    });
    match admit(
        hello.protocol_version,
        credential,
        passwords.is_set() && !trusted,
    ) {
        Admission::Admit => Ok(()),
        Admission::Refuse(refusal) => Err(refusal),
        Admission::CheckPassword(password) => passwords.check(password).await,
    }
}

/// The message before the goodbye. Older clients would not know it, so they only get the goodbye.
pub fn notice(hello: &WSHelloMessage, refusal: Refusal) -> Option<WSHelloRejectedMessage> {
    let reason = match refusal {
        Refusal::IncompatibleProtocol => "incompatible_protocol",
        Refusal::PasswordRequired => "password_required",
        Refusal::IncorrectPassword => "incorrect_password",
        Refusal::Throttled => return None,
    };
    let able = hello.capabilities.as_ref().is_some_and(|able| {
        able.evolvable_hello_rejection == Some(true) || able.hello_rejection == Some(true)
    });
    if !able && hello.auth.is_none() {
        return None;
    }
    let accepts = match refusal {
        Refusal::IncompatibleProtocol => vec![],
        _ => vec!["password".into()],
    };
    Some(WSHelloRejectedMessage {
        r#type: Default::default(),
        reason: reason.into(),
        accepts: Some(accepts),
        message: None,
    })
}

pub fn goodbye(refusal: Refusal) -> Goodbye {
    let (code, reason) = match refusal {
        Refusal::IncompatibleProtocol => (4003, "Incompatible protocol version"),
        Refusal::PasswordRequired => (4401, "Password required"),
        Refusal::IncorrectPassword => (4401, "Incorrect password"),
        Refusal::Throttled => (1013, "Too many password attempts"),
    };
    Goodbye { code, reason }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn hello(more: serde_json::Value) -> WSHelloMessage {
        let mut hello = json!({
            "type": "hello", "clientId": "c", "clientType": "cli", "protocolVersion": 1,
        });
        hello
            .as_object_mut()
            .unwrap()
            .extend(more.as_object().unwrap().clone());
        serde_json::from_value(hello).unwrap()
    }

    #[test]
    fn an_old_client_gets_no_message_it_would_not_know() {
        assert_eq!(notice(&hello(json!({})), Refusal::PasswordRequired), None);
        for able in [
            json!({ "capabilities": { "hello_rejection": true } }),
            json!({ "capabilities": { "evolvable_hello_rejection": true } }),
            json!({ "auth": { "kind": "password", "password": "p" } }),
        ] {
            let notice = notice(&hello(able), Refusal::PasswordRequired).unwrap();
            assert_eq!(notice.reason, "password_required");
            assert_eq!(notice.accepts, Some(vec!["password".into()]));
        }
    }
}
