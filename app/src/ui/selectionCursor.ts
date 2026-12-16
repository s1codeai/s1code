import { signal, type MouseEvent, type Point, type PressEvent } from "nsh";

export function selectionCursor() {
  const origin = signal<Point | undefined>(undefined);
  let over = false;
  const move = ({ pagePosition }: MouseEvent) => {
    const at = origin();
    if (at && Math.hypot(pagePosition.x - at.x, pagePosition.y - at.y) >= 2) origin.set(undefined);
  };
  return {
    enter() {
      over = true;
    },
    leave() {
      over = false;
      origin.set(undefined);
    },
    confirm(event: PressEvent) {
      origin.set(over && event.clickCount > 0 ? event.pagePosition : undefined);
    },
    resting: () => origin() !== undefined,
    move: () => origin() ? move : undefined,
  };
}
