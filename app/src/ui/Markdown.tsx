import { View } from "nsh";
import { TextView } from "nsh/base";
import { isCompact } from "./layout";

export type MarkdownProps = {
  text: string;
  streaming?: boolean;
  testID?: string;
  onLinkPress?: (url: string) => void;
};

export function Markdown(props: MarkdownProps) {
  return (
    <TextView
      testID={props.testID}
      markdown={props.text}
      options={{ streaming: props.streaming === true }}
      onLinkPress={({ url }) => props.onLinkPress?.(url)}
      class="text-prose"
      classList={{ "text-[15px] leading-6": !isCompact(), "text-[14px] leading-[22px]": isCompact() }}
      classes={{
        root: "text-prose",
        heading: "text-fg-1",
        strong: "text-fg-1",
        code: "font-mono text-[13.5px] text-fg-1 rounded-[4px] bg-surface-2 px-[3px]",
        codeBlock: "my-1 rounded-(--radius-box) border border-line-1 bg-raised",
        codeBlockCode: "p-3 font-mono text-[12px] leading-[19px] text-fg-2",
        list: "gap-2",
        link: "text-fg-1 underline",
        blockquote: "border-l-2 border-line-2 pl-3 text-fg-3",
        table: "rounded-(--radius-box) border border-line-1",
        tableHead: "bg-surface-1",
        tableCell: "border-t border-line-1 px-3 py-1.5",
        tableHeaderCell: "text-fg-1",
      }}
      streamingCaret={
        props.streaming ? <View class="ml-0.5 h-[15px] w-[7px] rounded-sm bg-fg-1 animate-pulse" /> : undefined
      }
    />
  );
}
