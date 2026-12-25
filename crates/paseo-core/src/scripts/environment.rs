//! What a service learns about itself and the others through environment variables.

use std::collections::BTreeMap;

use super::Port;

/// Services whose names look the same in the names of variables, as Paseo tells it.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{0}")]
pub struct NameClash(String);

/// A name as part of the name of a variable.
fn in_capitals(name: &str) -> String {
    let name = name.to_uppercase();
    let words = name.split(|one: char| !one.is_ascii_uppercase() && !one.is_ascii_digit());
    let words: Vec<_> = words.filter(|word| !word.is_empty()).collect();
    words.join("_")
}

pub fn tell_apart<'a>(services: impl IntoIterator<Item = &'a str>) -> Result<(), NameClash> {
    let mut names = Vec::<(String, Vec<&str>)>::new();
    for service in services {
        let name = in_capitals(service);
        match names.iter_mut().find(|(other, _)| *other == name) {
            Some((_, same)) => same.push(service),
            None => names.push((name, vec![service])),
        }
    }
    let clashes = names.iter().filter(|(_, services)| services.len() > 1);
    let clashes = clashes.map(|(name, services)| {
        let services = services.join(", ");
        format!("Service env name collision for {name}: {services}")
    });
    match clashes.collect::<Vec<_>>().as_slice() {
        [] => Ok(()),
        clashes => Err(NameClash(clashes.join("; "))),
    }
}

/// The variables of the service on `own`. `all` has the ports of all services of the workspace, with
/// this one. `alone` says that only this computer reaches the daemon.
pub fn of_service(
    own: Port,
    all: &BTreeMap<String, Port>,
    alone: bool,
) -> BTreeMap<String, String> {
    let url = |port: Port| format!("http://localhost:{port}");
    let host = if alone { "127.0.0.1" } else { "0.0.0.0" };
    let mut variables = BTreeMap::from([
        ("HOST".into(), host.into()),
        ("PASEO_PORT".into(), own.to_string()),
        ("PASEO_URL".into(), url(own)),
    ]);
    for (service, port) in all {
        let name = in_capitals(service);
        variables.insert(format!("PASEO_SERVICE_{name}_PORT"), port.to_string());
        variables.insert(format!("PASEO_SERVICE_{name}_URL"), url(*port));
    }
    variables
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_have_only_capitals_and_digits() {
        for (name, expected) in [
            ("app-server", "APP_SERVER"),
            ("  web.. 2 ", "WEB_2"),
            ("--a--", "A"),
        ] {
            assert_eq!(in_capitals(name), expected);
        }
    }

    #[test]
    fn services_must_have_names_of_their_own() {
        assert_eq!(tell_apart(["app-server", "web"]), Ok(()));
        let clash = tell_apart(["app-server", "web", "app.server"]).unwrap_err();
        let expected = "Service env name collision for APP_SERVER: app-server, app.server";
        assert_eq!(clash.to_string(), expected);
    }

    #[test]
    fn a_service_knows_itself_and_the_others() {
        let all = [("app-server", 3000), ("web", 3001)];
        let all = all.map(|(name, port)| (name.to_owned(), Port(port)));
        let variables = of_service(Port(3001), &all.into(), true);
        let expected = [
            ("HOST", "127.0.0.1"),
            ("PASEO_PORT", "3001"),
            ("PASEO_SERVICE_APP_SERVER_PORT", "3000"),
            ("PASEO_SERVICE_APP_SERVER_URL", "http://localhost:3000"),
            ("PASEO_SERVICE_WEB_PORT", "3001"),
            ("PASEO_SERVICE_WEB_URL", "http://localhost:3001"),
            ("PASEO_URL", "http://localhost:3001"),
        ];
        let variables: Vec<_> = variables.iter().map(|(a, b)| (&**a, &**b)).collect();
        assert_eq!(variables, expected);
        let open = of_service(Port(1), &BTreeMap::new(), false);
        assert_eq!(open["HOST"], "0.0.0.0");
    }
}
