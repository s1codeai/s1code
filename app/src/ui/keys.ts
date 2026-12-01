import { keymap } from "nsh";

const appleOrder = ["ctrl", "alt", "shift", "mod"];
const otherOrder = ["mod", "ctrl", "alt", "shift"];

const appleNames: Record<string, string> = { mod: "⌘", ctrl: "⌃", alt: "⌥", shift: "⇧" };
const otherNames: Record<string, string> = { mod: "Ctrl", ctrl: "Ctrl", alt: "Alt", shift: "Shift" };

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
  const key = parts.filter((part) => !(part in appleNames));
  const mods = parts.filter((part) => part in appleNames);
  const order = isApple() ? appleOrder : otherOrder;
  const names = isApple() ? appleNames : otherNames;
  const sorted = [...new Set(mods)].sort((a, b) => order.indexOf(a) - order.indexOf(b));
  return [...sorted.map((mod) => names[mod]), ...key.map(keyName)];
}
