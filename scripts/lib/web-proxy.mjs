import { readFileSync } from "node:fs";
import { randomBytes } from "node:crypto";
import { createServer, request } from "node:http";
import { pipeline } from "node:stream";
import { constants, createGzip } from "node:zlib";

const loopback = "127.0.0.1";
const socketPath = "/s1-dev/socket";
const ticketPath = "/s1-dev/ticket";
const healthPath = "/s1-dev/health";
const ticketLifetime = 30_000;
const assetWorker = readFileSync(new URL("./asset-worker.js", import.meta.url));

export async function webReady(port) {
  try {
    const response = await fetch(`http://${loopback}:${port}/nsh.wasm`, {
      method: "HEAD", redirect: "manual", signal: AbortSignal.timeout(1000),
    });
    return response.ok && response.headers.get("content-type") === "application/wasm";
  } catch (error) {
    if (error.name === "TimeoutError" || error.cause?.code === "ECONNREFUSED") return false;
    throw error;
  }
}

export function createProxy(secret, upstream, health = async () => ({})) {
  const listenHost = () => `${loopback}:${proxy.address().port}`;
  const tickets = new Map();
  const daemonSockets = new Set();
  let online = true;

  const proxy = createServer((incoming, response) => {
    const host = listenHost();
    const origin = `http://${host}`;
    if (incoming.headers.host !== host || !validTarget(incoming.url)) {
      response.writeHead(403).end();
      return;
    }
    const url = new URL(incoming.url, origin);
    if (url.pathname === "/s1-dev/asset-worker.js" && incoming.method === "GET") {
      response.writeHead(200, {
        "cache-control": "no-store",
        "content-type": "application/javascript",
        "service-worker-allowed": "/",
      }).end(assetWorker);
      return;
    }
    if (url.pathname === ticketPath) {
      if (incoming.method !== "GET" || incoming.headers["x-s1-dev"] !== "1" ||
          (incoming.headers.origin !== undefined && incoming.headers.origin !== origin)) {
        response.writeHead(403).end();
        return;
      }
      if (!online || upstream.daemon === undefined) {
        response.writeHead(503).end();
        return;
      }
      const now = performance.now();
      for (const [ticket, expires] of tickets) {
        if (expires <= now) tickets.delete(ticket);
      }
      if (tickets.size >= 128) {
        response.writeHead(429).end();
        return;
      }
      const ticket = randomBytes(32).toString("hex");
      tickets.set(ticket, now + ticketLifetime);
      response.writeHead(200, {
        "cache-control": "no-store",
        "content-type": "text/plain; charset=utf-8",
      }).end(ticket);
      return;
    }
    if (url.pathname === healthPath && incoming.method === "GET" && incoming.headers.origin === undefined) {
      health().then((body) => {
        response.writeHead(200, {
          "cache-control": "no-store",
          "content-type": "application/json",
        }).end(JSON.stringify(body));
      }, () => response.writeHead(500).end());
      return;
    }
    if (url.pathname.startsWith("/s1-dev/")) {
      response.writeHead(404).end();
      return;
    }
    if (upstream.web === undefined) {
      response.writeHead(503).end("Web host starting");
      return;
    }
    const internal = request({
      hostname: loopback,
      port: upstream.web,
      path: url.pathname + url.search,
      method: incoming.method,
      headers: incoming.headers,
    }, (reply) => {
      if (!compressible(incoming, reply)) {
        response.writeHead(reply.statusCode, reply.headers);
        reply.pipe(response);
        return;
      }
      const { "content-length": _, ...headers } = reply.headers;
      response.writeHead(reply.statusCode, { ...headers, "content-encoding": "gzip", vary: "accept-encoding" });
      pipeline(reply, createGzip({ level: constants.Z_BEST_SPEED }), response, () => {});
    });
    internal.on("error", () => {
      if (response.headersSent) response.destroy();
      else response.writeHead(502).end("Web host starting");
    });
    response.on("close", () => internal.destroy());
    incoming.pipe(internal);
  });

  proxy.on("upgrade", (incoming, browser, head) => {
    browser.on("error", () => browser.destroy());
    const host = listenHost();
    const origin = `http://${host}`;
    if (incoming.headers.host !== host || incoming.headers.origin !== origin ||
        !validTarget(incoming.url)) {
      reject(browser, 403, "Forbidden");
      return;
    }
    const url = new URL(incoming.url, origin);
    if (url.pathname === socketPath) {
      if (!online) {
        reject(browser, 503, "Daemon connection paused");
        return;
      }
      const ticket = url.searchParams.get("ticket");
      const expires = tickets.get(ticket);
      if (expires === undefined || !tickets.delete(ticket) || expires <= performance.now()) {
        reject(browser, 403, "Forbidden");
        return;
      }
      daemonSockets.add(browser);
      browser.once("close", () => daemonSockets.delete(browser));
      pipeUpgrade(browser, head, upstream.daemon, "/socket", {
        connection: "Upgrade",
        upgrade: "websocket",
        origin,
        "sec-websocket-key": incoming.headers["sec-websocket-key"],
        "sec-websocket-version": incoming.headers["sec-websocket-version"],
        "x-s1-dev-secret": secret,
      });
    } else if (!url.pathname.startsWith("/s1-dev/") && upstream.web !== undefined) {
      pipeUpgrade(browser, head, upstream.web, url.pathname + url.search, incoming.headers);
    } else {
      reject(browser, 404, "Not Found");
    }
  });

  function setDaemonOnline(value, cut = true) {
    online = value;
    if (!online) {
      tickets.clear();
      if (cut) for (const socket of daemonSockets) socket.destroy();
    }
  }
  return { proxy, setDaemonOnline };
}

function compressible(incoming, reply) {
  return incoming.method === "GET" && reply.statusCode === 200 &&
    reply.headers["content-type"] === "application/wasm" &&
    reply.headers["content-encoding"] === undefined &&
    /\bgzip\b/.test(incoming.headers["accept-encoding"] ?? "");
}

function validTarget(url) {
  return url.startsWith("/") && !url.startsWith("//") && !url.includes("\\");
}

function reject(socket, status, reason) {
  socket.end(`HTTP/1.1 ${status} ${reason}\r\nConnection: close\r\nContent-Length: 0\r\n\r\n`);
}

function pipeUpgrade(browser, head, port, path, headers) {
  if (!port || typeof headers["sec-websocket-key"] !== "string" ||
      headers["sec-websocket-version"] !== "13") {
    reject(browser, 400, "Bad Request");
    return;
  }
  const internal = request({ hostname: loopback, port, path, headers });
  browser.on("error", () => internal.destroy());
  browser.on("close", () => internal.destroy());
  internal.on("error", () => browser.destroy());
  internal.setTimeout(5000, () => internal.destroy());
  internal.on("response", (response) => {
    response.resume();
    reject(browser, response.statusCode, response.statusMessage);
  });
  internal.on("upgrade", (response, socket, upstreamHead) => {
    socket.setTimeout(0);
    browser.on("close", () => socket.destroy());
    socket.on("close", () => browser.end());
    socket.on("error", () => browser.destroy());
    let handshake = `HTTP/1.1 ${response.statusCode} ${response.statusMessage}\r\n`;
    for (let i = 0; i < response.rawHeaders.length; i += 2) {
      handshake += `${response.rawHeaders[i]}: ${response.rawHeaders[i + 1]}\r\n`;
    }
    browser.write(handshake + "\r\n");
    if (upstreamHead.length) browser.write(upstreamHead);
    if (head.length) socket.write(head);
    browser.pipe(socket).pipe(browser);
  });
  internal.end();
}
