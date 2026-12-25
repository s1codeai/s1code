import { effect, setColorScheme, setTheme } from "nsh";
import { logProblem } from "../lib/problems";
import builtIn from "../../theme.json";
import { clamp } from "../lib/collections";
import { devicePreference, number } from "../lib/persisted";

export type ThemeChoice = "light" | "dark" | "system";

const choice = devicePreference<ThemeChoice>("theme", "system", {
  parse: (raw) => raw === "light" || raw === "dark" || raw === "system" ? raw : undefined,
  format: String,
}, { separate: true, apply: setColorScheme });

export const themeChoice = () => choice();
export const themeColors = { light: builtIn.cssVars.light, dark: builtIn.cssVars.dark };

export const chooseTheme = choice.set;
export const restoreTheme = () => choice.restore().catch((error: unknown) => logProblem("Could not read the theme", error));

export type ChatWidth = "narrow" | "default" | "wide";

const chatColumns: Record<ChatWidth, number> = { narrow: 680, default: 760, wide: 960 };

export const chatWidth = devicePreference<ChatWidth>("chat-width", "default", {
  parse: (raw) => raw === "narrow" || raw === "default" || raw === "wide" ? raw : undefined,
  format: String,
});

export const chatColumn = () => chatColumns[chatWidth()];

export const codeSizes = { least: 10, normal: 12, most: 18 };

export const codeSize = devicePreference("code-size", codeSizes.normal, number((value) => clamp(Math.round(value), codeSizes.least, codeSizes.most)));

export const codeFont = devicePreference("code-font", "", { parse: (raw) => raw, format: String });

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
