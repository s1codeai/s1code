import { PACE, crew } from "../agents.ts";
import { calm, racers, tween } from "../motion.ts";
import { find, pick } from "./clerk.ts";

const ease = (t: number) => 1 - (1 - t) ** 4;

export const team = (position: number) => {
  const runners = racers(find<SVGSVGElement>(".track"), crew(pick("You", "你"), position));
  const starts = runners.map(({ car }) => car.size);
  let now = position;
  let stop = () => {};
  const place = (at: number) => {
    now = at;
    runners.forEach((runner, i) => {
      runner.car.at = starts[i]! + at * PACE[i]!;
      runner.draw();
    });
  };
  return {
    name: (text: string) => runners[0]!.label(text),
    go: (to: number) => {
      stop();
      if (calm.matches) return place(to);
      const from = now;
      stop = tween(700, (progress) => place(from + (to - from) * ease(progress)));
    },
  };
};
