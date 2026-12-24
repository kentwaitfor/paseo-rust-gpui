//! Voice mode. It is always off so far.

use paseo_protocol::{
    SessionOutboundMessage, SetVoiceModeMessage, SetVoiceModeResponseMessage,
    SetVoiceModeResponseMessagePayload,
};

pub const OFF: &str = "Voice mode is off. Turn it on in Settings > Voice.";

/// `None` if the client does not wait for an answer.
pub fn switch(request: SetVoiceModeMessage) -> Option<SessionOutboundMessage> {
    let wanted = request.enabled;
    let payload = SetVoiceModeResponseMessagePayload {
        request_id: request.request_id?,
        enabled: false,
        agent_id: None,
        accepted: !wanted,
        error: wanted.then(|| OFF.into()),
        reason_code: wanted.then(|| "disabled".into()),
        retryable: wanted.then_some(false),
        missing_model_ids: wanted.then(Vec::new),
    };
    Some(SessionOutboundMessage::SetVoiceModeResponse(Box::new(
        SetVoiceModeResponseMessage {
            r#type: Default::default(),
            payload,
        },
    )))
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    fn asked(request: Value) -> Option<Value> {
        let answer = switch(serde_json::from_value(request).unwrap());
        answer.map(|answer| serde_json::to_value(answer).unwrap()["payload"].take())
    }

    #[test]
    fn voice_mode_can_be_left_but_not_entered() {
        let off = json!({ "type": "set_voice_mode", "enabled": false, "requestId": "r" });
        let left = json!({ "requestId": "r", "enabled": false, "agentId": null,
            "accepted": true, "error": null });
        assert_eq!(asked(off), Some(left));
        let on = json!({ "type": "set_voice_mode", "enabled": true, "agentId": "a",
            "requestId": "r" });
        let refused = json!({ "requestId": "r", "enabled": false, "agentId": null,
            "accepted": false, "error": OFF, "reasonCode": "disabled", "retryable": false,
            "missingModelIds": [] });
        assert_eq!(asked(on), Some(refused));
        assert_eq!(
            asked(json!({ "type": "set_voice_mode", "enabled": false })),
            None
        );
    }
}
