import { signal } from "nsh";
import { Editor as BaseEditor, type EditorRef, type EditorSelection } from "nsh/base";
import { watch } from "../lib/reactive";
import { dropScroll, keptView } from "../lib/scroll";

export type CodeViewProps = {
  text: string;
  path: string;
  wrap: boolean;
  inline?: "body" | "small";
  lineNumbers?: boolean;
  enlarged?: boolean;
  line?: number;
  place?: string;
  onLineShown?: () => void;
  testID?: string;
  onLinePress?: (line: number) => void;
  onSelectionChange?: (selection: EditorSelection | undefined) => void;
};

export function CodeView(props: CodeViewProps) {
  const fontSize = () => props.inline === "body" ? 13 : 12;
  const lineHeight = () => props.inline === "small" ? 18 : 20;
  const editor = signal<EditorRef | null>(null);
  const scrolled = keptView(() => props.place, editor);
  watch(() => [editor(), props.line] as const, ([view, line]) => {
    if (!view || line === undefined) return;
    if (props.place) dropScroll(props.place);
    view.scrollToLine(Math.max(0, line - 1));
    props.onLineShown?.();
  });
  return (
    <BaseEditor
      testID={props.testID}
      ref={editor.set}
      onScroll={scrolled}
      onLineNumberPress={({ line }) => props.onLinePress?.(line)}
      onSelectionChange={({ selections }) => props.onSelectionChange?.(selections.at(-1))}
      value={props.text}
      language={props.path}
      readOnly
      lineNumbers={props.lineNumbers !== false}
      softWrap={props.wrap}
      fontSize={props.enlarged ? 16 : fontSize()}
      lineHeight={props.enlarged ? 24 : lineHeight()}
      minRows={props.inline ? 1 : undefined}
      folding={!props.inline}
      activeLine={!props.inline}
      indentGuides={!props.inline}
      classes={props.inline ? { lineNumber: "text-fg-4", content: "pr-3" } : undefined}
      class={props.inline ? "w-full bg-transparent" : "min-h-0 flex-1"}
    />
  );
}
