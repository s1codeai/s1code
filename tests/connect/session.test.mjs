import assert from "node:assert/strict";
import test from "node:test";
import { deflateRawSync } from "node:zlib";
import { framedSession, mapRpcFrames } from "./session.mjs";

test("the network fixture changes one RPC even when websocket messages split or combine frames", () => {
  const frames = [];
  const outbound = framedSession(frame => frames.push(frame));
  void outbound.call("remote.access");
  void outbound.call("peer.list");
  const stream = Buffer.concat(frames);
  for (let split = 0; split <= stream.length; split += 1) {
    const forwarded = [];
    const seen = [];
    const change = message => {
      seen.push(message.op);
      if (message.op !== "remote.access") return false;
      message.params = { test: "private endpoint" };
      return true;
    };
    const receive = mapRpcFrames(frame => forwarded.push(frame), change);
    receive(stream.subarray(0, split));
    receive(stream.subarray(split));
    assert.deepEqual(seen, ["remote.access", "peer.list"], "split at " + split);
    assert.equal(forwarded.length, 2);
    assert.ok(forwarded[0].includes("private endpoint"));
    assert.equal(forwarded[0].readUInt32BE(0) + 4, forwarded[0].length);
    assert.deepEqual(forwarded[1], frames[1]);
  }
});

function part(id, flags, payload) {
  const header = Buffer.alloc(15);
  header.writeUInt32BE(payload.length + 11);
  header[4] = 1;
  header[5] = 6;
  header.writeBigUInt64BE(BigInt(id), 6);
  header[14] = flags;
  return Buffer.concat([header, payload]);
}

test("compressed access replies and interleaved parts reach both test clients", async () => {
  const outgoing = [];
  const forwarded = [];
  const seen = [];
  const client = framedSession((frame) => outgoing.push(frame));
  const response = client.call("remote.access");
  const id = JSON.parse(outgoing[0].subarray(14)).id;
  const value = { id, ok: true, result: { endpoints: [], name: "shared device".repeat(100) } };
  const compressed = deflateRawSync(JSON.stringify(value));
  const first = part(8, 2, compressed.subarray(0, 5));
  const last = part(8, 3, compressed.subarray(5));
  const other = part(9, 1, Buffer.from(JSON.stringify({ event: "changed" })));
  const receive = mapRpcFrames(frame => forwarded.push(frame), (message) => {
    seen.push(message.id ?? message.event);
    if (message.id !== id) return false;
    message.result.endpoints.push("private");
    return true;
  });
  receive(Buffer.concat([first, other, last.subarray(0, 10)]));
  receive(last.subarray(10));
  assert.deepEqual(seen, ["changed", id]);
  assert.deepEqual(forwarded[0], other);
  client.receive(Buffer.concat(forwarded));
  assert.deepEqual((await response).endpoints, ["private"]);
  const untouched = [];
  const pass = mapRpcFrames(frame => untouched.push(frame), () => false);
  pass(Buffer.concat([first, last]));
  assert.deepEqual(untouched, [first, last]);
});
