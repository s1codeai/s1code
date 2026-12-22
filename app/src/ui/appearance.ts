import { effect, setColorScheme, setTheme, signal } from "nsh";
import builtIn from "../../theme.json";
import { clamp } from "../lib/collections";
import { number, persisted, readStored, writeStored } from "../lib/persisted";

export type ThemeChoice = "light" | "dark" | "system";

const storageKey = "theme";
const choice = signal<ThemeChoice>("system");

export const themeChoice = () => choice();
export const themeColors = { light: builtIn.cssVars.light, dark: builtIn.cssVars.dark };

function apply(next: ThemeChoice) {
  choice.set(next);
  setColorScheme(next);
}

export function chooseTheme(next: ThemeChoice): Promise<void> {
  apply(next);
  return writeStored(storageKey, next);
}

export async function restoreTheme() {
  const saved = await readStored(storageKey);
  if (saved === "light" || saved === "dark" || saved === "system") apply(saved);
}

export type ChatWidth = "narrow" | "default" | "wide";

const chatColumns: Record<ChatWidth, number> = { narrow: 680, default: 760, wide: 960 };

export const chatWidth = persisted<ChatWidth>("chat-width", "default", {
  parse: (raw) => raw === "narrow" || raw === "default" || raw === "wide" ? raw : undefined,
  format: String,
});

export const chatColumn = () => chatColumns[chatWidth()];

export const codeSizes = { least: 10, normal: 12, most: 18 };

export const codeSize = persisted("code-size", codeSizes.normal, number((value) => clamp(Math.round(value), codeSizes.least, codeSizes.most)));

export const codeFont = persisted("code-font", "", { parse: (raw) => raw, format: String });

export function codeMetrics(base: number, line: number): { fontSize: number; lineHeight: number } {
  const fontSize = base + codeSize() - codeSizes.normal;
  return { fontSize, lineHeight: Math.round(line * fontSize / base) };
}

export function codeText(base: number, line: number): string {
  const { fontSize, lineHeight } = codeMetrics(base, line);
  return `font-mono text-[${fontSize}px] leading-[${lineHeight}px]`;
}

function fontFamily(name: string): string {
  return `"${name.replace(/["\\]/g, "")}", ui-monospace, Menlo, monospace`;
}

export function trackCodeFont() {
  effect(() => {
    const name = codeFont().trim();
    const { theme, ...colors } = builtIn.cssVars;
    setTheme(name ? { cssVars: { ...colors, theme: { ...theme, "font-mono": fontFamily(name) } } } : null);
  });
}
