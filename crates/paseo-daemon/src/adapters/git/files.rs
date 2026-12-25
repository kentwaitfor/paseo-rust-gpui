use super::Failure;
use super::command::Call;

/// Gives a file or folder in `folder` another name, also in the index. `false` if Git does not know
/// it, so that nothing happened.
pub async fn rename_file(folder: &str, from: &str, to: &str) -> Result<bool, Failure> {
    let inside = Call::new(folder, &["rev-parse", "--is-inside-work-tree"]);
    // Outside of a repository Git ends with this number.
    if inside.also_fine(128).run().await?.bytes.is_empty() {
        return Ok(false);
    }
    let known = Call::new(folder, &["ls-files", "-z"]).about([from]);
    if known.run().await?.bytes.is_empty() {
        return Ok(false);
    }
    let rename = Call::new(folder, &["mv", "--", from, to]);
    rename.changes().run().await?;
    Ok(true)
}
