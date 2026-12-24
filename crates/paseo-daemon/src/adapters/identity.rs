//! The daemon's own lasting id, kept in `server-id`.

use std::io;
use std::path::Path;

use base64::Engine;
use base64::prelude::BASE64_URL_SAFE_NO_PAD;

use super::files;

/// `chosen` comes from `PASEO_SERVER_ID`. It wins, and is saved only if no id was saved before.
pub fn server_id(home: &Path, chosen: Option<&str>) -> io::Result<String> {
    let path = home.join("server-id");
    let saved = match std::fs::read_to_string(&path) {
        Ok(text) => Some(text.trim().to_owned()).filter(|id| !id.is_empty()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => None,
        Err(error) => return Err(error),
    };
    let chosen = chosen.map(str::trim).filter(|id| !id.is_empty());
    let id = match (chosen, &saved) {
        (Some(chosen), _) => chosen.to_owned(),
        (None, Some(saved)) => saved.clone(),
        (None, None) => format!(
            "srv_{}",
            BASE64_URL_SAFE_NO_PAD.encode(rand::random::<[u8; 9]>())
        ),
    };
    if saved.is_none() {
        files::write_private(&path, &format!("{id}\n"))?;
    }
    Ok(id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_id_lasts_and_a_chosen_one_does_not_replace_it() {
        let home = std::env::temp_dir().join(format!("paseo-id-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir(&home).unwrap();
        let first = server_id(&home, None).unwrap();
        assert!(first.starts_with("srv_") && first.len() == 16, "{first}");
        assert_eq!(server_id(&home, Some("srv_test")).unwrap(), "srv_test");
        assert_eq!(server_id(&home, None).unwrap(), first);
        std::fs::remove_dir_all(&home).unwrap();
    }
}
