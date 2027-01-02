import { expect, test } from "nsh/test";
import { pickIcons, type PickIconName } from "./pickIcons";
import { pickMotions, trackOf, type Pose } from "./pickMotions";

const rest: Required<Pose> = { x: 0, y: 0, turn: 0, wide: 1, tall: 1, swing: 0, fade: 1 };
const channels = Object.keys(rest) as (keyof Pose)[];
const names = Object.keys(pickIcons) as PickIconName[];

test("every project icon moves and takes a rest", () => {
  for (const name of names) {
    const motion = pickMotions[name];
    expect([name, motion?.parts.some((part) => channels.some((channel) => trackOf(part, channel)))]).toEqual([name, true]);
    expect([name, motion.rest > 0 && motion.rest < motion.cycle]).toEqual([name, true]);
  }
});

test("a moving icon starts and ends where it rests", () => {
  for (const name of names) {
    for (const part of pickMotions[name].parts) {
      for (const at of [0, 1]) {
        const pose = { ...rest, ...part.move?.(at) };
        if (pose.fade === 0) continue;
        for (const channel of channels) expect([name, channel, Math.abs(pose[channel] - rest[channel]) < 1e-9]).toEqual([name, channel, true]);
      }
    }
  }
});

test("a page of the book never lies along the spine while it turns", () => {
  const leaf = pickMotions.book.parts[1]!.move!;
  for (let step = 0; step <= 1000; step += 1) {
    const { swing = 0, fade = 1 } = leaf(step / 1000);
    expect([step, fade === 0 || Math.abs(Math.cos(swing * Math.PI / 180)) > 0.38]).toEqual([step, true]);
  }
});

test("only what moves is bound", () => {
  const needle = pickMotions.gauge.parts[1]!;
  expect(channels.filter((channel) => trackOf(needle, channel))).toEqual(["turn"]);
  expect(trackOf(needle, "turn")?.outputRange.length).toBe(61);
});
