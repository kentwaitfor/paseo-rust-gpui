//! The ids of subscriptions. The daemon makes them, and only old clients may bring their own.

use thiserror::Error;
use uuid::Uuid;

use super::provider_requests::Form;

/// A client that knows subscriptions with ids named one itself.
#[derive(Debug, Error, PartialEq, Eq)]
#[error("Subscription IDs are assigned by the host")]
pub struct AssignedByHost;

/// The id of a new subscription. An empty name counts as none here.
pub fn new(named: Option<&str>) -> String {
    let named = named.map(str::trim).filter(|named| !named.is_empty());
    named.map_or_else(|| Uuid::new_v4().to_string(), str::to_owned)
}

/// Whether the client may name a subscription like this. As in Paseo, an empty id counts, too.
pub fn allow(form: Form, named: Option<&str>) -> Result<(), AssignedByHost> {
    match named {
        Some(_) if form.old.is_none() => Err(AssignedByHost),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::connections::provider_requests::Old;

    #[test]
    fn only_old_clients_name_their_subscriptions() {
        let modern = Form::default();
        assert_eq!(allow(modern, None), Ok(()));
        for named in ["mine", " ", ""] {
            assert_eq!(allow(modern, Some(named)), Err(AssignedByHost));
        }
        let old = Form {
            old: Some(Old::default()),
            ..Form::default()
        };
        for named in [None, Some("mine"), Some("")] {
            assert_eq!(allow(old, named), Ok(()));
        }
        assert_eq!(new(Some(" mine ")), "mine");
        for named in [None, Some(" "), Some("")] {
            assert!(Uuid::parse_str(&new(named)).is_ok());
        }
    }
}
