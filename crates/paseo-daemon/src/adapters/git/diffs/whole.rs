use paseo_core::git::wording::{Changes, File, LeftOut};

use super::{Comparison, LARGEST_DIFF, LARGEST_FILE, Sides, Unread, root};

/// All changes as one text, for a model.
pub async fn whole(folder: &str, sides: &Sides) -> Result<Changes, Unread> {
    let root = root(folder).await?;
    Comparison::new(&root, sides).await?.whole().await
}

impl Comparison {
    /// First come the files that Git knows, then what was left out of them, then the new files.
    async fn whole(mut self) -> Result<Changes, Unread> {
        self.files.sort_by(|a, b| {
            let key = |path: &str| path.encode_utf16().collect::<Vec<_>>();
            let new = |unknown: Option<u64>| unknown.is_some();
            let (a, b) = ((new(a.unknown), &a.entry), (new(b.unknown), &b.entry));
            (a.0, key(&a.1.path)).cmp(&(b.0, key(&b.1.path)))
        });
        let mut whole = Changes::default();
        let mut remarks = String::new();
        for place in 0..self.files.len() {
            let entry = self.files[place].entry.clone();
            let is_new = self.files[place].unknown.is_some();
            if is_new {
                whole.patch.push_str(&std::mem::take(&mut remarks));
            }
            // A new file that does not fit is cut at the end, and all others are left out.
            let left = match is_new {
                true => LARGEST_FILE,
                false => LARGEST_DIFF.saturating_sub(whole.patch.len()),
            };
            let patch = match entry.is_text {
                true => self.patch(place, LARGEST_FILE, left).await?,
                false => None,
            };
            let left_out = match &patch {
                Some(_) => None,
                None if entry.is_text => Some(LeftOut::TooLarge),
                None => Some(LeftOut::Binary),
            };
            let path = &entry.path;
            let text = match (patch, left_out) {
                (Some(patch), _) => patch.text(),
                (None, Some(LeftOut::Binary)) => format!("# {path}: binary diff omitted\n"),
                (None, _) => format!("# {path}: diff too large omitted\n"),
            };
            match left_out.is_some() && !is_new {
                true => remarks.push_str(&text),
                false => whole.patch.push_str(&text),
            }
            whole.files.push(File {
                path: entry.path,
                change: entry.change,
                added: entry.added,
                deleted: entry.deleted,
                left_out,
            });
        }
        whole.patch.push_str(&remarks);
        let end = whole.patch.floor_char_boundary(LARGEST_DIFF);
        whole.patch.truncate(end);
        Ok(whole)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::files::TestFolder;
    use crate::adapters::git::diffs::{From, To};
    use crate::adapters::git::tests::commands;

    fn sides(from: From, to: To) -> Sides {
        Sides {
            from,
            to,
            are_spaces_ignored: false,
        }
    }

    #[tokio::test]
    async fn new_files_come_after_the_others() {
        let folder = TestFolder::new();
        let path = folder.0.to_str().unwrap();
        let write = |name: &str, text: &str| std::fs::write(folder.0.join(name), text).unwrap();
        for name in ["b", "z", "p"] {
            write(name, "old\n");
        }
        commands(path, &["init -q -b main", "add .", "commit -q -m a"]).await;
        commands(path, &["switch -q -c side"]).await;
        write("b", "new\n");
        write("p", "\0");
        write("a", "one\n");
        write("long", &"x\n".repeat(LARGEST_FILE));
        let changes = whole(path, &sides(From::Commit("HEAD".into()), To::Folder))
            .await
            .unwrap();
        let files = changes.files.iter();
        let files: Vec<_> = files.map(|file| (&*file.path, file.left_out)).collect();
        let expected = [
            ("b", None),
            ("p", Some(LeftOut::Binary)),
            ("a", None),
            ("long", Some(LeftOut::TooLarge)),
        ];
        assert_eq!(files, expected);
        let patch = &changes.patch;
        let at = |text: &str| patch.find(text).unwrap();
        assert!(at("+new") < at("# p: binary diff omitted\n") && at("# p:") < at("+one"));
        assert!(patch.ends_with("# long: diff too large omitted\n"));

        commands(path, &["add a b", "commit -q -m b"]).await;
        let since_main = sides(From::Split("main".into()), To::Commit("HEAD".into()));
        let changes = whole(path, &since_main).await.unwrap();
        assert_eq!(changes.files.len(), 2);
    }
}
