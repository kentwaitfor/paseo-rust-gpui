// Records how Paseo 0.22.4 encrypts what goes over its relay, for `tests/original.rs`. All keys and
// random numbers are made up. Run it from the repository's folder after `npm ci` in `parity`:
//
//   node crates/paseo-relay/tests/original/record.mjs > crates/paseo-relay/tests/original/talks.json

let random = () => 0;
Object.defineProperty(globalThis.crypto, "getRandomValues", {
  value: (bytes) => bytes.map((_, index) => (bytes[index] = random())),
});

const relay = await import("../../../../parity/node_modules/@getpaseo/relay/dist/e2ee.js");

const SECRET = Buffer.from(Array.from({ length: 32 }, (_, index) => index * 5 + 9));
const secretKey = relay.importSecretKey(SECRET.toString("base64"));
const { default: nacl } = await import("../../../../parity/node_modules/tweetnacl/nacl-fast.js");
nacl.setPRNG((bytes, length) => {
  for (let index = 0; index < length; index++) bytes[index] = random();
});
// The first use takes one number more.
relay.generateKeyPair();
const { publicKey } = nacl.box.keyPair.fromSecretKey(new Uint8Array(SECRET));
const daemonKeyPair = { publicKey, secretKey };
const daemonPublicKeyB64 = relay.exportPublicKey(publicKey);

const numbers = (seed) => {
  let next = seed;
  return () => (next = (next * 73 + 41) % 65521) & 0xff;
};
const settle = () => new Promise((resolve) => setTimeout(resolve, 3));

/** FNV-1a, for messages that are too long to keep. */
const sum = (bytes) => {
  let sum = 0xcbf29ce484222325n;
  for (const byte of bytes) sum = ((sum ^ BigInt(byte)) * 0x100000001b3n) & 0xffffffffffffffffn;
  return sum.toString(16);
};

const written = (data) => {
  const kind = typeof data === "string" ? "text" : "bytes";
  const bytes = Buffer.from(data);
  if (bytes.length > 2000) return { [kind]: null, length: bytes.length, sum: sum(bytes) };
  return { [kind]: kind === "text" ? data : bytes.toString("base64") };
};

/** What to send: a text, or bytes in a list, or many of either. */
const message = (what) => {
  if (what.text !== undefined) return what.text;
  if (what.bytes !== undefined) return new Uint8Array(Buffer.from(what.bytes, "base64")).buffer;
  const many = Uint8Array.from({ length: what.many }, (_, index) => (index * 13 + 1) & 0x7f);
  return what.as === "text" ? Buffer.from(many).toString() : many.buffer;
};

async function talk({ name, client = "legacy", daemon = "legacy", old, steps }) {
  const sides = {};
  const wires = [];
  let events = [];
  for (const [side, seed] of [["client", 5], ["daemon", 1234]]) {
    sides[side] = {
      random: numbers(seed),
      transport: {
        send: (data) => void (events.push({ wire: wires.length, ...written(data) }), wires.push(data)),
        close: (code, reason) => void events.push({ close: [code, reason] }),
      },
      events: { onmessage: (data) => void events.push({ got: written(data) }) },
    };
  }
  const run = async (side, act) => {
    random = sides[side].random;
    events = [];
    try {
      await act(sides[side]);
    } catch (error) {
      // The daemon's own server closes the connection then.
      const code = error.closeCode ?? 1011;
      if (side === "daemon") events.push({ close: [code, error.closeReason ?? "E2EE handshake failed"] });
      else throw error;
    }
    await settle();
    // A repeated close changes nothing.
    const first = events.findIndex((event) => event.close);
    return first < 0 ? events : events.slice(0, first + 1);
  };

  let refused;
  const daemonSide = sides.daemon;
  const opened = (old === "daemon" ? relay.createDaemonChannel : relay.openDaemonSecureChannel)(
    daemonSide.transport,
    ...(old === "daemon"
      ? [daemonKeyPair, daemonSide.events]
      : [{ daemonKeyPair, minimumMode: daemon, events: daemonSide.events }]),
  ).then(
    (channel) => void (daemonSide.channel = channel),
    (error) => void (refused = error),
  );
  void opened;
  const start = await run("client", async (side) => {
    side.channel = await (old === "client"
      ? relay.createClientChannel(side.transport, daemonPublicKeyB64, side.events)
      : relay.openClientSecureChannel(side.transport, {
          daemonPublicKeyB64,
          minimumMode: client,
          events: side.events,
        }));
  });
  const recorded = [];
  for (const { at, send, wire, cut, flip, join, swap, ...literal } of steps) {
    const happened = await run(at, async (side) => {
      if (send) {
        await side.channel.send(message(send));
        return;
      }
      let data = wire === undefined ? message(literal) : wires[wire];
      if (swap) {
        if (!data.includes(swap[0])) throw new Error(`${name}: nothing to swap`);
        data = data.replace(...swap);
      }
      if (cut !== undefined) data = data.slice(0, cut);
      if (flip !== undefined) {
        data = new Uint8Array(data.slice(0));
        data[flip] ^= 1;
        data = data.buffer;
      }
      if (join !== undefined) data = new Uint8Array(Buffer.concat([data, wires[join]].map((part) => Buffer.from(part)))).buffer;
      side.transport.onmessage?.({ data, isBinary: typeof data !== "string" });
      await settle();
      if (refused && at === "daemon") {
        const error = refused;
        refused = undefined;
        throw error;
      }
    });
    recorded.push({ step: { at, send, wire, cut, flip, join, swap, ...literal }, happened });
  }
  events = [];
  sides.client.channel.close();
  return { name, client, daemon, old, start, steps: recorded };
}

const hello = { at: "daemon", wire: 0 };
const ready = { at: "client", wire: 1 };
const from = (at, send) => ({ at, send });
const all = [
  { text: "hello" },
  { bytes: "AAH/" },
  { text: "" },
  { bytes: "" },
  { bytes: "aGk=" },
  { text: "{\"type\":\"ping\",\"é\":\"🙂\"}" },
];
/** Both sides send everything, and the other one reads it. */
const chat = (sent, first = 2) => [
  ...sent.flatMap((what, index) => [from("client", what), { at: "daemon", wire: first + index }]),
  ...sent.flatMap((what, index) => [
    from("daemon", what),
    { at: "client", wire: first + sent.length + index },
  ]),
];
const ZERO = `${"A".repeat(43)}=`;
const both = [hello, ready];
const swapped = (at, wire, before, after) => ({ at, wire, swap: [before, after] });
const noProtected = (await talk({ name: "", steps: [] })).start[0].text.match(/,"protected":.*\}(?=\})/)[0];

const talks = [
  { name: "protected", client: "protected", daemon: "protected", steps: [...both, ...chat(all)] },
  {
    name: "longer than one part",
    steps: [
      ...both,
      ...chat([
        { many: 65513, as: "bytes" },
        { many: 65514, as: "text" },
        { many: 131026, as: "bytes" },
        { many: 200000, as: "text" },
      ]),
    ],
  },
  { name: "an older client", old: "client", steps: [...both, ...chat(all)] },
  { name: "an older daemon", old: "daemon", steps: [...both, ...chat(all)] },
  { name: "an older client is refused", old: "client", daemon: "protected", steps: [hello] },
  { name: "an older daemon is refused", old: "daemon", client: "protected", steps: both },
  {
    name: "the oldest client takes only text",
    old: "client",
    steps: [
      swapped("daemon", 0, ',"capabilities":{"binaryCiphertext":true}', ""),
      ready,
      ...chat(all),
    ],
  },
  {
    name: "the hello comes again",
    steps: [...both, from("client", { text: "one" }), { at: "daemon", wire: 2 }, hello, ready, from("daemon", { text: "two" }), { at: "client", wire: 4 }],
  },
  {
    name: "another hello",
    steps: [...both, swapped("daemon", 0, '"binaryCiphertext":true', '"binaryCiphertext":false')],
  },
  { name: "an older hello comes again", old: "client", steps: [...both, hello, ready, hello] },
  {
    name: "another older hello",
    old: "client",
    steps: [...both, { at: "daemon", text: `{"type":"e2ee_hello","key":"${"B".repeat(43)}="}` }],
  },
  {
    name: "a proper other older hello",
    old: "client",
    steps: [...both, { at: "daemon", text: `{"type":"e2ee_hello","key":"${"B".repeat(42)}E="}` }],
  },
  { name: "a wrong older hello later", old: "client", steps: [...both, { at: "daemon", text: '{"type":"e2ee_hello"}' }] },
  ...["protected", "older"].flatMap((kind) =>
    ["client", "daemon"].flatMap((at) =>
      [
        '{"type":"e2ee_hello","key":" "}',
        '{"type":"e2ee_hello","key":"AAAA"}',
        `{"type":"e2ee_hello","key":"${ZERO}"}`,
        '{"type":"e2ee_ready"}',
        '{"type":"e2ee_ready","capabilities":1}',
        '{"type":"e2ee_ready","protected":null}',
        ' {"type":"e2ee_ready"}',
      ].map((text) => ({
        name: `${text} later to the ${at}, ${kind}`,
        old: kind === "older" ? "client" : undefined,
        steps: [...both, { at, text }],
      })),
    ),
  ),
  { name: "greetings that mean nothing", steps: [...both, { at: "daemon", wire: 1 }, { at: "client", wire: 0 }, { at: "client", text: '{"type":"e2ee_hello"}' }, from("client", all[0]), { at: "daemon", wire: 2 }] },
  ...["client", "daemon"].flatMap((at) => [
    { name: `open text to the ${at}`, steps: [...both, { at, text: '{"type":"ping"}' }] },
    { name: `half of an open text to the ${at}`, steps: [...both, { at, text: '{"type":' }] },
    { name: `letters to the ${at}`, steps: [...both, { at, text: "hello?" }] },
    { name: `nothing to the ${at}`, steps: [...both, { at, bytes: "" }] },
    { name: `open text to the ${at}, older`, old: "client", steps: [...both, { at, text: '{"type":"ping"}' }] },
    { name: `half of an open text to the ${at}, older`, old: "client", steps: [...both, { at, text: '{"type":' }] },
    { name: `letters to the ${at}, older`, old: "client", steps: [...both, { at, text: "hello?" }] },
    { name: `nothing to the ${at}, older`, old: "client", steps: [...both, { at, bytes: "" }] },
  ]),
  ...["client", "daemon"].flatMap((at) => {
    const other = at === "client" ? "daemon" : "client";
    const two = [...both, from(other, all[0]), from(other, all[1])];
    return [
      { name: `twice to the ${at}`, steps: [...two, { at, wire: 2 }, { at, wire: 2 }] },
      { name: `wrong order to the ${at}`, steps: [...two, { at, wire: 3 }] },
      { name: `back to the ${other}`, steps: [...two, { at: other, wire: 2 }] },
      { name: `changed to the ${at}`, steps: [...two, { at, wire: 2, flip: 9 }] },
      { name: `changed length to the ${at}`, steps: [...two, { at, wire: 2, flip: 1 }] },
      { name: `cut to the ${at}`, steps: [...two, { at, wire: 2, cut: 20 }] },
      { name: `joined to the ${at}`, steps: [...two, { at, wire: 2, join: 3 }] },
      { name: `a long one without its end to the ${at}`, steps: [...both, from(other, { many: 70000, as: "bytes" }), { at, wire: 2, cut: 65537 }] },
      { name: `twice to the ${at}, older`, old: "client", steps: [...two, { at, wire: 3 }, { at, wire: 3 }] },
      { name: `changed to the ${at}, older`, old: "client", steps: [...two, { at, wire: 3, flip: 30 }] },
    ];
  }),
  // What a daemon does with other hellos.
  ...[
    ["no JSON", { text: "hello" }],
    ["bytes", { bytes: "e30=" }],
    ["another type", { text: '{"type":"e2ee_ready"}' }],
    ["no key", { text: '{"type":"e2ee_hello"}' }],
    ["a blank key", { text: '{"type":"e2ee_hello","key":" "}' }],
    ["a short key", { text: '{"type":"e2ee_hello","key":"AAAA"}' }],
    ["a harmful key", { text: `{"type":"e2ee_hello","key":"${ZERO}"}` }],
    ["no capabilities object", { wire: 0, swap: ['{"binaryCiphertext":true}', "null"] }],
    ["no capabilities switch", { wire: 0, swap: ['{"binaryCiphertext":true}', '{"binaryCiphertext":1}'] }],
    ["empty capabilities", { wire: 0, swap: ['{"binaryCiphertext":true}', "{}"] }],
    ["null for protected", { wire: 0, swap: [noProtected, ',"protected":null'] }],
    ["no version", { wire: 0, swap: ['"v":1,', ""] }],
    ["another version", { wire: 0, swap: ['"v":1', '"v":2'] }],
    ["an empty message", { wire: 0, swap: [noProtected, ',"protected":{"v":1,"message":""}'] }],
    ["a harmful message", { wire: 0, swap: [noProtected, `,"protected":{"v":1,"message":"${"A".repeat(68)}"}`] }],
    ["no protected", { wire: 0, swap: [noProtected, ""] }],
    ["a version like 1", { wire: 0, swap: ['"v":1', '"v":1.0'] }],
  ].map(([name, step]) => ({ name: `hello: ${name}`, steps: [{ at: "daemon", ...step }] })),
  // What a client does with other answers.
  ...[
    ["no JSON", { text: "hello" }],
    ["bytes", { bytes: "e30=" }],
    ["another type", { text: '{"type":"e2ee_hello"}' }],
    ["wrong capabilities", { text: '{"type":"e2ee_ready","capabilities":1}' }],
    ["null for protected", { text: '{"type":"e2ee_ready","protected":null}' }],
    ["another version", { wire: 1, swap: ['"v":1', '"v":2'] }],
    ["a short message", { text: '{"type":"e2ee_ready","protected":{"v":1,"message":"AAAA"}}' }],
    ["a harmful message", { text: `{"type":"e2ee_ready","protected":{"v":1,"message":"${"A".repeat(68)}"}}` }],
    ["no protected", { text: '{"type":"e2ee_ready"}' }],
    ["a changed message", { wire: 1, swap: ['"message":"6', '"message":"7'] }],
  ].map(([name, step]) => ({ name: `ready: ${name}`, steps: [hello, { at: "client", ...step }] })),
  { name: "ready: no protected, but it has to be", client: "protected", steps: [hello, { at: "client", text: '{"type":"e2ee_ready"}' }] },
];

const results = [];
for (const each of talks) results.push(await talk(each));
const lines = results.map((each) => JSON.stringify(each));
console.log(`[\n${lines.join(",\n")}\n]`);
