//! Tries the ways to a host and goes the best one.

use std::time::Duration;

use gpui::{Context, FutureExt, Task, Window};
use paseo_client::Failure;
use paseo_client::connection::State;
use paseo_hosts::Connection;
use paseo_hosts::way_finder::{Failed, InUse, LOOK_AGAIN, Move};
use paseo_network::Client;

use super::{Daemons, LinkId, Unreached, address, introduction, patience_for, reach};
use crate::hosts::Destination;

/// How long a daemon has to answer when it is measured.
const MEASURING: Duration = Duration::from_secs(5);

fn in_use(client: &Client) -> InUse {
    let status = client.status();
    InUse {
        is_connected: status.state == State::Connected,
        round_trip: status.round_trip,
    }
}

/// What the finder needs to know of a failure.
fn why(failure: &Unreached) -> Failed {
    match failure {
        Unreached::Refused(_) => Failed::Refused,
        Unreached::Failed { .. } => Failed::Unreachable,
    }
}

impl Daemons {
    /// Looks for a better way again and again, as long as the task is kept.
    pub(super) fn keep_finding(id: LinkId, window: &Window, cx: &Context<Self>) -> Task<()> {
        cx.spawn_in(window, async move |daemons, cx| {
            loop {
                let found = daemons.update_in(cx, |daemons, window, cx| {
                    daemons.find_way(id, window, cx);
                });
                if found.is_err() {
                    return;
                }
                cx.background_executor().timer(LOOK_AGAIN).await;
            }
        })
    }

    pub(super) fn find_way(&mut self, id: LinkId, window: &mut Window, cx: &mut Context<Self>) {
        let now = self.age(cx);
        let Some(link) = self.links.get_mut(&id) else {
            return;
        };
        let hosts = self.hosts.read(cx);
        let host = hosts.at(&link.connection);
        // The only way is tried by the client itself.
        let Some(host) = host.filter(|host| host.connections().len() > 1) else {
            return;
        };
        link.finder.follow(now, host);
        if link.client.status().state == State::Connected {
            link.finder.connected(&link.connection);
        }
        let (host, place) = (host.clone(), Destination::from(host));
        let (ways, then) = link.finder.look(now, in_use(&link.client));
        for connection in ways {
            let known = host.connections().iter();
            if let Some(connection) = known.clone().find(|it| it.is_same_way(&connection)) {
                let place = Destination {
                    connection: connection.clone(),
                    ..place.clone()
                };
                self.try_way(id, place, window, cx);
            }
        }
        self.go(id, then, window, cx);
    }

    fn try_way(&self, id: LinkId, place: Destination, window: &Window, cx: &mut Context<Self>) {
        let Some(link) = self.links.get(&id) else {
            return;
        };
        let way = place.connection.clone();
        let own = link.connection.is_same_way(&way);
        let client = if own {
            // It is on its way there already.
            Some(link.client.clone())
        } else {
            address(&way, place.server.as_ref()).map(|address| {
                let introduction = introduction(&*self.storage, place.password.as_ref());
                let client = Client::start(address, introduction);
                client.set_reconnects(false);
                client
            })
        };
        let patience = patience_for(&way);
        cx.spawn_in(window, async move |daemons, cx| {
            let executor = cx.background_executor().clone();
            let mut took = Err(Failed::Unreachable);
            if let Some(client) = &client {
                match reach(client, patience, &executor).await {
                    // Another daemon can have come to the same address.
                    Ok(()) if own || is_at(client, &place) => {
                        let opened = daemons.update_in(cx, |daemons, window, cx| {
                            daemons.opened(id, &way, window, cx);
                        });
                        if opened.is_ok() {
                            let measured = client.measure(MEASURING).await;
                            took = measured.map_err(|_| Failed::Unreachable);
                        }
                    }
                    Ok(()) => {}
                    Err(failure) => took = Err(why(&failure)),
                }
                if !own {
                    client.close();
                }
            }
            let _ = daemons.update_in(cx, |daemons, window, cx| {
                let now = daemons.age(cx);
                let Some(link) = daemons.links.get_mut(&id) else {
                    return;
                };
                let then = link.finder.heard(now, &way, took, in_use(&link.client));
                daemons.go(id, then, window, cx);
                daemons.tell_settings(cx);
            });
        })
        .detach();
    }

    /// The first way that works is taken at once.
    fn opened(&mut self, id: LinkId, way: &Connection, window: &Window, cx: &mut Context<Self>) {
        if let Some(link) = self.links.get_mut(&id)
            && let Some(then) = link.finder.opened(way)
            // The client itself opened it.
            && !link.connection.is_same_way(way)
        {
            self.go(id, Some(then), window, cx);
        }
    }

    fn go(&mut self, id: LinkId, then: Option<Move>, window: &Window, cx: &mut Context<Self>) {
        let (Some(then), Some(link)) = (then, self.links.get_mut(&id)) else {
            return;
        };
        let host = self.hosts.read(cx).at(&link.connection);
        let way = host.and_then(|host| {
            let way = host.connections().iter();
            let way = way.clone().find(|it| it.is_same_way(&then.to))?;
            Some((way.clone(), address(way, Some(host.server_id()))?))
        });
        let client = link.client.clone();
        // A newer decision takes the place of the last one.
        link.going = cx.spawn_in(window, async move |daemons, cx| {
            let executor = cx.background_executor().clone();
            let went = if let Some((way, to)) = way {
                let going = client.move_to(to);
                match going.with_timeout(patience_for(&way), &executor).await {
                    Ok(Ok(())) => Ok(way),
                    Ok(Err(Failure::Rejected(_))) => Err(Failed::Refused),
                    Ok(Err(_)) | Err(_) => Err(Failed::Unreachable),
                }
            } else {
                Err(Failed::Unreachable)
            };
            let _ = daemons.update_in(cx, |daemons, window, cx| {
                let Some(link) = daemons.links.get_mut(&id) else {
                    return;
                };
                link.finder
                    .moved(&then, went.as_ref().map(|_| ()).map_err(|why| *why));
                if let Ok(way) = went {
                    // It gave up if the daemon refused it on the last way.
                    client.set_reconnects(true);
                    link.connection = way;
                    daemons.describe_hosts(window, cx);
                }
                daemons.tell_settings(cx);
            });
        });
    }

    /// The link got another state.
    pub(super) fn tell_finder(&mut self, id: LinkId, window: &mut Window, cx: &mut Context<Self>) {
        let Some(link) = self.links.get_mut(&id) else {
            return;
        };
        let status = link.client.status();
        if status.state == State::Connected {
            link.finder.connected(&link.connection);
        } else if status.rejection.is_some() && link.finder.is_going(&link.connection) {
            link.finder.refused();
            self.find_way(id, window, cx);
        } else {
            link.finder.lost();
        }
    }

    fn age(&self, cx: &Context<Self>) -> Duration {
        cx.background_executor().now() - self.started
    }
}

fn is_at(client: &Client, place: &Destination) -> bool {
    let status = client.status();
    let there = status.server.as_ref().map(|server| server.server_id.trim());
    there.is_some() && there == place.server.as_ref().map(|server| server.as_str())
}
