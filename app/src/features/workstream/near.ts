import { context, signal, windowSize, type Accessor, type ViewRef } from "nsh";
import { watch } from "../../lib/reactive";

const AHEAD = 500;
const STEP = 200;

export const NearContext = context<Accessor<number>>(() => 0);

export function nearScroll() {
  const step = signal(0);
  return { step: () => step(), scrolled: (y: number) => step.set(Math.round(y / STEP)) };
}

export function nearView() {
  const step = NearContext();
  const view = signal<ViewRef | null>(null);
  const near = signal(false);
  const check = () => {
    if (near()) return;
    void view()?.measure().then((spot) => {
      if (spot && spot.pagePosition.y < windowSize().height + AHEAD) near.set(true);
    });
  };
  watch(() => [step(), view()] as const, check);
  return { near: () => near(), ref: (target: ViewRef) => view.set(target), onLayout: check };
}
