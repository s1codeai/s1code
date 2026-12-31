#!/usr/bin/env node
import http from "node:http";
import { createInterface } from "node:readline";

if (process.argv.includes("--version") || process.argv.includes("version")) {
  console.log("cloudflared version 2026.10.4 (fake)");
  process.exit(0);
}
if (!process.argv.includes("run") || !process.env.TUNNEL_TOKEN) process.exit(2);
const lease = new URL(process.env.TUNNEL_TOKEN);
if (lease.hostname !== "127.0.0.1" || lease.protocol !== "http:") process.exit(2);
let ready = false;
let ingress = [];
const metrics = http.createServer((req, res) => {
  if (req.url === "/ready") {
    res.writeHead(ready ? 200 : 503).end(JSON.stringify({ readyConnections: Number(ready) }));
  } else if (req.url === "/config") {
    res.end(JSON.stringify({ config: { ingress } }));
  } else {
    res.writeHead(404).end();
  }
});
metrics.listen(0, "127.0.0.1", () => {
  console.error(`Starting metrics server on 127.0.0.1:${metrics.address().port}/metrics`);
  const registration = http.get(lease, (response) => {
    if (response.statusCode !== 200) process.exit(1);
    ingress = JSON.parse(response.headers["x-fake-ingress"]);
    ready = true;
    response.on("end", () => process.exit(1));
    response.on("error", () => process.exit(1));
    createInterface({ input: response }).on("line", async (line) => {
      const change = JSON.parse(line);
      ready = change.ready;
      try {
        const ack = await fetch(new URL("/connector-state/" + lease.pathname.split("/").pop(), lease), {
          method: "POST",
          body: JSON.stringify(change),
        });
        if (!ack.ok) process.exit(1);
      } catch {
        process.exit(1);
      }
    });
  });
  registration.on("error", () => process.exit(1));
});
