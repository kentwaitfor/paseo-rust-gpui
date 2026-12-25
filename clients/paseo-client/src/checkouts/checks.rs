//! More about the checks of a pull request, and the jobs of a pipeline, which GitLab has in place
//! of checks.

use paseo_protocol::{
    CheckoutCheckDetails, CheckoutDiffGetResponsePayloadError as Refusal,
    CheckoutForgeGetCheckDetailsRequest, CheckoutForgeGetCheckDetailsResponsePayload,
    CheckoutGithubGetCheckDetailsRequest, CheckoutGithubGetCheckDetailsResponsePayload,
};

use super::status::refused;
use crate::hello::ServerInfo;
use crate::questions::Failure;

/// Which checks a daemon can tell more about.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Telling {
    #[default]
    Nothing,
    /// An older daemon, which only knows GitHub.
    OnGitHub,
    All,
}

impl Telling {
    pub fn of(server: &ServerInfo) -> Self {
        if server.can("forgeCheckDetails") {
            Self::All
        } else if server.can("githubCheckDetails") {
            Self::OnGitHub
        } else {
            Self::Nothing
        }
    }
}

/// What to tell more about.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct About {
    /// The number of a check, or of a pipeline.
    pub check: Option<u64>,
    pub workflow: Option<u64>,
    /// Who the repository belongs to, and its name. GitLab needs neither.
    pub repository: Option<(String, String)>,
    /// The number of the pull request.
    pub request: u64,
    /// For a daemon that is [`Telling::OnGitHub`].
    pub asks_older: bool,
}

/// Paseo's numbers are never larger.
fn number(number: u64) -> Option<i64> {
    i64::try_from(number).ok()
}

impl About {
    pub fn ask(&self, cwd: &str) -> CheckoutForgeGetCheckDetailsRequest {
        let (owner, name) = self.repository.clone().unzip();
        CheckoutForgeGetCheckDetailsRequest {
            cwd: cwd.to_owned(),
            repo_owner: owner,
            repo_name: name,
            check_run_id: self.check.and_then(number),
            workflow_run_id: self.workflow.and_then(number),
            change_request_number: number(self.request),
            request_id: String::new(),
            r#type: Default::default(),
        }
    }

    pub fn ask_older(&self, cwd: &str) -> CheckoutGithubGetCheckDetailsRequest {
        let asked = self.ask(cwd);
        CheckoutGithubGetCheckDetailsRequest {
            cwd: asked.cwd,
            repo_owner: asked.repo_owner,
            repo_name: asked.repo_name,
            check_run_id: asked.check_run_id,
            workflow_run_id: asked.workflow_run_id,
            change_request_number: asked.change_request_number,
            request_id: String::new(),
            r#type: Default::default(),
        }
    }
}

/// The answer to [`About::ask`]. `None` if there is no such check.
pub fn told(
    answer: CheckoutForgeGetCheckDetailsResponsePayload,
) -> Result<Option<CheckoutCheckDetails>, Failure> {
    read(answer.success, answer.details.flatten(), answer.error)
}

/// The answer to [`About::ask_older`].
pub fn told_by_older(
    answer: CheckoutGithubGetCheckDetailsResponsePayload,
) -> Result<Option<CheckoutCheckDetails>, Failure> {
    read(answer.success, answer.details.flatten(), answer.error)
}

fn read(
    has_worked: bool,
    details: Option<CheckoutCheckDetails>,
    error: Option<Refusal>,
) -> Result<Option<CheckoutCheckDetails>, Failure> {
    match error {
        _ if has_worked => Ok(details),
        Some(error) => Err(refused(&error)),
        None => Err(Failure::Refused {
            error: "Could not load pipeline jobs".into(),
            code: None,
            request: None,
            in_answer: true,
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn answer(text: &str) -> CheckoutForgeGetCheckDetailsResponsePayload {
        serde_json::from_str(text).expect("an answer")
    }

    #[test]
    fn a_refusal_is_not_the_same_as_nothing_to_tell() {
        let none =
            answer(r#"{"cwd":"/r","success":true,"details":null,"error":null,"requestId":"1"}"#);
        assert_eq!(told(none), Ok(None));
        let refusal = answer(
            r#"{"cwd":"/r","success":false,"error":{"code":"UNKNOWN","message":"Nope"},"requestId":"1"}"#,
        );
        assert!(matches!(told(refusal), Err(Failure::Refused { error, .. }) if error == "Nope"));
        let silent = answer(r#"{"cwd":"/r","success":false,"error":null,"requestId":"1"}"#);
        assert!(told(silent).is_err());
    }

    #[test]
    fn an_older_daemon_hears_the_same() {
        let about = About {
            check: Some(5),
            repository: Some(("a".into(), "b".into())),
            request: 7,
            ..About::default()
        };
        let text = |asked: serde_json::Value| {
            let mut asked = asked;
            asked.as_object_mut().expect("an object").remove("type");
            asked
        };
        let new = serde_json::to_value(about.ask("/r")).expect("JSON");
        let old = serde_json::to_value(about.ask_older("/r")).expect("JSON");
        assert_ne!(new["type"], old["type"]);
        assert_eq!(new["checkRunId"], 5);
        assert_eq!(text(new), text(old));
    }
}
