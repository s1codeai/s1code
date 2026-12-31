import { context, signal, windowSize, type Accessor, type ViewRef } from "nsh";
import { watch } from "./reactive";

const AHEAD = 500;
const STEP = 200;

export const NearContext = context<Accessor<number> | null>(null);

export function nearScroll() {
  const step = signal(0);
  return { step: () => step(), scrolled: (y: number) => step.set(Math.round(y / STEP)) };
}

export function nearView() {
  const step = NearContext();
  const view = signal<ViewRef | null>(null);
  const near = signal(step === null);
  const check = () => {
    if (near()) return;
    void view()?.measure().then((spot) => {
      if (!spot) return;
      const { y } = spot.pagePosition;
      if (y < windowSize().height + AHEAD && y + spot.bounds.size.height > 0) near.set(true);
    });
  };
  watch(() => [step?.(), view()] as const, check);
  return { near: () => near(), ref: (target: ViewRef) => view.set(target), onLayout: check };
}
