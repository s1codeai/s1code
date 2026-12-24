import assert from "node:assert/strict";
import test from "node:test";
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
