use std::fs::File;
use std::io::{self, Read};
use std::path::Path;

use paseo_core::git::{Lines, count_lines, looks_binary};

use super::Report;
use super::command::{Call, Failure};
use super::diffs::LARGEST_FILE;
use super::git;

/// More new files than this are not counted.
const MOST_FILES: usize = 500;
/// How much of a file tells whether it is text.
const START: usize = 16 * 1024;

/// How many lines a checkout changed since it left its base, with everything that is not committed. `None` if
/// there are none, or nothing to compare with.
pub async fn changed_lines(folder: &str, report: &Report) -> Option<Lines> {
    let base = report.base.as_ref();
    let base = base.map(|base| (base.name.as_str(), base.reference.as_deref()));
    let with = Lines::compared_with(report.branch.as_deref()?, base)?;
    let since = git(folder, &["merge-base", &with, "HEAD"]).await?;
    let known = Call::new(folder, &["diff", "--shortstat", &since]);
    let (known, new) = tokio::join!(known.in_english().run(), new_lines(folder));
    Lines::read(&known.ok()?.text(), new.unwrap_or(0))
}

/// The lines in files that Git does not know yet, from this folder on.
async fn new_lines(folder: &str) -> Result<u64, Failure> {
    let list = Call::new(
        folder,
        &["ls-files", "-z", "--others", "--exclude-standard"],
    );
    let list = list.run().await?.text();
    let folder = folder.to_owned();
    let count = move || {
        let files = list.split('\0').filter(|file| !file.is_empty());
        let files = files.take(MOST_FILES);
        // One that cannot be read does not count.
        let lines = files.filter_map(|file| lines_in(&Path::new(&folder).join(file)).ok());
        lines.sum()
    };
    Ok(tokio::task::spawn_blocking(count).await.unwrap_or(0))
}

fn lines_in(file: &Path) -> io::Result<u64> {
    let about = std::fs::metadata(file)?;
    if !about.is_file() || about.len() > LARGEST_FILE as u64 {
        return Ok(0);
    }
    let mut content = Vec::new();
    File::open(file)?.read_to_end(&mut content)?;
    Ok(match looks_binary(&content[..content.len().min(START)]) {
        true => 0,
        false => count_lines(&content),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::files::TestFolder;
    use crate::adapters::git::report;
    use crate::adapters::git::tests::commands as run;

    #[tokio::test]
    async fn counts_what_is_committed_and_what_is_not() {
        let folder = TestFolder::new();
        let path = folder.0.to_str().unwrap();
        let write = |name: &str, text: &[u8]| std::fs::write(folder.0.join(name), text).unwrap();
        let lines = async || {
            let report = report(path, Path::new("/none")).await.unwrap().unwrap();
            let lines = changed_lines(path, &report).await;
            lines.map(|lines| (lines.added, lines.deleted))
        };
        write("file", b"1\n2\n3\n");
        run(path, &["init -q -b main"]).await;
        assert_eq!(lines().await, None);
        run(path, &["add .", "commit -q -m one"]).await;
        write("new", b"1\n2");
        // There is nothing to compare the main branch with.
        assert_eq!(lines().await, None);

        run(path, &["switch -q -c side"]).await;
        assert_eq!(lines().await, Some((2, 0)));
        write("file", b"1\n2\n");
        write("picture", b"\0\n\n\n");
        write("ignored", b"1\n");
        write(".gitignore", b"ignored\n");
        assert_eq!(lines().await, Some((3, 1)));
        run(path, &["add .", "commit -q -m two"]).await;
        assert_eq!(lines().await, Some((3, 1)));
        run(path, &["switch -q main"]).await;
        assert_eq!(lines().await, None);
    }
}
