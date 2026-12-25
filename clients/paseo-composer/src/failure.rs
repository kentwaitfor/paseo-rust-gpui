//! Why a message did not get to the agent, in words for the user.

use paseo_client::Failure;

pub fn describe(failure: &Failure) -> String {
    // The daemon may have it, so the user should look before they send it again.
    if matches!(failure, Failure::Lost { sent: true, .. }) {
        return "Connection lost. Paseo could not confirm that your message was sent.".into();
    }
    let why = failure.to_string();
    if why.trim().is_empty() {
        return "Failed to send message".into();
    }
    why
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_warns_that_a_message_may_have_arrived() {
        let lost = |sent| {
            describe(&Failure::Lost {
                reason: "Host disconnected".into(),
                sent,
            })
        };
        assert!(lost(true).starts_with("Connection lost."));
        assert_eq!(lost(false), "Host disconnected");
        let silent = Failure::TimedOut(String::new());
        assert_eq!(describe(&silent), "Failed to send message");
    }
}
