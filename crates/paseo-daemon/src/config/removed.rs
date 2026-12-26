//! Settings that an older Paseo had. They do nothing, and the log says so.

use serde_json::Value;

const VARIABLES: [&str; 3] = [
    "PASEO_SERVICE_PROXY_ENABLED",
    "PASEO_SERVICE_PROXY_LISTEN",
    "PASEO_SERVICE_PROXY_PUBLIC_BASE_URL",
];

/// In the words of Paseo 0.22.4.
pub fn warnings(saved: &Value, variable: impl Fn(&str) -> Option<String>) -> Vec<String> {
    let mut warnings = vec![];
    if saved.pointer("/daemon/serviceProxy").is_some() {
        warnings.push(
            "`daemon.serviceProxy` was removed in favor of tunnel providers and is now ignored."
                .into(),
        );
    }
    let set: Vec<_> = VARIABLES
        .into_iter()
        .filter(|name| variable(name).is_some())
        .collect();
    let (was, is) = match set.len() {
        0 => return warnings,
        1 => ("was", "is"),
        _ => ("were", "are"),
    };
    let names = set.join(", ");
    warnings.push(format!(
        "{names} {was} removed in favor of tunnel providers and {is} now ignored."
    ));
    warnings
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    // From Paseo 0.22.4, packages/server/src/server/config-relay.test.ts.
    #[test]
    fn settings_for_the_old_proxy_of_services_are_named() {
        let proxy = json!({ "enabled": true, "listen": "127.0.0.1:9999" });
        let saved = json!({ "daemon": { "serviceProxy": proxy } });
        assert_eq!(
            warnings(&saved, |_| None),
            ["`daemon.serviceProxy` was removed in favor of tunnel providers and is now ignored."]
        );
        let none = json!({ "version": 1 });
        assert!(warnings(&none, |_| None).is_empty());

        let set = |names: &'static [&str]| {
            warnings(&none, move |name| {
                names.contains(&name).then(|| "false".to_owned())
            })
        };
        assert_eq!(
            set(&[
                "PASEO_SERVICE_PROXY_ENABLED",
                "PASEO_SERVICE_PROXY_PUBLIC_BASE_URL"
            ]),
            [
                "PASEO_SERVICE_PROXY_ENABLED, PASEO_SERVICE_PROXY_PUBLIC_BASE_URL were removed in \
                 favor of tunnel providers and are now ignored."
            ]
        );
        assert_eq!(
            set(&["PASEO_SERVICE_PROXY_LISTEN"]),
            [
                "PASEO_SERVICE_PROXY_LISTEN was removed in favor of tunnel providers and is now ignored."
            ]
        );
    }
}
