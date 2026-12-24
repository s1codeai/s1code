import assert from "node:assert/strict";
import { once } from "node:events";
import { connect } from "node:net";
import { inflateRawSync } from "node:zlib";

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

export async function observePeer(peer) {
  const socket = connect(peer.socket);
  try {
    await once(socket, "connect");
    const rpc = framedSession((data) => socket.write(data));
    socket.on("data", rpc.receive);
    const hello = await rpc.call("hello", { version: { major: 1, minor: 0 }, client_name: "Access test", client_version: "0" });
    return { ...rpc, environmentId: hello.environment_id, close: () => socket.destroy() };
  } catch (error) {
    socket.destroy();
    throw error;
  }
}

const headerLength = 14;
const dataKind = 2;
const partKind = 6;
const last = 1;
const deflated = 2;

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

function readMessages(accept, control) {
  const parts = new Map();
  return readFrames(frame => {
    if (frame[5] === dataKind) return accept(JSON.parse(frame.subarray(headerLength)), [frame]);
    if (frame[5] !== partKind) return control?.(frame);
    const id = frame.readBigUInt64BE(6);
    const flags = frame[headerLength];
    assert.ok(frame.length > headerLength + 1 && (flags & ~(last | deflated)) === 0);
    const chunks = parts.get(id) ?? [];
    chunks.push(frame);
    if (!(flags & last)) return parts.set(id, chunks);
    parts.delete(id);
    const body = Buffer.concat(chunks.map(chunk => chunk.subarray(headerLength + 1)));
    const json = flags & deflated ? inflateRawSync(body, { maxOutputLength: 64 * 1024 * 1024 }) : body;
    accept(JSON.parse(json), chunks);
  });
}

export function mapRpcFrames(send, change) {
  return readMessages((message, frames) => {
    if (!change(message)) {
      for (const frame of frames) send(frame);
      return;
    }
    const header = Buffer.from(frames[0].subarray(0, headerLength));
    if (header[5] === partKind) {
      header[5] = dataKind;
      header.writeBigUInt64BE(0n, 6);
    }
    send(encodeFrame(message, header));
  }, send);
}

export function framedSession(send) {
  const pending = new Map();
  const events = [];
  const changed = new EventTarget();
  const receive = readMessages(message => {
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
