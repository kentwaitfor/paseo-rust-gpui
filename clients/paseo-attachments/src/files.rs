//! What the name of a file tells.

/// Such as "CSV". As in Paseo, a point in the name of a folder counts too.
pub fn file_type(name: &str) -> Option<String> {
    let name = name.split(['#', '?']).next().unwrap_or(name);
    let (_, ending) = name.rsplit_once('.')?;
    Some(ending.to_uppercase()).filter(|ending| !ending.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_ending_is_the_type() {
        assert_eq!(file_type("a.tar.gz").as_deref(), Some("GZ"));
        assert_eq!(file_type("a.png?size=2#x.y").as_deref(), Some("PNG"));
        assert_eq!(file_type("Makefile"), None);
        assert_eq!(file_type("odd."), None);
    }
}
