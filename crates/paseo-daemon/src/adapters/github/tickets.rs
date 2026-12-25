//! Searches the issues and pull requests of a repository.

use paseo_core::tickets::{Branches, Kind, Ticket};
use serde::Deserialize;

use super::{Failure, GitHub, Place};
use crate::adapters::host_program::{lenient, moment};

impl GitHub {
    pub async fn tickets(
        &self,
        place: &Place,
        kind: Kind,
        query: &str,
        most: i64,
    ) -> Result<Vec<Ticket>, Failure> {
        let (list, fields) = match kind {
            Kind::Issue => ("issue", "number,title,url,state,body,labels,updatedAt"),
            Kind::PullRequest => (
                "pr",
                "number,title,url,state,body,labels,baseRefName,headRefName,updatedAt",
            ),
        };
        let most = most.to_string();
        let args = [
            list, "list", "--search", query, "--json", fields, "--limit", &most,
        ];
        let found: Vec<Found> = self.program.read(&self.run(place, &args).await?, "[]")?;
        Ok(found.into_iter().map(|one| one.ticket(kind)).collect())
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Found {
    number: u64,
    #[serde(default, deserialize_with = "lenient")]
    title: String,
    #[serde(default, deserialize_with = "lenient")]
    url: String,
    #[serde(default, deserialize_with = "lenient")]
    state: String,
    #[serde(default, deserialize_with = "lenient")]
    body: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    labels: Vec<Label>,
    #[serde(default, deserialize_with = "lenient")]
    base_ref_name: String,
    #[serde(default, deserialize_with = "lenient")]
    head_ref_name: String,
    #[serde(default, deserialize_with = "lenient")]
    updated_at: String,
}

#[derive(Deserialize)]
struct Label {
    #[serde(default)]
    name: String,
}

impl Found {
    fn ticket(self, kind: Kind) -> Ticket {
        let labels = self.labels.into_iter().map(|label| label.name);
        Ticket {
            number: self.number,
            title: self.title,
            url: self.url,
            project: None,
            state: self.state,
            body: self.body,
            labels: labels.filter(|name| !name.is_empty()).collect(),
            branches: (kind == Kind::PullRequest).then_some(Branches {
                base: self.base_ref_name,
                head: self.head_ref_name,
            }),
            updated: moment(Some(&self.updated_at)),
            updated_at: self.updated_at,
        }
    }
}
