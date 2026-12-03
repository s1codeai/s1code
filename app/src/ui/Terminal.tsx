import { Terminal as BaseTerminal, type TerminalRef } from "nsh/base";

export type { TerminalRef } from "nsh/base";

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
      fontSize={12}
      lineHeight={17}
      class="min-h-0 min-w-0 flex-1 bg-background px-2 py-1"
      cursorClass="bg-fg-2"
      onData={(event) => props.onData?.(event.data)}
      onResize={(event) => props.onResize?.(event.cols, event.rows)}
    />
  );
}
