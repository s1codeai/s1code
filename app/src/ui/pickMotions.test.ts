import { expect, test } from "nsh/test";
import { pickMotions, trackOf } from "./pickMotions";

const channels = ["x", "y", "turn", "wide", "tall", "fade"] as const;

test("a moving icon starts and ends where it rests", () => {
  const rest = { x: 0, y: 0, turn: 0, wide: 1, tall: 1 };
  for (const [name, motion] of Object.entries(pickMotions)) {
    for (const part of motion.parts) {
      for (const at of [0, 1]) {
        const pose = { ...rest, fade: 1, ...part.move?.(at) };
        if (pose.fade === 0) continue;
        for (const channel of channels) expect([name, channel, Math.abs(pose[channel] - (channel === "fade" ? 1 : rest[channel])) < 1e-9]).toEqual([name, channel, true]);
      }
    }
  }
});

test("only what moves is bound", () => {
  const needle = pickMotions.gauge?.parts[1];
  expect(needle && channels.filter((channel) => trackOf(needle, channel))).toEqual(["turn"]);
  expect(needle && trackOf(needle, "turn")?.outputRange.length).toBe(61);
});
