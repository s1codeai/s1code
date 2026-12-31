import { cleanup } from "nsh";

export function nextFrame(run: () => void): void {
  const id = requestAnimationFrame(run);
  cleanup(() => cancelAnimationFrame(id));
}

export function later(ms: number, run: () => void): () => void {
  const id = setTimeout(run, ms);
  return () => clearTimeout(id);
}

export function wait(ms: number): Promise<void> {
  return new Promise((resolve) => {
    setTimeout(resolve, ms);
  });
}

export type Pending = {
  frame(run: () => void): void;
  after(ms: number, run: () => void): void;
  every(ms: number, run: () => void): void;
  cancel(): void;
  waiting(): boolean;
};

export function pending(): Pending {
  let stop: (() => void) | undefined;
  const cancel = () => {
    stop?.();
    stop = undefined;
  };
  const once = (run: () => void) => () => {
    stop = undefined;
    run();
  };
  cleanup(cancel);
  return {
    frame(run) {
      cancel();
      const id = requestAnimationFrame(once(run));
      stop = () => cancelAnimationFrame(id);
    },
    after(ms, run) {
      cancel();
      const id = setTimeout(once(run), ms);
      stop = () => clearTimeout(id);
    },
    every(ms, run) {
      cancel();
      const id = setInterval(run, ms);
      stop = () => clearInterval(id);
    },
    cancel,
    waiting: () => stop !== undefined,
  };
}
