//! Tells whether the changed lines of a file can still be the same, without reading them.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::Path;

use paseo_core::git::{Change, Entry};

use super::{Comparison, LARGEST_FILE, Unread};
use crate::adapters::git::command::{Call, Failure};

const WHAT: &str = "Git input identity";

/// How Git reads the files: its settings, and what `.gitattributes` says about each file.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Rules {
    settings: String,
    attributes: HashMap<String, Vec<(String, String)>>,
}

/// What a file in the folder has.
enum Content {
    /// Git can say its hash.
    File,
    Link(String),
    /// A repository of its own.
    Module,
    /// It is gone, or its lines are not shown.
    Other,
}

/// The rules for these files.
pub async fn rules<'a>(
    root: &str,
    paths: impl IntoIterator<Item = &'a str>,
) -> Result<Rules, Unread> {
    let paths: Vec<&str> = paths.into_iter().collect();
    if paths.is_empty() {
        return Ok(Rules::default());
    }
    let settings = Call::new(root, &["config", "--null", "--list"]);
    let attributes = Call::new(root, &["check-attr", "--all", "-z", "--stdin"]);
    let attributes = attributes.input(paths.join("\0") + "\0");
    let (settings, attributes) = tokio::try_join!(settings.run(), attributes.run())?;
    let printed = attributes.whole(WHAT)?;
    let mut fields = printed.split_terminator('\0').map(str::to_owned);
    let mut attributes: HashMap<_, Vec<_>> = HashMap::new();
    while let (Some(path), Some(name), Some(value)) = (fields.next(), fields.next(), fields.next())
    {
        attributes.entry(path).or_default().push((name, value));
    }
    Ok(Rules {
        settings: settings.whole(WHAT)?,
        attributes,
    })
}

impl Comparison {
    /// The rules for the files, and a number for each of them, in the order of the list. While its
    /// number is the same, so are its changed lines.
    pub async fn identities(&self) -> Result<(Rules, Vec<u64>), Unread> {
        let entries: Vec<&Entry> = self.entries().collect();
        let paths = entries.iter().map(|entry| entry.path.as_str());
        let before = entries.iter().map(|entry| entry.path_before());
        let paths: HashSet<&str> = paths.chain(before).collect();
        let rules = rules(&self.root, paths);
        let (rules, contents) = tokio::try_join!(rules, self.contents())?;
        let of_path = |path: &str, hasher: &mut DefaultHasher| {
            rules.attributes.get(path).hash(hasher);
            contents.get(path).hash(hasher);
        };
        let identities = entries.iter().map(|entry| {
            let mut hasher = DefaultHasher::new();
            rules.settings.hash(&mut hasher);
            match self.head {
                Some(_) => entry.facts.hash(&mut hasher),
                None => entry.facts_before().hash(&mut hasher),
            }
            of_path(&entry.path, &mut hasher);
            of_path(entry.path_before(), &mut hasher);
            hasher.finish()
        });
        let identities = identities.collect();
        Ok((rules, identities))
    }

    /// What is in the changed files of the folder, by their paths.
    async fn contents(&self) -> Result<HashMap<String, String>, Unread> {
        if self.head.is_some() {
            return Ok(HashMap::new());
        }
        let root = self.root.clone();
        let entries: Vec<Entry> = self.entries().cloned().collect();
        let look = tokio::task::spawn_blocking(move || {
            let entries = entries.into_iter();
            let contents = entries.map(|entry| {
                let content = Content::of(Path::new(&root), &entry)?;
                Ok((entry.path, content))
            });
            contents.collect::<std::io::Result<Vec<_>>>()
        });
        let looked = look.await.map_err(std::io::Error::other)??;
        let mut contents = HashMap::new();
        let mut files = Vec::new();
        for (path, content) in looked {
            match content {
                Content::File => files.push(path),
                Content::Link(target) => {
                    contents.insert(path, format!("link {target}"));
                }
                Content::Module => {
                    let state = self.module(&path).await?;
                    contents.insert(path, state);
                }
                Content::Other => {}
            }
        }
        if files.is_empty() {
            return Ok(contents);
        }
        // Git may read a file in another way than it is, so only Git can say its hash.
        let quoted: String = files.iter().map(|path| quoted(path) + "\n").collect();
        let hash = self.git(&["hash-object", "--stdin-paths"]).input(quoted);
        let hashes = hash.run().await?.whole(WHAT)?;
        let hashes = hashes.lines().map(str::to_owned);
        contents.extend(files.into_iter().zip(hashes));
        Ok(contents)
    }

    /// The state of a repository inside this one.
    async fn module(&self, path: &str) -> Result<String, Failure> {
        let folder = Path::new(&self.root).join(path);
        if fs::symlink_metadata(folder.join(".git")).is_err() {
            // Git would find the repository around it. This one only has the commit that the index names.
            let find = ["rev-parse", "--verify", "--quiet"];
            let find = self.git(&find).and(&[&format!(":0:{path}")]).also_fine(1);
            return Ok(format!("empty {}", find.run().await?.text()));
        }
        let folder = folder.to_string_lossy();
        let args = [
            "--git-dir=.git",
            "status",
            "--porcelain=v2",
            "--branch",
            "--untracked-files=normal",
        ];
        Ok(Call::new(&folder, &args).run().await?.text())
    }
}

impl Content {
    fn of(root: &Path, entry: &Entry) -> std::io::Result<Self> {
        if entry.change == Change::Deleted {
            return Ok(Self::Other);
        }
        let path = root.join(&entry.path);
        let found = fs::symlink_metadata(&path)?;
        // The lines of a large file are not shown if Git does not know it.
        let is_too_large = entry.facts.is_empty() && found.len() > LARGEST_FILE as u64;
        Ok(if found.is_symlink() {
            Self::Link(fs::read_link(&path)?.to_string_lossy().into_owned())
        } else if found.is_dir() && entry.is_module() {
            Self::Module
        } else if found.is_file() && entry.is_text && !is_too_large {
            Self::File
        } else {
            Self::Other
        })
    }
}

/// The path as Git reads it from a list, where a line can be in quotes.
fn quoted(path: &str) -> String {
    let mut quoted = String::from('"');
    for byte in path.bytes() {
        match byte {
            b'"' | b'\\' | 0..32 | 127.. => quoted += &format!("\\{byte:03o}"),
            byte => quoted.push(byte.into()),
        }
    }
    quoted + "\""
}

#[cfg(test)]
mod tests {
    use super::super::{From, Sides, To};
    use super::*;
    use crate::adapters::files::TestFolder;
    use crate::adapters::git::tests::commands;

    async fn identities(root: &str) -> (Rules, HashMap<String, u64>) {
        let sides = Sides {
            from: From::Commit("HEAD".into()),
            to: To::Folder,
            are_spaces_ignored: false,
        };
        let comparison = Comparison::new(root, &sides).await.unwrap();
        let (rules, identities) = comparison.identities().await.unwrap();
        let paths = comparison.entries().map(|entry| entry.path.clone());
        (rules, paths.zip(identities).collect())
    }

    #[tokio::test]
    async fn only_files_with_other_lines_get_another_number() {
        let folder = TestFolder::new();
        let path = folder.0.to_str().unwrap();
        let write = |name: &str, text: &str| fs::write(folder.0.join(name), text).unwrap();
        write("a", "a\n");
        commands(path, &["init -q -b main", "add .", "commit -q -m a"]).await;
        write("a", "b\n");
        write("a \"new\"\n\\filé", "c\n");
        std::os::unix::fs::symlink("a", folder.0.join("link")).unwrap();
        let (rules_before, before) = identities(path).await;
        assert_eq!(before.len(), 3);
        write("a", "b\n");
        assert_eq!(
            identities(path).await,
            (rules_before.clone(), before.clone())
        );
        write("a", "d\n");
        let (_, after) = identities(path).await;
        let is_same = |name: &str| before[name] == after[name];
        assert!(!is_same("a") && is_same("link") && is_same("a \"new\"\n\\filé"));
        write(".gitattributes", "a -text\n");
        let (rules_after, last) = identities(path).await;
        assert!(rules_after != rules_before && last["a"] != after["a"]);
        assert_eq!(last["link"], before["link"]);
    }
}
