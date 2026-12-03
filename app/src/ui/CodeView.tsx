import { Editor as BaseEditor } from "nsh/base";

export type CodeViewProps = {
  text: string;
  path: string;
  wrap: boolean;
  line?: number;
  testID?: string;
  onEngage?: () => void;
};

export function CodeView(props: CodeViewProps) {
  return (
    <BaseEditor
      testID={props.testID}
      ref={(editor) => {
        if (props.line !== undefined) editor.scrollToLine(Math.max(0, props.line - 1));
      }}
      value={props.text}
      language={props.path}
      readOnly
      lineNumbers
      softWrap={props.wrap}
      fontSize={12}
      class="min-h-0 flex-1"
      onFocus={() => props.onEngage?.()}
    />
  );
}
