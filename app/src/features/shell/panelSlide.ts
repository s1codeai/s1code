import { computed, signal, untracked } from "nsh";
import { chatColumn } from "../../ui/appearance";
import { arriving, moving, settlingShift } from "../../ui/motion";

type Pose = { owner: unknown; open: boolean; leaving: boolean; run: number };

const columnEdge = (room: number) => Math.max(0, (room - chatColumn()) / 2);

export function panelSlide(props: { open: () => boolean; owner: () => unknown; slides: () => boolean; width: () => number; room: () => number }) {
  const column = settlingShift();
  const centre = settlingShift();
  const panel = settlingShift();
  const runs = signal(0);
  const finished = signal(0);
  const ready = () => moving() && props.slides();
  const pose = computed<Pose>((last) => {
    const now = { owner: props.owner(), open: props.open(), run: finished() };
    if (!last || last.owner !== now.owner || now.open || !untracked(ready)) return { ...now, leaving: false };
    if (last.open) return { ...now, leaving: true };
    return { ...now, run: last.run, leaving: last.leaving && last.run === now.run };
  });
  arriving(props.open, props.owner, () => {
    if (!untracked(ready)) return;
    const [room, width, way] = untracked(() => [props.room(), props.width() + 1, props.open() ? 1 : -1]);
    runs.update((count) => count + 1);
    void Promise.all([
      column.from(way * (columnEdge(room) - columnEdge(room - width))),
      centre.from(way * width / 2),
      panel.from(way * width),
    ]).finally(() => {
      runs.update((count) => count - 1);
      if (untracked(runs) === 0) finished.update((count) => count + 1);
    });
  });
  return { column: column.style, centre: centre.style, panel: panel.style, leaving: () => pose().leaving, sliding: () => runs() > 0 || pose().leaving };
}

export type PanelSlide = ReturnType<typeof panelSlide>;
