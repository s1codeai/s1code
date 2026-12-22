import { Editor as BaseEditor, type EditorSelection } from "nsh/base";
import { codeMetrics } from "./appearance";

export type CodeViewProps = {
  text: string;
  path: string;
  wrap: boolean;
  inline?: "body" | "small";
  lineNumbers?: boolean;
  enlarged?: boolean;
  line?: number;
  testID?: string;
  onLinePress?: (line: number) => void;
  onSelectionChange?: (selection: EditorSelection | undefined) => void;
};

export function CodeView(props: CodeViewProps) {
  const metrics = () => {
    if (props.enlarged) return codeMetrics(16, 24);
    return codeMetrics(props.inline === "body" ? 13 : 12, props.inline === "small" ? 18 : 20);
  };
  return (
    <BaseEditor
      testID={props.testID}
      ref={(editor) => {
        if (props.line !== undefined) editor.scrollToLine(Math.max(0, props.line - 1));
      }}
      onLineNumberPress={({ line }) => props.onLinePress?.(line)}
      onSelectionChange={({ selections }) => props.onSelectionChange?.(selections.at(-1))}
      value={props.text}
      language={props.path}
      readOnly
      lineNumbers={props.lineNumbers !== false}
      softWrap={props.wrap}
      fontSize={metrics().fontSize}
      lineHeight={metrics().lineHeight}
      minRows={props.inline ? 1 : undefined}
      folding={!props.inline}
      activeLine={!props.inline}
      indentGuides={!props.inline}
      classes={props.inline ? { lineNumber: "text-fg-4", content: "pr-3" } : undefined}
      class={props.inline ? "w-full bg-transparent" : "min-h-0 flex-1"}
    />
  );
}
