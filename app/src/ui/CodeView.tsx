import { Editor as BaseEditor, type EditorSelection } from "nsh/base";

export type CodeViewProps = {
  text: string;
  path: string;
  wrap: boolean;
  line?: number;
  testID?: string;
  onLinePress?: (line: number) => void;
  onSelectionChange?: (selection: EditorSelection | undefined) => void;
};

export function CodeView(props: CodeViewProps) {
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
      lineNumbers
      softWrap={props.wrap}
      fontSize={12}
      class="min-h-0 flex-1"
    />
  );
}
