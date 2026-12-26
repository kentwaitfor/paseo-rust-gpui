// After Paseo 0.22.4, packages/server/src/server/relay-transport.latency.e2e.test.ts. Paseo's test runs its own code for
// the relay. Here it is the whole daemon, and a client that reaches it through the relay takes the place of the message
// that came back. The order of the addresses comes from the system's settings, because the port reads those.
import { execFile } from "node:child_process";
import { mkdtemp, readFile, rm, writeFile } from "node:fs/promises";
import os from "node:os";
import path from "node:path";
import { promisify } from "node:util";
import { expect, test } from "vitest";

const run = promisify(execFile);

// Opt in on Linux with passwordless sudo, unshare, ip, mount, setpriv and tc available:
// PARITY_RELAY_LATENCY=1 npx vitest run relay-transport.latency
// All networking and the mounts are private to the child namespaces. The daemon runs as the user, not as root.
test.runIf(process.platform === "linux" && process.env.PARITY_RELAY_LATENCY === "1")(
  "connects relay control and data over a slow dual-stack route with an unreachable address",
  async () => {
    const directory = await mkdtemp(path.join(os.tmpdir(), "paseo-relay-latency-"));
    try {
      const hosts = path.join(directory, "hosts");
      await writeFile(
        hosts,
        `${await readFile("/etc/hosts", "utf8")}\n127.0.0.1 relay-latency.test\n2001:db8:1::1 relay-latency.test\n`,
      );
      const fixture = path.join(import.meta.dirname, "..", "support", "relay-latency-fixture.ts");
      for (const order of ["ipv4first", "ipv6first"]) {
        const preferences = path.join(directory, order);
        const [ipv4, others] = order === "ipv4first" ? [100, 40] : [10, 40];
        await writeFile(preferences, `precedence ::/0 ${others}\nprecedence ::ffff:0:0/96 ${ipv4}\n`);
        const { stdout } = await run(
          "sudo",
          [
            "-n",
            "unshare",
            "--mount",
            "--net",
            "sh",
            "-ec",
            `mount --make-rprivate /
mount --bind "$1" /etc/hosts
mount --bind "$2" /etc/gai.conf
ip link set lo up
ip link add relay-test type dummy
ip addr add 192.0.2.2/32 dev relay-test
ip -6 addr add 2001:db8::2/128 dev relay-test
ip link set relay-test up
tc qdisc add dev lo root netem delay 350ms
exec setpriv --reuid "$5" --regid "$6" --clear-groups env PARITY_DAEMON="$7" "$3" "$8" "$4"`,
            "sh",
            hosts,
            preferences,
            process.execPath,
            order,
            String(process.getuid!()),
            String(process.getgid!()),
            process.env.PARITY_DAEMON ?? "",
            fixture,
          ],
          { timeout: 60_000 },
        );
        expect(stdout).toContain("relay data round trip passed");
      }
    } finally {
      await rm(directory, { recursive: true, force: true });
    }
  },
  130_000,
);
