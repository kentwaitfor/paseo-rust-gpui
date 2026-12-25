use std::collections::{BTreeSet, HashMap};
use std::fs;
use std::io::Read;
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;

use paseo_core::git::{Change, Entry};
use paseo_highlight::{Language, MAX_SOURCE_BYTES};
use rustix::fs::OFlags;

use super::Unread;
use crate::adapters::git::command::{Call, Failure, run};

/// How many files one command reads.
const AT_ONCE: usize = 64;

/// The whole text of files on both sides, for their colors.
#[derive(Default)]
pub struct Sources {
    /// `None` for what Git does not have.
    known: HashMap<String, Option<String>>,
}

/// Where the text of each side is.
pub struct Places<'a> {
    pub root: &'a str,
    pub old: &'a str,
    /// `None` for the files in the folder.
    pub new: Option<&'a str>,
}

impl Sources {
    /// The old text and the new text of the file at `place` in the list. Reads those of the next files
    /// too, because they are usually wanted next.
    pub async fn read(
        &mut self,
        places: &Places<'_>,
        entries: &[&Entry],
        place: usize,
    ) -> Result<(Option<String>, Option<String>), Unread> {
        let entry = entries[place];
        let (old, new) = names(places, entry);
        let is_unknown = |name: &Option<String>| {
            let name = name.as_ref();
            name.is_some_and(|name| !self.known.contains_key(name))
        };
        if is_unknown(&old) || is_unknown(&new) {
            let page = entries[place..].iter().take(AT_ONCE);
            let page =
                page.filter(|entry| entry.is_text && Language::of_file(&entry.path).is_some());
            let page = page.flat_map(|entry| <[_; 2]>::from(names(places, entry)));
            self.known = contents(places.root, page.flatten().collect()).await?;
        }
        let mut take = |name: Option<String>| self.known.remove(&name?).flatten();
        let (old, new) = (take(old), take(new));
        let new = new.or_else(|| of_folder(&Path::new(places.root).join(&entry.path)));
        Ok((old, new))
    }
}

/// What Git calls the two versions of a file.
fn names(places: &Places<'_>, entry: &Entry) -> (Option<String>, Option<String>) {
    let old =
        (entry.change != Change::Added).then(|| format!("{}:{}", places.old, entry.path_before()));
    let new = places.new.map(|new| format!("{new}:{}", entry.path));
    (old, new)
}

async fn contents(
    root: &str,
    names: BTreeSet<String>,
) -> Result<HashMap<String, Option<String>>, Failure> {
    // The command takes one name per line.
    if !names.iter().any(|name| name.contains('\n')) {
        let input = names.iter().map(|name| format!("{name}\n")).collect();
        let batch = Call::new(root, &["cat-file", "--batch"]).input(input);
        let printed = batch.run().await?;
        if !printed.is_cut
            && let Some(found) = read_batch(&printed.bytes, &names)
        {
            return Ok(found);
        }
    }
    let mut found = HashMap::new();
    for name in names {
        let printed = run(root, &["show", &name]).await;
        let text = printed.ok().and_then(|printed| printed.whole("File").ok());
        found.insert(name, text);
    }
    Ok(found)
}

/// `None` if something is not a file, such as another repository inside of this one.
fn read_batch(
    mut printed: &[u8],
    names: &BTreeSet<String>,
) -> Option<HashMap<String, Option<String>>> {
    let mut found = HashMap::new();
    for name in names {
        let end = printed.iter().position(|&byte| byte == b'\n')?;
        let header = String::from_utf8_lossy(&printed[..end]);
        printed = &printed[end + 1..];
        if header.strip_suffix(" missing") == Some(name) {
            found.insert(name.clone(), None);
            continue;
        }
        let (_, size) = header.split_once(" blob ")?;
        let size: usize = size.parse().ok()?;
        let text = String::from_utf8_lossy(printed.get(..size)?);
        found.insert(name.clone(), Some(text.into_owned()));
        printed = printed.get(size + 1..)?;
    }
    Some(found)
}

/// The text of a file in the folder, or where a link leads. `None` if it is not there or too large to color.
fn of_folder(path: &Path) -> Option<String> {
    if let Ok(target) = fs::read_link(path) {
        return Some(target.to_string_lossy().into_owned());
    }
    let mut options = fs::OpenOptions::new();
    // Opening a pipe would wait for somebody to write into it.
    let flags = i32::try_from(OFlags::NONBLOCK.bits()).ok()?;
    let file = options.read(true).custom_flags(flags).open(path).ok()?;
    if !file.metadata().ok()?.is_file() {
        return None;
    }
    let mut bytes = Vec::new();
    let mut file = file.take(MAX_SOURCE_BYTES as u64 + 1);
    file.read_to_end(&mut bytes).ok()?;
    (bytes.len() <= MAX_SOURCE_BYTES).then(|| String::from_utf8_lossy(&bytes).into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_many_files_at_once() {
        let names = ["1:a", "1:b c", "1:gone"].map(String::from).into();
        let printed = b"12ab blob 4\na\nb\n\n34cd blob 0\n\n1:gone missing\n";
        let found = read_batch(printed, &names).unwrap();
        assert_eq!(found["1:a"].as_deref(), Some("a\nb\n"));
        assert_eq!(found["1:b c"].as_deref(), Some(""));
        assert_eq!(found["1:gone"], None);
        assert!(read_batch(b"12ab commit 1\na\n", &names).is_none());
        assert!(read_batch(b"12ab blob 9\na\n", &names).is_none());
    }
}
