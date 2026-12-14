import { TextView, type TextViewClasses } from "nsh/base";

const parts: TextViewClasses = {
  root: "text-fg-2",
  codeBlock: "m-0 border-0 bg-transparent",
  codeBlockCode: "p-0 font-mono text-[12px] leading-[19px] text-fg-2",
};

const framedParts: TextViewClasses = {
  ...parts,
  codeBlockCode: "px-3 py-2 font-mono text-[12px] leading-[19px] text-fg-2",
};

export function CodeBlock(props: { code: string; language?: string; framed?: boolean; testID?: string }) {
  return (
    <TextView
      testID={props.testID}
      selectable
      document={{ blocks: [{ type: "codeBlock", language: props.language, code: props.code, wrap: true }] }}
      class="w-full text-[12px] leading-[19px]"
      classes={props.framed ? framedParts : parts}
    />
  );
}
