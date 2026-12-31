import { TextView, type TextViewClasses } from "nsh/base";
import { codeText } from "./appearance";
import { SelectedText } from "./Result";

function parts(framed: boolean): TextViewClasses {
  return {
    root: "text-fg-2",
    codeBlock: "m-0 border-0 bg-transparent",
    codeBlockCode: `${framed ? "px-3 py-2" : "p-0"} ${codeText(12, 19)} text-fg-2`,
  };
}

export function CodeBlock(props: { code: string; language?: string; framed?: boolean; testID?: string }) {
  const around = SelectedText();
  return (
    <TextView
      testID={props.testID}
      selectable={!around}
      document={{ blocks: [{ type: "codeBlock", language: props.language, code: props.code, wrap: true }] }}
      class={`w-full ${codeText(12, 19)}`}
      classes={parts(props.framed === true)}
    />
  );
}
