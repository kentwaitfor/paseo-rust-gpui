// Runs the window with a real pointer and real keys, and checks what the page heard and what is seen.
//
//   node try.mjs <x11|wayland> <scale> <folder of the browser's program> <folder for its data and pictures> [element-selector.ts]
//
// It needs Xvfb, ImageMagick and xdotool, and weston for Wayland. TRIAL_SCREEN=:1 uses an X server that runs already
// instead of Xvfb, such as one that draws with a graphics card. It has to be at least 2640 by 1900 for scale 2.
//
// The last file is Paseo's packages/app/src/desktop/browser/pane/element-selector.electron.ts. With it, picking
// elements is tried too.
import { spawn, execFileSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import { createRequire } from "node:module";
import { createInterface } from "node:readline";
import { pathToFileURL } from "node:url";

const [system, scaleText, programs, data, selectorFile] = process.argv.slice(2);
const scale = Number(scaleText);
const here = import.meta.dirname;
const DISPLAY = process.env.TRIAL_SCREEN ?? ":79";
const sleep = (time) => new Promise((done) => setTimeout(done, time));
const started = [];
function start(program, args, options = {}) {
  const child = spawn(program, args, { stdio: "ignore", ...options });
  started.push(child);
  return child;
}
let failed = 0;
function check(what, good, more = "") {
  if (!good) failed++;
  console.log(`${good ? "ok  " : "FAIL"} ${what} ${more === "" ? "" : JSON.stringify(more)}`);
}
const note = (what, value) => console.log(`     ${what}: ${typeof value === "string" ? value : JSON.stringify(value)}`);

fs.mkdirSync(data, { recursive: true });
if (!process.env.TRIAL_SCREEN) start("Xvfb", [DISPLAY, "-screen", "0", "2800x2000x24", "-nolisten", "tcp"]);
await sleep(1000);
const [WIDTH, HEIGHT] = execFileSync("xdotool", ["getdisplaygeometry"], { env: { ...process.env, DISPLAY } })
  .toString().trim().split(" ").map(Number);
const env = { ...process.env, DISPLAY, WAYLAND_DISPLAY: "", GPUI_X11_SCALE_FACTOR: scaleText };
if (system === "wayland") {
  // The path of its socket has to be short.
  const XDG_RUNTIME_DIR = fs.mkdtempSync(path.join(process.env.HOME, ".trial-"));
  process.on("exit", () => fs.rmSync(XDG_RUNTIME_DIR, { recursive: true, force: true }));
  start("weston", ["--backend=x11-backend.so", "--width=1300", "--height=940", `--scale=${scale}`,
    "--socket=trial", "--idle-time=0"], { env: { ...process.env, DISPLAY, XDG_RUNTIME_DIR } });
  Object.assign(env, { XDG_RUNTIME_DIR, WAYLAND_DISPLAY: "trial" });
  delete env.DISPLAY;
  await sleep(2000);
}
if (process.env.INPUT_METHOD) {
  // An fcitx5 of its own, with a fresh configuration: Ctrl+Space switches between the keyboard and Mozc.
  const config = path.join(data, "input-method");
  fs.mkdirSync(path.join(config, "fcitx5"), { recursive: true });
  fs.writeFileSync(path.join(config, "fcitx5/profile"), "[Groups/0]\nName=Default\nDefault Layout=us\nDefaultIM=mozc\n\n"
    + "[Groups/0/Items/0]\nName=keyboard-us\n\n[Groups/0/Items/1]\nName=mozc\n\n[GroupOrder]\n0=Default\n");
  // The page shows what is being written, and not a window of fcitx5.
  fs.mkdirSync(path.join(config, "fcitx5/conf"), { recursive: true });
  fs.writeFileSync(path.join(config, "fcitx5/conf/xim.conf"), "UseOnTheSpot=True\n");
  start("dbus-run-session", ["--", "fcitx5", "--disable=wayland,waylandim,notifications"],
    { env: { ...process.env, DISPLAY, WAYLAND_DISPLAY: "", XDG_CONFIG_HOME: config } });
  Object.assign(env, { XMODIFIERS: "@im=fcitx" });
  await sleep(2500);
}

const window = start(path.join(here, "../target/release/browser-window"),
  [path.join(programs, "paseo-browser-host"), path.join(data, "profile"), pathToFileURL(path.join(here, "page.html")).href],
  { env: { ...env, LD_LIBRARY_PATH: programs }, stdio: ["pipe", "pipe", fs.openSync(path.join(data, "errors.txt"), "w")] });
const told = [];
const answers = new Map();
createInterface({ input: window.stdout }).on("line", (line) => {
  const tell = JSON.parse(line);
  told.push(tell);
  if (tell.type === "result") answers.get(tell.id)?.(tell.result);
});
window.on("exit", (code) => told.push({ type: "windowGone", code }));
const ask = (message) => window.stdin.write(`${JSON.stringify(message)}\n`);
let last = 0;
const run = (script) => new Promise((done, fail) => {
  const id = ++last;
  answers.set(id, ({ Ok, Err }) => (Err === undefined ? done(Ok) : fail(new Error(Err))));
  setTimeout(() => fail(new Error(`no answer: ${script.slice(0, 60)}`)), 8000);
  ask({ type: "run", id, script });
});
async function until(what, good, time = 15000) {
  for (const end = Date.now() + time; Date.now() < end; await sleep(50)) {
    const value = await good();
    if (value) return value;
  }
  throw new Error(`waited for ${what}`);
}
const toldOf = (type, from = 0) => told.slice(from).find((tell) => tell.type === type);
const xdo = (...args) => execFileSync("xdotool", args.map(String), { env: { ...process.env, DISPLAY } });
function look(name) {
  const file = path.join(data, `${system}-${scale}-${name}.png`);
  execFileSync("import", ["-window", "root", file], { env: { ...process.env, DISPLAY } });
  const pixels = execFileSync("convert", [file, "-depth", "8", "rgba:-"], { maxBuffer: 1 << 28 });
  return (x, y) => [...pixels.subarray((y * WIDTH + x) * 4, (y * WIDTH + x) * 4 + 3)];
}
const heard = (type) => run(`heard.filter((one) => one.type === ${JSON.stringify(type)})`);
const forget = () => run("heard.length = 0");
const middle = (selector) => run(`(() => { const r = document.querySelector(${JSON.stringify(selector)}).getBoundingClientRect();
  return [r.x + r.width / 2, r.y + r.height / 2] })()`);

try {
  const beginning = Date.now();
  await until("the browser", () => toldOf("ready"));
  note("Chromium", toldOf("ready").version);
  note("the window draws with", toldOf("graphics") ?? "unknown");
  await until("the page", () => told.some((tell) => tell.type === "title" && tell.title === "Trial"));
  note("from start to the title, ms", Date.now() - beginning);
  // There is no window manager to do this, and GPUI draws a window behind others only 20 times a second.
  if (system === "x11") {
    xdo("mousemove", WIDTH / 2, HEIGHT / 2);
    xdo("windowfocus", String(xdo("getmouselocation", "--shell")).match(/WINDOW=(\d+)/)[1]);
  }
  await sleep(1500);

  const page = look("page");
  let origin;
  for (let y = 0; y < HEIGHT && !origin; y++) for (let x = 0; x < WIDTH; x++) {
    if (page(x, y).join() === "255,0,255") { origin = [x, y]; break; }
  }
  check("the page is seen", !!origin, origin);
  const square = page(origin[0] + 20 * scale - 1, origin[1] + 20 * scale - 1).join() === "255,0,255"
    && page(origin[0] + 20 * scale, origin[1]).join() !== "255,0,255";
  check("each pixel of the page is one of the screen", square);
  check("the page knows the scale", (await run("devicePixelRatio")) === scale, await run("[devicePixelRatio, innerWidth, innerHeight]"));
  const move = async ([x, y]) => { xdo("mousemove", Math.round(origin[0] + x * scale), Math.round(origin[1] + y * scale)); await sleep(150); };

  if (system === "x11") {
    const id = String(xdo("getmouselocation", "--shell")).match(/WINDOW=(\d+)/)[1];
    const inner = await run("[innerWidth, innerHeight]");
    xdo("windowsize", id, 900 * scale, 700 * scale);
    await sleep(700);
    const smaller = await run("[innerWidth, innerHeight]");
    look("smaller");
    xdo("windowsize", id, inner[0] * scale, (inner[1] + 36) * scale);
    await sleep(700);
    check("the page takes the size of the window", smaller[0] === 900 && (await run("innerWidth")) === inner[0], [inner, smaller]);
  }

  const button = await middle("#count");
  await move(button);
  check("the pointer lies over the button", (await run("document.querySelector('#count').matches(':hover')")) === true);
  xdo("click", 1);
  await sleep(200);
  const [click] = await heard("click");
  check("a click reaches the right place", click && Math.abs(click.x - button[0]) <= 1 && Math.abs(click.y - button[1]) <= 1, [click?.x, click?.y, button]);
  check("the button counted once", (await run("count.textContent")) === "1");
  check("the pointer has a new shape over text", await (async () => { await move(await middle("#text")); return told.some((tell) => tell.type === "cursor" && tell.cursor === "text"); })());

  xdo("click", 1);
  const typing = told.length;
  xdo("type", "--delay", "120", "Hello, World?");
  await sleep(500);
  check("letters are typed", (await run("text.value")) === "Hello, World?", await run("text.value"));
  const times = told.slice(typing).filter((tell) => tell.type === "typed").map((tell) => tell.milliseconds).sort((a, b) => a - b);
  note("from a key to its picture, ms (least, middle, most)", [times[0], times[times.length >> 1], times.at(-1)].map((time) => Math.round(time)));
  await forget();
  xdo("key", "BackSpace");
  xdo("key", "Left");
  xdo("key", "Left");
  xdo("key", "Delete");
  await sleep(200);
  check("Backspace, the arrows and Delete work once each", (await run("text.value")) === "Hello, Word", await run("text.value"));
  note("keys", (await heard("keydown")).map((one) => `${one.key}/${one.code}`).join(" "));
  xdo("key", "ctrl+a");
  xdo("key", "x");
  await sleep(200);
  check("Ctrl+A selects all", (await run("text.value")) === "x", await run("text.value"));
  await move(await middle("#area"));
  xdo("click", 1);
  xdo("type", "a");
  xdo("key", "Return");
  xdo("type", "b");
  await sleep(200);
  check("Enter makes a new line", (await run("area.value")) === "a\nb", await run("area.value"));
  xdo("key", "Tab");
  await sleep(200);
  check("Tab goes to the next field", (await run("document.activeElement.id")) === "choice");

  ask({ type: "focus", focused: true });
  await run("area.value = ''; area.focus()");
  ask({ type: "compose", text: "にほn", selected: [3, 3] });
  await sleep(300);
  look("composing");
  const letters = told.filter((tell) => tell.type === "composition" && tell.letters.length === 3).at(-1);
  check("the place of the letters is known", !!letters, letters?.letters[2]);
  ask({ type: "commit", text: "日本" });
  await sleep(300);
  check("an input method writes", (await run("area.value")) === "日本", await run("area.value"));

  if (process.env.INPUT_METHOD) {
    await run("area.value = ''; area.focus()");
    xdo("key", "ctrl+space");
    await sleep(700);
    for (const letter of "nihongo") { xdo("key", letter); await sleep(80); }
    await sleep(500);
    look("mozc");
    note("while composing", await run("area.value"));
    xdo("key", "space");
    await sleep(500);
    look("mozc-choice");
    xdo("key", "Return");
    await sleep(400);
    check("Japanese is typed with a real input method", (await run("area.value")) === "日本語", await run("area.value"));
    xdo("key", "ctrl+space");
    await sleep(300);
  }

  const choice = await middle("#choice");
  await move(choice);
  xdo("click", 1);
  await sleep(500);
  look("choice");
  await move([choice[0], choice[1] + 50]);
  xdo("click", 1);
  await sleep(300);
  check("a list opens and takes a click", (await run("choice.value")) !== "One", await run("choice.value"));

  await forget();
  xdo("click", 5);
  await sleep(500);
  check("the wheel moves the page", (await run("scrollY")) > 0, [await run("scrollY"), (await heard("wheel"))[0]?.by]);
  await run("scrollTo(0, 0)");

  await move(await middle("#card"));
  xdo("click", 3);
  await sleep(300);
  look("menu");
  xdo("key", "Escape");
  await move([700, 300]);
  xdo("click", 1);
  await sleep(200);

  if (selectorFile) {
    const source = fs.readFileSync(selectorFile, "utf8");
    const from = source.indexOf("return `", source.indexOf("function buildElementSelectorScript")) + 8;
    const code = source.slice(from, source.indexOf("`;", from));
    const script = new Function("token", `return \`${code}\``)('"trial"');
    const pick = `JSON.stringify(window.__paseoSelectorResult)`;
    note("Paseo's script", await run(script));
    await move(await middle("#card b"));
    await sleep(200);
    look("pick");
    xdo("click", 1);
    await sleep(300);
    const mine = JSON.parse(await run(pick));
    const { chromium } = createRequire(path.join(here, "../../../parity/package.json"))("playwright");
    const other = await chromium.launch();
    const { width, height } = await run("({ width: innerWidth, height: innerHeight })");
    const tab = await other.newPage({ viewport: { width, height }, deviceScaleFactor: scale });
    await tab.goto(pathToFileURL(path.join(here, "page.html")).href);
    await tab.evaluate(script);
    await tab.locator("#card b").click();
    const theirs = JSON.parse(await tab.evaluate(pick));
    await other.close();
    // The two are different versions, which place some letters half a point apart.
    const near = (one, other) => Object.keys(other).every((side) => Math.abs(one?.[side] - other[side]) <= 1);
    const same = (key) => key === "boundingRect" ? near(mine?.[key], theirs[key]) : JSON.stringify(mine?.[key]) === JSON.stringify(theirs[key]);
    const differing = Object.keys(theirs).filter((key) => !same(key));
    check("picking an element gives the same as in another Chromium", mine && !differing.length, differing.map((key) => [key, mine?.[key], theirs[key]]));
    note("picked", mine?.selector);
  }

  // What runs now, from the system's own list.
  const programsOf = () => execFileSync("ps", ["-eo", "pid=,ppid=,args="]).toString().trim().split("\n")
    .map((line) => line.trim().match(/^(\d+)\s+(\d+)\s+(.*)$/)).filter((one) => one?.[3].startsWith(path.join(programs, "paseo-browser-host")))
    .map(([, pid, parent, args]) => ({ pid, parent, kind: kindOf(pid, args), args }));
  // All that a zygote starts keeps its arguments, so only the names of the threads tell what it is.
  function kindOf(pid, args) {
    const type = args.match(/--type=([\w-]+)/)?.[1] ?? "browser";
    if (type !== "zygote") return type;
    const threads = fs.readdirSync(`/proc/${pid}/task`).map((id) => fs.readFileSync(`/proc/${pid}/task/${id}/comm`, "utf8").trim());
    if (threads.includes("VizCompositorTh")) return "gpu";
    if (threads.includes("Compositor")) return "renderer";
    return threads.length > 1 ? "utility" : "zygote";
  }
  const all = programsOf();
  const memory = (pid) => {
    const value = fs.readFileSync(`/proc/${pid}/smaps_rollup`, "utf8").match(/^Pss:\s+(\d+)/m);
    return value ? value[1] / 1024 : 0;
  };
  let sum = 0;
  for (const one of all) {
    let megabytes = null;
    try { megabytes = memory(one.pid); sum += megabytes; } catch {}
    const status = fs.readFileSync(`/proc/${one.pid}/status`, "utf8");
    note(one.kind, { megabytes: megabytes && Math.round(megabytes), seccomp: status.match(/Seccomp:\s+(\d)/)[1], spaces: status.match(/NSpid:\s+(.*)/)[1].split("\t").length });
  }
  note("memory of Chromium, MB, shared parts counted once", Math.round(sum));
  note("memory of the window, MB", Math.round(memory(window.pid)));
  const page_ = all.filter((one) => one.kind === "renderer").sort((a, b) => memory(b.pid) - memory(a.pid))[0];
  check("the program with the page is in the sandbox", /Seccomp:\s+2/.test(fs.readFileSync(`/proc/${page_.pid}/status`, "utf8")) && !all.some((one) => one.args.includes("no-sandbox")));

  const used = (pid) => fs.readFileSync(`/proc/${pid}/stat`, "utf8").replace(/.*\) /, "").split(" ").slice(11, 13).reduce((a, b) => a + +b, 0);
  await run("document.documentElement.classList.add('run')");
  await sleep(1500);
  const speeds = told.length;
  const before = all.map((one) => used(one.pid));
  const windowBefore = [used(window.pid), used(`${window.pid}/task/${window.pid}`)];
  const ticking = run(`new Promise((done) => { let n = 0; const from = performance.now(); (function tick() { n++;
    performance.now() - from < 4000 ? requestAnimationFrame(tick) : done(n / 4) })() })`);
  await sleep(4000);
  all.forEach((one, at) => note(`moving page: ${one.kind}, % of a core`, Math.round((used(one.pid) - before[at]) / 4)));
  note("moving page: window, % of a core (all, its main thread)", [used(window.pid) - windowBefore[0], used(`${window.pid}/task/${window.pid}`) - windowBefore[1]].map((ticks) => Math.round(ticks / 4)));
  note("moving page: pictures a second in the page", await ticking);
  note("moving page: pictures a second in the window", told.slice(speeds).filter((tell) => tell.type === "speed").map((tell) => [+tell.pictures.toFixed(1), +tell.copying.toFixed(2)]));
  look("moving");
  await run("document.documentElement.classList.remove('run')");

  let from = told.length;
  process.kill(page_.pid, "SIGKILL");
  await until("the notice", () => toldOf("pageCrashed", from));
  await sleep(500);
  look("page-crashed");
  xdo("mousemove", origin[0] + 600 * scale, origin[1] + 420 * scale);
  xdo("click", 1);
  await sleep(1500);
  check("after a crash of the page, Reload brings it back", (await run("count.textContent").catch(String)) === "0");
  from = told.length;
  process.kill(programsOf().find((one) => one.kind === "browser").pid, "SIGKILL");
  await until("the notice", () => toldOf("browserGone", from));
  await sleep(500);
  look("browser-gone");
  check("the window goes on without the browser", window.exitCode === null);
  xdo("click", 1);
  await until("a new browser", () => toldOf("ready", from));
  await sleep(1500);
  check("after a crash of the browser, Reload starts it again", (await run("count.textContent").catch(String)) === "0");
  check("nothing is left of the pictures", fs.readdirSync("/dev/shm").filter((name) => name.startsWith("paseo-browser-")).length === 0);
  window.kill();
  await sleep(1500);
  check("the browser leaves with the window", programsOf().length === 0, programsOf());
} catch (error) {
  check("the trial ran to its end", false, String(error.stack));
  look("failed");
} finally {
  for (const child of started.reverse()) child.kill();
}
console.log(failed ? `${failed} failed` : "all good");
process.exitCode = failed ? 1 : 0;
