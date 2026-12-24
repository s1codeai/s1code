import { token } from "nsh";
import { Terminal as BaseTerminal, type TerminalRef } from "nsh/base";

import { codeMetrics } from "./appearance";

export type { TerminalRef } from "nsh/base";

export type TerminalProps = {
  label: string;
  testID?: string;
  terminalRef?: (ref: TerminalRef) => void;
  onData?: (data: string) => void;
  onResize?: (cols: number, rows: number) => void;
};

const ansi = [
  "term-black", "term-red", "term-green", "term-yellow", "term-blue", "term-magenta", "term-cyan", "term-white",
  "term-bright-black", "term-bright-red", "term-bright-green", "term-bright-yellow", "term-bright-blue", "term-bright-magenta", "term-bright-cyan", "term-bright-white",
] as const;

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
      cursorClass="bg-fg-2"
      palette={{ ansi: ansi.map((name) => token(name)) }}
      onData={(event) => props.onData?.(event.data)}
      onResize={(event) => props.onResize?.(event.cols, event.rows)}
    />
  );
}
