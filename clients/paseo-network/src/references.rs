//! Looking for issues and change requests.

use paseo_client::Failure;
use paseo_client::references::{Found, Search, found, found_on_github, search};

use crate::client::Client;

impl Client {
    /// The issues and change requests that fit a text, in the repository of this folder.
    pub async fn search_references(&self, folder: &str, text: &str) -> Result<Vec<Found>, Failure> {
        match search(folder, text, self.status().server.as_deref()) {
            Search::Any(asked) => Ok(found(&*self.ask(*asked).await?)),
            Search::GitHub(asked) => Ok(found_on_github(&*self.ask(*asked).await?)),
        }
    }
}
