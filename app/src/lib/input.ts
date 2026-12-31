import { context, type KeyEvent, type ViewRef } from "nsh";

export const HoldOpen = context<(() => () => void) | null>(null);

export function revealAndFocus(view?: ViewRef) {
  view?.reveal({ vertical: "nearest", animated: false });
  view?.focus();
}

const listMoves = new Map<string, (index: number, last: number) => number>([
  ["ArrowDown", (index, last) => Math.min(index + 1, last)],
  ["ArrowUp", (index) => Math.max(index - 1, 0)],
  ["Home", () => 0],
  ["End", (_, last) => last],
]);

export const listKeys = [...listMoves.keys()];

export function moveInList<T>(list: T[], index: number, event: KeyEvent): T | undefined {
  if (event.modifiers.alt || event.modifiers.control || event.modifiers.platform) return undefined;
  const move = listMoves.get(event.key);
  return move ? list[move(index, list.length - 1)] : undefined;
}

let lastInput = Number.NEGATIVE_INFINITY;

export function noteInput(): void {
  lastInput = Date.now();
}

export const inputAge = () => Date.now() - lastInput;

export const typesText = (event: KeyEvent) =>
  Array.from(event.key).length === 1 && !event.modifiers.control && !event.modifiers.platform && !event.modifiers.alt;

export function noteKey(event: KeyEvent): void {
  if (!typesText(event)) noteInput();
}

export const ownInput = { onTouchStart: noteInput, onMouseUp: noteInput, onKeyDown: noteKey } as const;
