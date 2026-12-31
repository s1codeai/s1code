import { randomInt } from "node:crypto";
import { createSocket } from "node:dgram";
import { once } from "node:events";
import { writeFile } from "node:fs/promises";
import { createServer } from "node:net";
import { join } from "node:path";

const BELOW_SYSTEM_PORTS = [20_000, 32_000];

const opens = (socket) => once(socket, "listening").then(() => true, () => false);

export async function ownPort() {
  for (;;) {
    const port = randomInt(...BELOW_SYSTEM_PORTS);
    const claimUntilExit = createSocket("udp4").unref();
    if (await opens(claimUntilExit.bind(port, "127.0.0.1"))) {
      const probe = createServer();
      const free = await opens(probe.listen(port, "127.0.0.1"));
      await new Promise((closed) => probe.close(closed));
      if (free) return port;
    }
    claimUntilExit.close();
  }
}

export async function keepOwnPorts(home) {
  for (const name of ["remote-port", "connect-port"]) await writeFile(join(home, name), String(await ownPort()));
}
