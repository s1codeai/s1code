import assert from "node:assert/strict";
import { once } from "node:events";

export async function session(endpoint, ticket, device) {
  const url = new URL("/ws", endpoint.replace("http:", "ws:"));
  url.searchParams.set("wsTicket", ticket);
  url.searchParams.set("dpop", device(endpoint + "/ws", ticket, "GET"));
  const socket = new WebSocket(url);
  socket.binaryType = "arraybuffer";
  const rpc = framedSession((data) => socket.send(data));
  socket.addEventListener("message", ({ data }) => rpc.receive(data));
  await once(socket, "open");
  const closed = once(socket, "close");
  await rpc.call("hello", { version: { major: 1, minor: 0 }, client_name: "Connect test", client_version: "0" });
  return { ...rpc, closed, close: () => socket.close() };
}

export function framedSession(send) {
  const pending = new Map();
  const events = [];
  const changed = new EventTarget();
  let bytes = Buffer.alloc(0);
  const receive = (data) => {
    bytes = Buffer.concat([bytes, Buffer.from(data)]);
    while (bytes.length >= 14 && bytes.length >= 4 + bytes.readUInt32BE(0)) {
      const end = 4 + bytes.readUInt32BE(0);
      const message = JSON.parse(bytes.subarray(14, end));
      bytes = bytes.subarray(end);
      if (message.id) {
        pending.get(message.id)?.(message);
        pending.delete(message.id);
      } else {
        events.push(message);
        changed.dispatchEvent(new Event("event"));
      }
    }
  };
  const call = async (op, params = {}) => {
    const id = crypto.randomUUID();
    const reply = new Promise((resolve) => pending.set(id, resolve));
    const body = Buffer.from(JSON.stringify({ id, op, params }));
    const header = Buffer.alloc(14);
    header.writeUInt32BE(body.length + 10);
    header[4] = 1;
    header[5] = 2;
    send(Buffer.concat([header, body]));
    const response = await reply;
    assert.ok(response.ok, op + " " + JSON.stringify(response.error));
    return response.result;
  };
  return {
    call,
    receive,
    async event(predicate) {
      while (!events.some(predicate)) await once(changed, "event");
      return events.find(predicate);
    },
  };
}
