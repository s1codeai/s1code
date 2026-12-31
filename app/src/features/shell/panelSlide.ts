import { createMotion, signal, untracked } from "nsh";
import { watch } from "../../lib/reactive";
import { slideOutWith } from "../../shared/panes";
import { arriving, moving } from "../../ui/motion";

const SLIDE_MS = 300;
const CURVE: [number, number, number, number] = [0.22, 0.8, 0.2, 1];

export function panelSlide(props: { open: () => boolean; owner: () => unknown; slides: () => boolean; width: () => number }) {
  const page = createMotion();
  const panel = createMotion();
  const runs = signal(0);
  const slide = (from: number, to: number) => {
    const width = props.width();
    const play = (motion: typeof page, distance: number) =>
      motion.play({ keyframes: { translateX: [from * distance, to * distance] }, duration: SLIDE_MS, easing: CURVE });
    runs.update((count) => count + 1);
    return Promise.all([play(page, width / 2), play(panel, width)]).finally(() => runs.update((count) => count - 1));
  };
  const ready = () => moving() && props.slides();
  arriving(props.open, props.owner, () => { if (untracked(props.open) && untracked(ready)) void slide(1, 0); });
  watch(() => props.slides(), () => slideOutWith(() => {
    if (!untracked(ready)) return undefined;
    return slide(0, 1).then(() => {
      page.reset();
      panel.reset();
    });
  }));
  return { page: () => page.style, panel: () => panel.style, sliding: () => runs() > 0 };
}
