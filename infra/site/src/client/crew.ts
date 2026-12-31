import { PACE, crew } from "../agents.ts";
import { calm, racers, tween } from "../motion.ts";
import { WIDTH, finish } from "../track.ts";
import { find, pick } from "./clerk.ts";

const SHORTEST = 74;
const LONGEST = 230;
const ROOM = WIDTH * 0.75;

const ease = (t: number) => 1 - (1 - t) ** 4;

const ruler = (art: SVGSVGElement) => {
  const label = find<SVGTextElement>("text", art);
  const text = label.cloneNode() as SVGTextElement;
  text.style.opacity = "0";
  label.after(text);
  return (words: string) => {
    text.textContent = words;
    return text.getComputedTextLength() + ROOM;
  };
};

export const team = (position: number) => {
  const art = find<SVGSVGElement>(".track");
  const runners = racers(art, crew(pick("You", "你"), position));
  const you = runners[0]!;
  const fit = ruler(art);
  const resting = you.car.size;
  let now = { position, size: resting };
  let goal = now;
  let stop = () => {};
  const place = (pose: typeof now) => {
    now = pose;
    you.car.size = pose.size;
    runners.forEach((runner, i) => {
      runner.car.at = runner.car.size + pose.position * PACE[i]!;
      runner.draw();
    });
  };
  const move = (duration: number, change: Partial<typeof now>) => {
    stop();
    goal = { ...goal, ...change };
    if (calm.matches) return place(goal);
    const [from, to] = [now, goal];
    stop = tween(duration, (progress) => {
      const part = ease(progress);
      place({
        position: from.position + (to.position - from.position) * part,
        size: from.size + (to.size - from.size) * part,
      });
    });
  };
  return {
    name: (address: string) => {
      let shown = address || pick("You", "你");
      while (fit(shown) > LONGEST) shown = `${shown.slice(0, -2)}…`;
      you.label(shown);
      move(180, { size: address ? Math.max(SHORTEST, fit(shown)) : resting });
    },
    go: (to: number) => move(700, { position: Math.min(to, finish(you.car.lane) - goal.size) }),
  };
};
