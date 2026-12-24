//! The lists of providers that take long to say what they offer, kept while the daemon is off.
//! Losing them costs only time, so nothing here is an error for the caller.

use std::collections::BTreeMap;
use std::path::PathBuf;

use paseo_core::agents::Catalog;
use serde::{Deserialize, Serialize};
use tokio::sync::Mutex;

use super::files::{private_folder, read_optional, write_private};

const VERSION: u32 = 1;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Saved {
    /// Another one means that the provider has other settings or another environment now.
    pub settings: String,
    /// Another one means that the provider's program was replaced.
    pub program: String,
    /// When the provider was asked.
    pub at: String,
    pub catalog: Catalog,
}

#[derive(Default, Serialize, Deserialize)]
struct Content {
    version: u32,
    providers: BTreeMap<String, Saved>,
}

pub struct CatalogFile {
    path: PathBuf,
    /// `None` until somebody needs it.
    content: Mutex<Option<Content>>,
}

impl CatalogFile {
    pub fn new(path: PathBuf) -> Self {
        Self {
            path,
            content: Mutex::new(None),
        }
    }

    pub async fn get(&self, provider: &str) -> Option<Saved> {
        let mut content = self.content.lock().await;
        let content = content.get_or_insert_with(|| self.read());
        content.providers.get(provider).cloned()
    }

    /// `None` forgets the provider.
    pub async fn set(&self, provider: &str, saved: Option<Saved>) {
        let mut content = self.content.lock().await;
        let content = content.get_or_insert_with(|| self.read());
        let before = match saved {
            Some(saved) => content.providers.insert(provider.into(), saved),
            None => content.providers.remove(provider),
        };
        if before.as_ref() != content.providers.get(provider)
            && let Err(error) = self.write(content)
        {
            tracing::warn!(%error, "cannot save what providers offer");
        }
    }

    fn read(&self) -> Content {
        let empty = || Content {
            version: VERSION,
            ..Content::default()
        };
        let text = match read_optional(&self.path) {
            Ok(Some(text)) => text,
            Ok(None) => return empty(),
            Err(error) => {
                tracing::warn!(%error, "cannot read what providers offered");
                return empty();
            }
        };
        match serde_json::from_str::<Content>(&text) {
            Ok(content) if content.version == VERSION => content,
            _ => {
                tracing::warn!("ignoring a saved list of what providers offer");
                empty()
            }
        }
    }

    fn write(&self, content: &Content) -> std::io::Result<()> {
        if let Some(folder) = self.path.parent() {
            private_folder(folder)?;
        }
        write_private(&self.path, serde_json::to_vec_pretty(content)?)
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;
    use crate::adapters::files::TestFolder;

    #[tokio::test]
    async fn a_list_outlives_the_daemon() {
        let folder = TestFolder::new();
        let path = folder.0.join("cache/lists.json");
        let saved = Saved {
            settings: "s".into(),
            program: "p".into(),
            at: "now".into(),
            catalog: Catalog::default(),
        };
        let file = CatalogFile::new(path.clone());
        assert_eq!(file.get("a").await, None);
        file.set("a", Some(saved.clone())).await;
        let file = CatalogFile::new(path.clone());
        assert_eq!(file.get("a").await, Some(saved));
        file.set("a", None).await;
        assert_eq!(CatalogFile::new(path.clone()).get("a").await, None);
        for odd in ["", r#"{"version":2,"providers":{}}"#] {
            fs::write(&path, odd).unwrap();
            assert_eq!(CatalogFile::new(path.clone()).get("a").await, None);
        }
    }
}
