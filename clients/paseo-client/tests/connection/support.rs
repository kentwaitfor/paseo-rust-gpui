//! A connection whose daemons and clock the test plays.

use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use paseo_client::cache::{self, Cache, KeptDirectory, Key, Kind};
use paseo_client::chats::{Around, Chats};
use paseo_client::checkouts::Checkouts;
use paseo_client::connection::{Connection, Effect, QuestionId, Settings, SocketId, State};
use paseo_client::daemon_config::{Change, DaemonConfig, Written};
use paseo_client::directory::Directory;
use paseo_client::files::open::OpenFiles;
use paseo_client::frames::Frame;
use paseo_client::hello::{ClientId, Introduction};
use paseo_client::questions::Failure;
use paseo_client::synced::Lists;
use paseo_client::time::Moment;
use paseo_protocol::{SessionOutboundMessage, WSClientType};
use serde_json::{Value, json};

pub fn ms(time: u64) -> Duration {
    Duration::from_millis(time)
}

/// How a daemon takes a ping.
#[derive(Clone, Copy)]
pub enum Pong {
    After(Duration),
    Never,
}

/// What the client did, for the comparison with the original.
pub enum Did {
    Open(usize),
    Close(usize, &'static str),
    Send(usize, Value),
    Effect(Effect),
    /// What somebody was told of a list.
    Told(String),
}

pub struct Rig {
    pub did: Vec<(Moment, Did)>,
    default_pong: Pong,
    pub connection: Connection,
    pub lists: Lists,
    pub directory: Directory,
    pub chats: Chats,
    pub files: OpenFiles,
    pub checkouts: Checkouts,
    pub config: DaemonConfig,
    /// Where those who watch lists write what they are told.
    pub told: Arc<Mutex<Vec<String>>>,
    pub now: Moment,
    sockets: Vec<SocketId>,
    /// What the client did, without what it did to the sockets.
    pub effects: Vec<Effect>,
    pub sent: Vec<(usize, Value)>,
    pub sent_bytes: Vec<(usize, Vec<u8>)>,
    closes: Vec<(usize, u16, &'static str)>,
    pings: Vec<(usize, Duration)>,
    pongs: HashMap<usize, Pong>,
    /// Pongs on their way, by when they arrive.
    coming: Vec<(Duration, usize)>,
    disk: Option<Disk>,
}

/// What the app keeps, and gets back when it starts again.
pub struct Disk {
    host: Arc<str>,
    cache: Cache,
    rows: BTreeMap<Key, String>,
}

impl Default for Disk {
    fn default() -> Self {
        let host: Arc<str> = "srv_test".into();
        let mut cache = Cache::new(cache::LIMIT, []);
        cache.set_hosts([host.clone()].into());
        Self {
            host,
            cache,
            rows: BTreeMap::new(),
        }
    }
}

impl Disk {
    fn write(&mut self) {
        let write = self.cache.next_write();
        self.rows.retain(|key, _| !write.deletes.contains(key));
        self.rows.extend(write.puts.iter().cloned());
        self.cache.written(write);
    }
}

pub fn settings() -> Settings {
    let client = ClientId::new("test").unwrap();
    let mut ids = 0;
    Settings::new(
        "ws://daemon.example/ws".parse().unwrap(),
        Introduction::new(client, WSClientType::Cli),
        move || {
            ids += 1;
            format!("q{ids}")
        },
    )
}

impl Rig {
    pub fn new(settings: Settings) -> Self {
        Self {
            did: vec![],
            default_pong: Pong::After(ms(0)),
            connection: Connection::new(settings),
            lists: Lists::default(),
            directory: Directory::default(),
            chats: Chats::default(),
            files: OpenFiles::default(),
            checkouts: Checkouts::default(),
            config: DaemonConfig::default(),
            told: Arc::default(),
            now: Moment {
                steady: ms(0),
                wall: ms(1_000_000),
            },
            sockets: vec![],
            effects: vec![],
            sent: vec![],
            sent_bytes: vec![],
            closes: vec![],
            pings: vec![],
            pongs: HashMap::new(),
            coming: vec![],
            disk: None,
        }
    }

    /// Starts the app with what was kept. It has to be read first, see [`Self::read_disk`].
    pub fn with_disk(settings: Settings, disk: Disk) -> Self {
        let mut rig = Self::new(settings);
        rig.disk = Some(disk);
        rig.directory.await_kept();
        rig.chats.read_from_disk();
        rig
    }

    pub fn take_disk(&mut self) -> Option<Disk> {
        self.keep();
        self.disk.take()
    }

    fn keep(&mut self) {
        if let Some(disk) = &mut self.disk {
            if let Some(news) = self.directory.take_unkept() {
                disk.cache.follow(&disk.host, news);
            }
            for (agent, content) in self.chats.take_unkept(&self.directory) {
                disk.cache
                    .put(Key::new(&disk.host, Kind::Chat, &agent), content);
            }
            disk.write();
        }
    }

    /// All that waits for the disk gets its answer.
    pub fn read_disk(&mut self) {
        self.keep();
        let rows = self.disk.as_ref().unwrap().rows.clone();
        let rows: Vec<_> = rows.into_iter().collect();
        let (kept, broken) = KeptDirectory::read(&rows);
        assert_eq!(broken, []);
        self.does_with_directory(|directory, connection, now| {
            directory.restore(now, connection, kept);
        });
        loop {
            let reads = self.chats.take_reads();
            if reads.is_empty() {
                break;
            }
            for agent in reads {
                let own = |(key, _): &&(Key, String)| key.kind == Kind::Chat && key.id == agent;
                let row = rows.iter().find(own);
                let kept = row.map(|(_, text)| serde_json::from_str(text).unwrap());
                self.does_with_chats(|chats, around| chats.restore(around, &agent, kept.as_ref()));
            }
        }
    }

    /// Connects to the first daemon, which can do all that the test needs.
    pub fn connected() -> Self {
        Self::connected_with(settings(), Pong::After(ms(0)))
    }

    pub fn connected_with(settings: Settings, pong: Pong) -> Self {
        let mut rig = Self::new(settings);
        rig.pongs.insert(0, pong);
        rig.connect();
        rig.welcome(0);
        assert_eq!(rig.connection.state(), &State::Connected);
        rig.sent.clear();
        rig.effects.clear();
        rig
    }

    pub fn pong(&mut self, daemon: usize, pong: Pong) {
        self.pongs.insert(daemon, pong);
    }

    pub fn pong_by_default(&mut self, pong: Pong) {
        self.default_pong = pong;
    }

    pub fn does(&mut self, act: impl FnOnce(&mut Connection, Moment)) {
        act(&mut self.connection, self.now);
        self.run();
    }

    pub fn does_with_lists(&mut self, act: impl FnOnce(&mut Lists, &mut Connection, Moment)) {
        act(&mut self.lists, &mut self.connection, self.now);
        self.run();
    }

    pub fn does_with_directory(
        &mut self,
        act: impl FnOnce(&mut Directory, &mut Connection, Moment),
    ) {
        act(&mut self.directory, &mut self.connection, self.now);
        self.run();
    }

    pub fn does_with_files(&mut self, act: impl FnOnce(&mut OpenFiles, &mut Connection, Moment)) {
        act(&mut self.files, &mut self.connection, self.now);
        self.run();
    }

    pub fn does_with_checkouts(
        &mut self,
        act: impl FnOnce(&mut Checkouts, &mut Connection, Moment),
    ) {
        act(&mut self.checkouts, &mut self.connection, self.now);
        self.run();
    }

    pub fn follow_config(&mut self) {
        self.config.follow(self.now, &mut self.connection);
        self.run();
    }

    pub fn change_config(&mut self, change: Change, written: Written) {
        self.config
            .change(self.now, &mut self.connection, change, written);
        self.run();
    }

    pub fn does_with_chats(&mut self, act: impl FnOnce(&mut Chats, &mut Around<'_>)) {
        let mut around = Around {
            now: self.now,
            connection: &mut self.connection,
            directory: &mut self.directory,
        };
        act(&mut self.chats, &mut around);
        self.run();
    }

    pub fn connect(&mut self) {
        self.does(Connection::connect);
    }

    pub fn came_to_front(&mut self) {
        self.does(Connection::came_to_front);
    }

    /// Does what the connection says.
    pub fn run(&mut self) {
        while let Some(effect) = self.connection.next_effect() {
            let (now, connection) = (self.now, &mut self.connection);
            let effect = self
                .lists
                .hear(now, connection, effect)
                .and_then(|effect| self.files.hear(now, connection, effect))
                .and_then(|effect| self.checkouts.hear(now, connection, effect))
                .and_then(|effect| self.config.hear(now, connection, effect))
                .and_then(|effect| self.directory.hear(now, connection, effect));
            let mut around = Around {
                now,
                connection,
                directory: &mut self.directory,
            };
            self.chats.follow_directory(&mut around);
            let Some(effect) = effect.and_then(|effect| self.chats.hear(&mut around, effect))
            else {
                continue;
            };
            match effect {
                Effect::Open(socket) => {
                    self.did.push((self.now, Did::Open(self.sockets.len())));
                    self.sockets.push(socket);
                }
                Effect::Close {
                    socket,
                    code,
                    reason,
                } => {
                    let daemon = self.place(socket);
                    self.did.push((self.now, Did::Close(daemon, reason)));
                    self.closes.push((daemon, code, reason));
                }
                Effect::Send(socket, Frame::Binary(bytes)) => {
                    let daemon = self.place(socket);
                    self.sent_bytes.push((daemon, bytes));
                }
                Effect::Send(socket, Frame::Text(json)) => {
                    let daemon = self.place(socket);
                    let message: Value = serde_json::from_str(&json).unwrap();
                    self.did
                        .push((self.now, Did::Send(daemon, message.clone())));
                    if message["type"] == "ping" {
                        self.pings.push((daemon, self.now.steady));
                        match self
                            .pongs
                            .get(&daemon)
                            .copied()
                            .unwrap_or(self.default_pong)
                        {
                            Pong::Never => {}
                            Pong::After(delay) if !delay.is_zero() => {
                                self.coming.push((self.now.steady + delay, daemon));
                            }
                            Pong::After(_) => self.say_pong(daemon),
                        }
                    } else {
                        self.sent.push((daemon, message));
                    }
                }
                other => {
                    self.did.push((self.now, Did::Effect(other.clone())));
                    self.effects.push(other);
                }
            }
        }
        for line in self.told.lock().unwrap().drain(..) {
            self.did.push((self.now, Did::Told(line)));
        }
        self.keep();
    }

    fn place(&self, socket: SocketId) -> usize {
        self.sockets.iter().position(|one| *one == socket).unwrap()
    }

    pub fn advance(&mut self, time: u64) {
        let end = self.now.steady + ms(time);
        loop {
            let pong = self.coming.iter().map(|(due, _)| *due).min();
            let wake = self.connection.wake_at();
            let lists = self.lists.wake_at();
            let checkouts = self.checkouts.wake_at();
            let chats = self.chats.wake_at();
            let directory = self.directory.wake_at();
            let next = [wake, lists, checkouts, directory, chats, pong]
                .into_iter()
                .flatten()
                .min();
            let Some(next) = next.filter(|next| *next <= end) else {
                break;
            };
            self.go_to(next);
            if pong == Some(next) {
                let first = self.coming.iter().position(|(due, _)| *due == next);
                let (_, daemon) = self.coming.remove(first.unwrap());
                self.say_pong(daemon);
            } else if wake == Some(next) {
                self.does(Connection::tick);
            } else if lists == Some(next) {
                self.does_with_lists(|lists, connection, now| lists.tick(now, connection));
            } else if checkouts == Some(next) {
                self.does_with_checkouts(|checkouts, connection, now| {
                    checkouts.tick(now, connection);
                });
            } else if directory == Some(next) {
                self.does_with_directory(|directory, connection, now| {
                    directory.tick(now, connection);
                });
            } else {
                self.chats.tick(self.now);
            }
        }
        self.go_to(end);
    }

    fn go_to(&mut self, steady: Duration) {
        self.now.wall += steady.saturating_sub(self.now.steady);
        self.now.steady = self.now.steady.max(steady);
    }

    /// The system sleeps. Only the wall clock goes on.
    pub fn sleep(&mut self, time: u64) {
        self.now.wall += ms(time);
    }

    pub fn open(&mut self, daemon: usize) {
        let socket = self.sockets[daemon];
        self.does(|connection, _| connection.opened(socket));
    }

    /// The daemon takes the client in.
    pub fn welcome(&mut self, daemon: usize) {
        self.open(daemon);
        self.say(
            daemon,
            &server_info(&json!({ "binaryChunkingV1": true, "ownedSubscriptions": true, "canonicalSubmittedPrompts": true })),
        );
    }

    pub fn receive(&mut self, daemon: usize, frame: Frame) {
        let socket = self.sockets[daemon];
        self.does(|connection, now| connection.received(now, socket, frame));
    }

    pub fn say_pong(&mut self, daemon: usize) {
        self.receive(daemon, Frame::Text(r#"{"type":"pong"}"#.into()));
    }

    pub fn say(&mut self, daemon: usize, message: &Value) {
        let json = json!({ "type": "session", "message": message }).to_string();
        self.receive(daemon, Frame::Text(json));
    }

    /// A part of a large message.
    pub fn say_chunk(&mut self, daemon: usize, first: bool) {
        let mut frame = vec![0x31, 1, 0, u8::from(first)];
        frame.extend([b' '; 1000]);
        self.receive(daemon, Frame::Binary(frame));
    }

    pub fn fail(&mut self, daemon: usize, reason: Option<&str>) {
        let socket = self.sockets[daemon];
        self.does(|connection, now| connection.failed(now, socket, reason));
    }

    pub fn close(&mut self, daemon: usize, code: Option<u16>, reason: &str) {
        let socket = self.sockets[daemon];
        self.does(|connection, now| connection.closed(now, socket, code, reason));
    }

    pub fn attempts(&self) -> usize {
        self.sockets.len()
    }

    /// When this daemon got pings, in milliseconds.
    pub fn pings(&self, daemon: usize) -> Vec<u128> {
        let own = self.pings.iter().filter(|(to, _)| *to == daemon);
        own.map(|(_, at)| at.as_millis()).collect()
    }

    pub fn closes(&self, daemon: usize) -> Vec<(u16, &'static str)> {
        let own = self.closes.iter().filter(|(to, ..)| *to == daemon);
        own.map(|(_, code, reason)| (*code, *reason)).collect()
    }

    pub fn is_connected(&self) -> bool {
        self.connection.state() == &State::Connected
    }

    /// The last request that this daemon got.
    pub fn asked(&self, daemon: usize) -> &Value {
        let mut sent = self.sent.iter().rev();
        &sent.find(|(to, _)| *to == daemon).unwrap().1["message"]
    }

    pub fn answer(&self, id: QuestionId) -> Option<&Result<Arc<SessionOutboundMessage>, Failure>> {
        self.effects.iter().find_map(|effect| match effect {
            Effect::Answer(answered, result) if *answered == id => Some(result),
            _ => None,
        })
    }

    pub fn settled(&self) -> Vec<&Result<(), Failure>> {
        let settled = self.effects.iter().filter_map(|effect| match effect {
            Effect::Settled(result) => Some(result),
            _ => None,
        });
        settled.collect()
    }
}

pub fn server_info(features: &Value) -> Value {
    json!({
        "type": "status",
        "payload": {
            "status": "server_info", "serverId": "srv_test",
            "hostname": null, "version": null, "features": features,
        },
    })
}

/// The requests that the client made in a story. Their IDs are random, so a story has numbers.
#[derive(Default)]
pub struct Requests(Vec<String>);

impl Requests {
    /// Puts the IDs into what a daemon says.
    pub fn name_in(&self, mut text: String) -> String {
        // From the last one, because the first is also the start of the tenth.
        for (number, id) in self.0.iter().enumerate().rev() {
            text = text.replace(&format!("request-{number}"), id);
        }
        text
    }

    /// What the client asked for since the last time. Nobody waits for the order between what it
    /// asks at once: first for lists, then for chats, and then for pages of one after the other.
    pub fn take(&mut self, rig: &mut Rig) -> Vec<Value> {
        self.take_in_order(rig, |text| {
            (text("type").contains("timeline"), text("agentId"))
        })
    }

    /// The same, by kind of request and then by folder.
    pub fn take_by_kind(&mut self, rig: &mut Rig) -> Vec<Value> {
        self.take_in_order(rig, |text| (text("type"), text("cwd")))
    }

    /// The same, by what they are about, as `record-directory.mjs` has them.
    pub fn take_by_content(&mut self, rig: &mut Rig) -> Vec<Value> {
        let messages = std::mem::take(&mut rig.sent).into_iter();
        let own = messages.filter(|(_, message)| message["type"] == "session");
        let mut requests: Vec<_> = own
            .map(|(_, mut message)| message["message"].take())
            .collect();
        requests.sort_by_cached_key(|request| {
            let text = |value: &Value| value.as_str().unwrap_or_default().to_owned();
            let agents = request["agentIds"].as_array().into_iter().flatten();
            let agents: Vec<_> = agents.map(text).collect();
            let is_live = !request["subscribe"].is_null();
            [
                text(&request["type"]),
                text(&request["agentId"]),
                agents.join(","),
                text(&request["events"][0]),
                text(&request["subscriptionId"]),
                text(&request["page"]["cursor"]),
                if is_live { "live" } else { "" }.into(),
            ]
            .join(" ")
        });
        for request in &mut requests {
            let id = request.as_object_mut().unwrap().remove("requestId");
            self.0.push(id.unwrap().as_str().unwrap().to_owned());
        }
        requests
    }

    fn take_in_order<K: Ord>(
        &mut self,
        rig: &mut Rig,
        place: impl Fn(&dyn Fn(&str) -> String) -> K,
    ) -> Vec<Value> {
        let mut sent = std::mem::take(&mut rig.sent);
        sent.retain(|(_, message)| message["type"] == "session");
        sent.sort_by_key(|(_, message)| {
            place(&|name| {
                let text = message["message"][name].as_str();
                text.unwrap_or_default().to_owned()
            })
        });
        sent.into_iter()
            .map(|(_, mut message)| {
                let mut request = message["message"].take();
                let id = request.as_object_mut().unwrap().remove("requestId");
                self.0.push(id.unwrap().as_str().unwrap().to_owned());
                request
            })
            .collect()
    }
}
