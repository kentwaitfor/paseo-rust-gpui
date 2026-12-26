//! Takes the ways that `compare/record-ways.mjs` saw the original take.

use std::time::Duration;

use paseo_hosts::way_finder::{Failed, InUse, Move, Probe, WayFinder};
use paseo_hosts::{Connection, Registry};
use serde_json::{Value, json};

const NOW: &str = "2026-12-25T09:00:00.000Z";

fn way(id: &str) -> Connection {
    let (_, place) = id.split_once(':').unwrap();
    Connection::from_listen(place).unwrap()
}

fn id(way: &Connection) -> String {
    match way {
        Connection::Tcp(direct) => format!("direct:{}", direct.endpoint),
        Connection::Socket(path) => format!("socket:{}", path.as_str()),
        Connection::Relay(_) | Connection::Ssh(_) => unreachable!("there is none"),
    }
}

fn host(told: &Value) -> Registry {
    let ways = told["ways"].as_array().unwrap().iter().map(|id| {
        let id = id.as_str().unwrap();
        match way(id) {
            Connection::Socket(path) => json!({ "type": "directSocket", "path": path.as_str() }),
            _ => json!({ "type": "directTcp", "endpoint": id.strip_prefix("direct:") }),
        }
    });
    let host = json!([{
        "serverId": "one",
        "connections": ways.collect::<Vec<_>>(),
        "preferredConnectionId": told["preferred"],
    }]);
    Registry::read(&host.to_string(), NOW).unwrap()
}

fn time(milliseconds: &Value) -> Option<Duration> {
    milliseconds.as_u64().map(Duration::from_millis)
}

/// What comes of a way now.
fn outcome(how: &Value) -> Result<Duration, Failed> {
    match how.as_str() {
        None => Ok(time(how).unwrap()),
        Some("refused") => Err(Failed::Refused),
        Some(_) => Err(Failed::Unreachable),
    }
}

/// The app around it.
struct App {
    finder: WayFinder,
    in_use: InUse,
}

impl App {
    fn connect(&mut self) {
        self.in_use = InUse {
            is_connected: true,
            round_trip: None,
        };
    }

    fn go(&mut self, then: Option<Move>, manners: &Value) {
        let Some(then) = then else {
            return;
        };
        let how = outcome(&manners[id(&then.to)]).map(|_| ());
        if how.is_ok() {
            self.connect();
        } else if !then.is_better {
            self.in_use.is_connected = false;
        }
        self.finder.moved(&then, how);
    }

    fn active(&self) -> Value {
        self.finder.active().map(id).into()
    }
}

#[test]
fn it_goes_the_ways_that_the_original_goes() {
    let stories = include_str!("original-ways.jsonl");
    assert!(stories.lines().count() >= 300);
    for (number, story) in stories.lines().enumerate() {
        let story: Value = serde_json::from_str(story).unwrap();
        let mut told = host(&story["host"]);
        let mut app = App {
            finder: WayFinder::default(),
            in_use: InUse {
                is_connected: false,
                round_trip: None,
            },
        };
        for (place, step) in story["steps"].as_array().unwrap().iter().enumerate() {
            let at = format!("story {number}, step {place}");
            let (now, manners) = (time(&step["at"]).unwrap(), &step["manners"]);
            app.in_use.round_trip = time(&step["trip"]);
            let looks = match step["does"].as_str().unwrap() {
                "lost" => {
                    app.in_use.is_connected = false;
                    app.finder.lost();
                    false
                }
                "back" => {
                    app.in_use.is_connected = true;
                    false
                }
                "refused" => {
                    app.in_use.is_connected = false;
                    app.finder.refused();
                    true
                }
                "change" => {
                    told = host(&step["host"]);
                    app.finder.follow(now, &told.hosts()[0]);
                    if app.finder.active().is_none() {
                        app.in_use.is_connected = false;
                    }
                    true
                }
                "start" => {
                    app.finder.follow(now, &told.hosts()[0]);
                    true
                }
                _ => true,
            };
            if looks {
                let (tried, then) = app.finder.look(now, app.in_use);
                let rounds = step["rounds"].as_array().unwrap();
                let expected = rounds
                    .first()
                    .map_or(json!([]), |round| round["tried"].clone());
                let tried: Vec<_> = tried.iter().map(id).collect();
                assert_eq!(json!(tried), expected, "{at}");
                assert!(rounds.len() <= 1, "{at}");
                app.go(then, manners);
                let answers = rounds.first().map(|round| &round["answers"]);
                for answer in answers.into_iter().flat_map(|it| it.as_array().unwrap()) {
                    let (tried, how) = (way(answer["way"].as_str().unwrap()), &answer["how"]);
                    if outcome(how).is_ok() && app.finder.opened(&tried).is_some() {
                        app.connect();
                    }
                    let then = app.finder.heard(now, &tried, outcome(how), app.in_use);
                    app.go(then, manners);
                    assert_eq!(app.active(), answer["active"], "{at}, after {answer}");
                }
            }
            assert_eq!(app.active(), step["then"]["active"], "{at}");
            for (id, probe) in step["then"]["probes"].as_object().unwrap() {
                let known = match app.finder.probe(&way(id)) {
                    None | Some(Probe::Pending) => json!("pending"),
                    Some(Probe::Unavailable) => json!("unavailable"),
                    Some(Probe::Available(took)) => json!(took.as_millis()),
                };
                assert_eq!(known, *probe, "{at}, {id}");
            }
        }
    }
}
