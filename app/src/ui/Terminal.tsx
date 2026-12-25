import { colorScheme } from "nsh";
import { Terminal as BaseTerminal, type TerminalPalette, type TerminalRef } from "nsh/base";

import { codeMetrics, themeColors } from "./appearance";

export type { TerminalRef } from "nsh/base";

const ansi = (colors: typeof themeColors.light): TerminalPalette => ({
  ansi: [
    colors["ansi-0"], colors["ansi-1"], colors["ansi-2"], colors["ansi-3"], colors["ansi-4"], colors["ansi-5"], colors["ansi-6"], colors["ansi-7"],
    colors["ansi-8"], colors["ansi-9"], colors["ansi-10"], colors["ansi-11"], colors["ansi-12"], colors["ansi-13"], colors["ansi-14"], colors["ansi-15"],
  ],
});
const palettes = { light: ansi(themeColors.light), dark: ansi(themeColors.dark) };

export type TerminalProps = {
  label: string;
  testID?: string;
  terminalRef?: (ref: TerminalRef) => void;
  onData?: (data: string) => void;
  onResize?: (cols: number, rows: number) => void;
};

export function Terminal(props: TerminalProps) {
  return (
    <BaseTerminal
      testID={props.testID}
      ref={(ref) => props.terminalRef?.(ref)}
      accessibilityLabel={props.label}
      scrollback={5000}
      fontSize={codeMetrics(12, 17).fontSize}
      lineHeight={codeMetrics(12, 17).lineHeight}
      class="min-h-0 min-w-0 flex-1 bg-background px-2 py-1"
      palette={palettes[colorScheme()]}
      cursorClass="bg-fg-2"
      onData={(event) => props.onData?.(event.data)}
      onResize={(event) => props.onResize?.(event.cols, event.rows)}
    />
  );
}
