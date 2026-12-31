import { PARTS, lap, pose, round, type Car } from "./track.ts";

type Drawn = {
  group: SVGGElement;
  body: SVGPathElement;
  labels: [SVGTextPathElement, SVGTextPathElement];
  head: SVGGElement | null;
  back: boolean;
};

export type Racer = { car: Car; draw: () => void; label: (text: string) => void };

export const racers = (svg: SVGSVGElement, cars: Car[]): Racer[] => {
  const groups = [...svg.querySelectorAll<SVGGElement>("[data-car]")];
  return cars.map((car, index) => {
    const drawn = PARTS.map((_, part): Drawn => {
      const group = groups[index * PARTS.length + part]!;
      const [forward, backward] = group.querySelectorAll("textPath");
      return {
        group,
        body: group.querySelector("path")!,
        labels: [forward!, backward!],
        head: group.querySelector("g"),
        back: false,
      };
    });
    return {
      car,
      draw: () => {
        PARTS.forEach((part, i) => {
          const view = drawn[i]!;
          const next = pose(car, part, view.back);
          view.group.style.display = next ? "" : "none";
          if (!next) return;
          view.body.setAttribute("stroke-dasharray", next.dash);
          view.body.setAttribute("stroke-dashoffset", String(next.shift));
          view.back = next.back;
          const [forward, backward] = view.labels;
          const [shown, hidden] = next.back ? [backward, forward] : [forward, backward];
          shown.setAttribute(
            "startOffset",
            String(next.back ? next.backwardOffset : next.forwardOffset),
          );
          shown.parentElement!.style.opacity = "1";
          hidden.parentElement!.style.opacity = "0";
          if (!view.head) return;
          view.head.style.display = next.head ? "" : "none";
          if (next.head) {
            const [x, y] = next.head.map(round);
            view.head.setAttribute("transform", `translate(${x} ${y})`);
          }
        });
      },
      label: (text) => {
        for (const { labels } of drawn) for (const label of labels) label.textContent = text;
      },
    };
  });
};

export const calm = matchMedia("(prefers-reduced-motion: reduce)");

export const whileVisible = (element: Element, start: () => () => void, threshold = 0) => {
  let stop: (() => void) | null = null;
  const observer = new IntersectionObserver(
    ([entry]) => {
      const visible = entry!.isIntersecting && !calm.matches;
      if (visible && !stop) stop = start();
      if (!visible && stop) {
        stop();
        stop = null;
      }
    },
    { threshold },
  );
  observer.observe(element);
};

export const tween = (duration: number, step: (progress: number) => void, done?: () => void) => {
  let frame = 0;
  let began = 0;
  const tick = (now: number) => {
    began ||= now;
    const progress = Math.min(1, (now - began) / duration);
    step(progress);
    if (progress < 1) frame = requestAnimationFrame(tick);
    else done?.();
  };
  frame = requestAnimationFrame(tick);
  return () => cancelAnimationFrame(frame);
};

const ease = (t: number) => (t < 0.5 ? 4 * t ** 3 : 1 - (-2 * t + 2) ** 3 / 2);

const advance = (field: Racer[], distance: number, duration: number, done: () => void) => {
  const from = field.map(({ car }) => car.at);
  return tween(
    duration,
    (progress) =>
      field.forEach((racer, i) => {
        racer.car.at = from[i]! + distance * ease(progress);
        racer.draw();
      }),
    () => {
      for (const { car } of field) car.at %= lap(car);
      done();
    },
  );
};

export const race = (svg: SVGSVGElement, cars: Car[]) => {
  const field = racers(svg, cars);
  const order = [1, 3, 0, 2];
  let turn = 0;
  let opened = false;
  whileVisible(svg, () => {
    let cancel: () => void;
    const next = () => {
      const lane = order[turn++ % order.length];
      const moving = field.filter(({ car }) => car.lane === lane);
      cancel = advance(moving, 74, 1500, rest);
    };
    const rest = () => {
      const timer = setTimeout(next, 500);
      cancel = () => clearTimeout(timer);
    };
    if (opened) rest();
    else {
      opened = true;
      cancel = advance(field, 96, 1400, rest);
    }
    return () => cancel();
  });
};
