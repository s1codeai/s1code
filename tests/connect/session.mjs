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

const headerLength = 14;
const dataKind = 2;

function encodeFrame(message, header) {
  const body = Buffer.from(JSON.stringify(message));
  header.writeUInt32BE(body.length + headerLength - 4);
  return Buffer.concat([header, body]);
}

function readFrames(accept) {
  let bytes = Buffer.alloc(0);
  return (data) => {
    bytes = Buffer.concat([bytes, Buffer.from(data)]);
    while (bytes.length >= headerLength) {
      const end = 4 + bytes.readUInt32BE(0);
      assert.ok(end >= headerLength, "Invalid RPC frame length");
      if (bytes.length < end) break;
      const frame = bytes.subarray(0, end);
      bytes = bytes.subarray(end);
      accept(frame);
    }
  };
}

export function mapRpcFrames(send, change) {
  return readFrames(frame => {
    if (frame[5] !== dataKind) return send(frame);
    const message = JSON.parse(frame.subarray(headerLength));
    send(change(message) ? encodeFrame(message, frame.subarray(0, headerLength)) : frame);
  });
}

export function framedSession(send) {
  const pending = new Map();
  const events = [];
  const changed = new EventTarget();
  const receive = readFrames(frame => {
    if (frame[5] !== dataKind) return;
    const message = JSON.parse(frame.subarray(headerLength));
    if (message.id) {
      pending.get(message.id)?.(message);
      pending.delete(message.id);
    } else {
      events.push(message);
      changed.dispatchEvent(new Event("event"));
    }
  });
  const call = async (op, params = {}) => {
    const id = crypto.randomUUID();
    const reply = new Promise((resolve) => pending.set(id, resolve));
    const header = Buffer.alloc(headerLength);
    header[4] = 1;
    header[5] = dataKind;
    send(encodeFrame({ id, op, params }, header));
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
