import { signal, untracked } from "nsh";
import { watch } from "../../lib/reactive";
import { pending } from "../../lib/timers";
import { moving } from "../../ui/motion";

export type Shape = "rail" | "panel";

type Stage = { to: Shape; from: Shape | null; started: boolean };

export const MORPH_MS = 150;

export function morph(target: () => Shape, measured: () => boolean) {
  const stage = signal<Stage>({ to: untracked(target), from: null, started: false });
  const step = pending();
  const rest = (to: Shape) => stage.set({ to, from: null, started: false });
  const start = (to: Shape, from: Shape) => {
    stage.set({ to, from, started: true });
    step.after(MORPH_MS, () => rest(to));
  };
  watch(target, (to) => {
    const now = untracked(stage);
    if (now.to === to) return;
    step.cancel();
    if (!untracked(moving) || (now.from !== null && !now.started)) rest(to);
    else if (now.from !== null) start(to, now.to);
    else stage.set({ to, from: now.to, started: false });
  });
  watch(() => {
    const { from, started } = stage();
    return from !== null && !started && measured();
  }, (ready) => {
    if (!ready) return;
    step.frame(() => {
      const { to, from } = untracked(stage);
      if (from !== null) start(to, from);
    });
  });
  return {
    busy: () => stage().from !== null,
    shape: (): Shape => {
      const { to, from, started } = stage();
      return from === null || started ? to : from;
    },
    shows: (shape: Shape) => stage().to === shape || stage().from === shape,
  };
}
