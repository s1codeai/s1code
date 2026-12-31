import { context, keymap, signal, type Modifiers, type Signal } from "nsh";

type Modifier = "mod" | "ctrl" | "alt" | "shift";

const appleOrder: Modifier[] = ["ctrl", "alt", "shift", "mod"];
const otherOrder: Modifier[] = ["mod", "ctrl", "alt", "shift"];

const appleNames: Record<Modifier, string> = { mod: "⌘", ctrl: "⌃", alt: "⌥", shift: "⇧" };
const otherNames: Record<Modifier, string> = { mod: "Ctrl", ctrl: "Ctrl", alt: "Alt", shift: "Shift" };

function isModifier(part: string): part is Modifier {
  return part in appleNames;
}

let apple: boolean | null = null;

function isApple(): boolean {
  if (apple === null) {
    try {
      apple = keymap.label("mod+k").includes("⌘");
    } catch {
      apple = false;
    }
  }
  return apple;
}

export const ShortcutModifier = context(signal(false));

export function trackShortcutModifier(held: Signal<boolean>, event: { modifiers?: Modifiers }) {
  const keys = event.modifiers;
  if (keys) held.set(isApple() ? keys.platform : keys.control && !keys.altGraph);
}

function keyName(key: string): string {
  try {
    return keymap.label(key);
  } catch {
    return key.length === 1 ? key.toUpperCase() : key;
  }
}

export function keyParts(keystroke: string): string[] {
  const parts = keystroke.toLowerCase().split("+").filter((part) => part.length > 0);
  if (keystroke.endsWith("++")) parts.push("plus");
  const key = parts.filter((part) => !isModifier(part));
  const mods = parts.filter(isModifier);
  const order = isApple() ? appleOrder : otherOrder;
  const names = isApple() ? appleNames : otherNames;
  const sorted = [...new Set(mods)].sort((a, b) => order.indexOf(a) - order.indexOf(b));
  return [...sorted.map((mod) => names[mod]), ...key.map(keyName)];
}
