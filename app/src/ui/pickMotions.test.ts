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

test("the turning page of the book shows at every moment and stays clear of the spine", () => {
  const faces = pickMotions.book.parts.slice(1).map((part) => part.move!);
  for (let step = 160; step <= 840; step += 1) {
    const poses = faces.map((face) => ({ ...rest, ...face(step / 1000) })).filter((pose) => pose.fade > 0);
    expect([step, Math.max(...poses.map((pose) => pose.fade)) > 0.9]).toEqual([step, true]);
    expect([step, poses.every((pose) => Math.abs(Math.cos(pose.swing * Math.PI / 180)) > 0.63)]).toEqual([step, true]);
  }
});

test("only what moves is bound", () => {
  const needle = pickMotions.gauge.parts[1]!;
  expect(channels.filter((channel) => trackOf(needle, channel))).toEqual(["turn"]);
  expect(trackOf(needle, "turn")?.outputRange.length).toBe(61);
});
