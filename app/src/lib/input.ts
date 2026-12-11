import type { KeyEvent } from "nsh";

let lastInput = Number.NEGATIVE_INFINITY;

export function noteInput(): void {
  lastInput = Date.now();
}

export const inputAge = () => Date.now() - lastInput;

const typesText = (event: KeyEvent) =>
  Array.from(event.key).length === 1 && !event.modifiers.control && !event.modifiers.platform && !event.modifiers.alt;

export function noteKey(event: KeyEvent): void {
  if (!typesText(event)) noteInput();
}

export const ownInput = { onTouchStart: noteInput, onMouseUp: noteInput, onKeyDown: noteKey } as const;
