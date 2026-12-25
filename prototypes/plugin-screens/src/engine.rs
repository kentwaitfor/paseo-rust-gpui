//! Runs one plugin in a JavaScript engine of its own, on a thread of its own.
//!
//! The two sides only send each other messages, so nothing that a plugin does can hold up the
//! window.

use std::cmp::Reverse;
use std::collections::BinaryHeap;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::thread;
use std::time::{Duration, Instant};

use futures::channel::mpsc::{UnboundedReceiver, UnboundedSender, unbounded};
use rquickjs::{
    CatchResultExt, Context, Ctx, FromJs, Function, Object, Runtime, function::IntoArgs,
};
use serde_json::Value;

use crate::icons;
use crate::tree::{Change, NodeId};

/// Built by `tools/build-runtime.mjs`.
const RUNTIME: &str = include_str!("../js/dist/runtime.js");
const MEMORY_LIMIT: usize = 128 << 20;
const STACK: usize = 4 << 20;
/// How long the plugin may keep its thread without a pause.
const PATIENCE: Duration = Duration::from_secs(1);

pub enum Ask {
    /// Show what the plugin added on a surface: one thing, or all of a kind.
    Mount {
        surface: String,
        kind: String,
        id: Option<String>,
    },
    /// Show something of a chat on a surface, if the plugin draws such things. `item` is JSON.
    Show {
        surface: String,
        item: String,
        phase: &'static str,
    },
    /// Run an entry of the Command Center.
    Select(String),
    /// The state of the host, as JSON.
    Update(String),
    Event {
        node: NodeId,
        name: &'static str,
        event: Value,
    },
    /// The host has done what a [`Tell::Call`] asked, or could not.
    Answer {
        call: u32,
        result: Result<Value, String>,
    },
    /// Say how much memory is in use.
    Weigh,
}

pub enum Tell {
    Loaded {
        added: Value,
        took: Duration,
        memory: i64,
    },
    Commit(Vec<Change>),
    Call {
        call: u32,
        name: String,
        input: Value,
    },
    Log {
        level: String,
        text: String,
    },
    /// An event was handled, and what it changed was told before this.
    Handled(Handled),
    /// The bytes in use by the engine.
    Weighs(i64),
    /// The plugin is gone, and why.
    Stopped(String),
}

/// When the engine worked on an event.
#[derive(Debug, Clone, Copy)]
pub struct Handled {
    pub name: &'static str,
    pub begun: Instant,
    pub done: Instant,
}

pub struct Engine {
    asks: mpsc::Sender<Ask>,
}

impl Engine {
    pub fn start(id: String, bundle: String, state: String) -> (Self, UnboundedReceiver<Tell>) {
        let (asks, asked) = mpsc::channel();
        let (tell, told) = unbounded();
        thread::Builder::new()
            .name(format!("plugin {id}"))
            .stack_size(STACK * 2)
            .spawn(move || {
                let end = Plugin::load(&id, bundle, state, tell.clone())
                    .and_then(|mut plugin| plugin.run(&asked));
                if let Err(reason) = end {
                    tell.unbounded_send(Tell::Stopped(reason)).ok();
                }
            })
            .expect("a thread for the plugin");
        (Self { asks }, told)
    }

    /// A plugin that has stopped hears nothing more.
    pub fn ask(&self, ask: Ask) {
        self.asks.send(ask).ok();
    }
}

/// When the engine has to give up what it runs, in nanoseconds since the start. Zero is never.
#[derive(Clone)]
struct Deadline {
    start: Instant,
    at: Arc<AtomicU64>,
}

impl Deadline {
    fn new() -> Self {
        Self {
            start: Instant::now(),
            at: Arc::default(),
        }
    }

    fn set(&self) {
        let at = (self.start.elapsed() + PATIENCE).as_nanos();
        self.at.store(at as u64, Ordering::Relaxed);
    }

    fn clear(&self) {
        self.at.store(0, Ordering::Relaxed);
    }

    fn passed(&self) -> bool {
        let at = self.at.load(Ordering::Relaxed);
        at != 0 && self.start.elapsed().as_nanos() as u64 > at
    }
}

struct Plugin {
    runtime: Runtime,
    context: Context,
    deadline: Deadline,
    tell: UnboundedSender<Tell>,
    timers: BinaryHeap<Reverse<(Instant, u32)>>,
    new_timers: mpsc::Receiver<(Instant, u32)>,
}

impl Plugin {
    fn load(
        id: &str,
        bundle: String,
        state: String,
        tell: UnboundedSender<Tell>,
    ) -> Result<Self, String> {
        let start = Instant::now();
        let runtime = Runtime::new().map_err(|error| error.to_string())?;
        runtime.set_memory_limit(MEMORY_LIMIT);
        runtime.set_max_stack_size(STACK);
        let deadline = Deadline::new();
        let watched = deadline.clone();
        runtime.set_interrupt_handler(Some(Box::new(move || watched.passed())));
        let context = Context::full(&runtime).map_err(|error| error.to_string())?;
        let (set_timer, new_timers) = mpsc::channel();
        let plugin = Self {
            runtime,
            context,
            deadline,
            tell: tell.clone(),
            timers: BinaryHeap::new(),
            new_timers,
        };
        plugin
            .context
            .with(|ctx| provide(&ctx, &tell, set_timer))
            .map_err(|error| error.to_string())?;
        plugin.guard(|ctx| ctx.eval::<(), _>(RUNTIME))?;
        let added: String = plugin.call("load", (bundle, id, state))?;
        let added = serde_json::from_str(&added).map_err(|error| error.to_string())?;
        let memory = plugin.runtime.memory_usage().malloc_size;
        tell.unbounded_send(Tell::Loaded {
            added,
            took: start.elapsed(),
            memory,
        })
        .ok();
        Ok(plugin)
    }

    /// Ends when the host lets go of the [`Engine`].
    fn run(&mut self, asked: &mpsc::Receiver<Ask>) -> Result<(), String> {
        loop {
            self.timers.extend(self.new_timers.try_iter().map(Reverse));
            let wait = self
                .timers
                .peek()
                .map(|Reverse((at, _))| at.saturating_duration_since(Instant::now()));
            let ask = match wait {
                None => asked.recv().map_err(|_| RecvTimeoutError::Disconnected),
                Some(wait) => asked.recv_timeout(wait),
            };
            match ask {
                Ok(ask) => self.answer(ask)?,
                Err(RecvTimeoutError::Disconnected) => return Ok(()),
                Err(RecvTimeoutError::Timeout) => {
                    if let Some(Reverse((_, id))) = self.timers.pop() {
                        self.call::<()>("fireTimer", (id,))?;
                    }
                }
            }
        }
    }

    fn answer(&self, ask: Ask) -> Result<(), String> {
        match ask {
            Ask::Mount { surface, kind, id } => self.call("mount", (surface, kind, id)),
            Ask::Select(id) => self.call("select", (id,)),
            Ask::Update(state) => self.call("update", (state,)),
            Ask::Show {
                surface,
                item,
                phase,
            } => self.call("show", (surface, item, phase)),
            Ask::Event { node, name, event } => {
                let begun = Instant::now();
                self.call::<()>("dispatch", (node.0, name, event.to_string()))?;
                let done = Instant::now();
                let handled = Handled { name, begun, done };
                self.tell.unbounded_send(Tell::Handled(handled)).ok();
                Ok(())
            }
            Ask::Answer { call, result } => {
                let (error, output) = match result {
                    Ok(Value::Null) => (None, None),
                    Ok(output) => (None, Some(output.to_string())),
                    Err(error) => (Some(error), None),
                };
                self.call("answer", (call, error, output))
            }
            Ask::Weigh => {
                self.runtime.run_gc();
                let size = self.runtime.memory_usage().malloc_size;
                self.tell.unbounded_send(Tell::Weighs(size)).ok();
                Ok(())
            }
        }
    }

    fn call<R: for<'js> FromJs<'js> + Default>(
        &self,
        name: &str,
        arguments: impl for<'js> IntoArgs<'js>,
    ) -> Result<R, String> {
        self.guard(|ctx| {
            let plugin: Object = ctx.globals().get("__plugin")?;
            let function: Function = plugin.get(name)?;
            function.call(arguments)
        })
    }

    /// Runs something and all that it leaves to do. An error of the plugin is only written down.
    /// One that says the plugin was cut off ends it.
    fn guard<R: Default>(
        &self,
        run: impl for<'js> FnOnce(Ctx<'js>) -> rquickjs::Result<R>,
    ) -> Result<R, String> {
        self.deadline.set();
        let result = self.context.with(|ctx| {
            run(ctx.clone())
                .catch(&ctx)
                .map_err(|error| error.to_string())
        });
        // An endless chain of promises runs into the deadline too.
        self.context.with(|ctx| {
            while let Err(error) = ctx.drain_jobs() {
                if self.deadline.passed() {
                    break;
                }
                self.log("error", format!("A job that nobody waits for: {error}"));
            }
        });
        let cut_off = self.deadline.passed();
        self.deadline.clear();
        if cut_off {
            return Err(format!("it kept its thread for more than {PATIENCE:?}"));
        }
        match result {
            Ok(value) => Ok(value),
            Err(error) => {
                self.log("error", error);
                // What is left of the plugin could not do anything anymore.
                if self.runtime.memory_usage().malloc_size as usize > MEMORY_LIMIT / 10 * 9 {
                    return Err(format!("it used more than {} MB", MEMORY_LIMIT >> 20));
                }
                Ok(R::default())
            }
        }
    }

    fn log(&self, level: &str, text: String) {
        self.tell
            .unbounded_send(Tell::Log {
                level: level.into(),
                text,
            })
            .ok();
    }
}

/// What JavaScript can ask of Rust. There is nothing else that it can reach.
fn provide(
    ctx: &Ctx,
    tell: &UnboundedSender<Tell>,
    set_timer: mpsc::Sender<(Instant, u32)>,
) -> rquickjs::Result<()> {
    let native = Object::new(ctx.clone())?;
    native.set(
        "system",
        if cfg!(target_os = "macos") {
            "macos"
        } else {
            "linux"
        },
    )?;
    let told = tell.clone();
    native.set(
        "log",
        Function::new(ctx.clone(), move |level: String, text: String| {
            told.unbounded_send(Tell::Log { level, text }).ok();
        })?,
    )?;
    native.set(
        "hasIcon",
        Function::new(ctx.clone(), |name: String| icons::has(&name))?,
    )?;
    let told = tell.clone();
    native.set(
        "commit",
        Function::new(ctx.clone(), move |changes: String| {
            let mut log = |text| {
                told.unbounded_send(Tell::Log {
                    level: "unsupported".into(),
                    text,
                })
                .ok();
            };
            let changes = Change::read(&changes, &mut log);
            told.unbounded_send(Tell::Commit(changes)).ok();
        })?,
    )?;
    let told = tell.clone();
    native.set(
        "call",
        Function::new(
            ctx.clone(),
            move |call: u32, name: String, input: String| {
                let input = serde_json::from_str(&input).unwrap_or_default();
                told.unbounded_send(Tell::Call { call, name, input }).ok();
            },
        )?,
    )?;
    native.set(
        "setTimer",
        Function::new(ctx.clone(), move |id: u32, wait: f64| {
            let wait = Duration::from_secs_f64(wait.clamp(0., 1e9) / 1e3);
            set_timer.send((Instant::now() + wait, id)).ok();
        })?,
    )?;
    ctx.globals().set("__native", native)
}
