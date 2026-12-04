import { cleanup, effect, signal, untracked, View, type JSX } from "nsh";
import { TextView, type TextViewCustomNode } from "nsh/base";
import { isCompact } from "./layout";

export type MarkdownTag = TextViewCustomNode;

export type MarkdownProps = {
  text: string;
  streaming?: boolean;
  size?: "body" | "small";
  testID?: string;
  onLinkPress?: (url: string) => void;
  tags?: string[];
  renderTag?: (node: TextViewCustomNode) => JSX.Element;
};

export function Markdown(props: MarkdownProps) {
  let latest = untracked(() => props.text);
  const visible = signal(latest);
  let frame: number | undefined;
  effect(() => {
    latest = props.text;
    if (!props.streaming) {
      cancelAnimationFrame(frame);
      frame = undefined;
      visible.set(latest);
    } else if (frame === undefined && latest !== untracked(visible)) {
      frame = requestAnimationFrame(() => {
        frame = undefined;
        visible.set(latest);
      });
    }
  });
  cleanup(() => cancelAnimationFrame(frame));
  return (
    <TextView
      testID={props.testID}
      markdown={visible()}
      options={{ streaming: props.streaming === true }}
      extensions={(props.tags ?? []).map((tag) => ({ name: tag, tag }))}
      renderCustom={props.renderTag}
      onLinkPress={({ url }) => props.onLinkPress?.(url)}
      class="text-prose"
      classList={{
        "text-[15px] leading-6": props.size !== "small" && !isCompact(),
        "text-[14px] leading-[22px]": props.size !== "small" && isCompact(),
        "text-[12px] leading-[18px]": props.size === "small",
      }}
      classes={{
        root: props.size === "small" ? "text-fg-2" : "text-prose",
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
        props.streaming ? <View class="ml-0.5 h-[12px] w-[2px] rounded-full bg-fg-3" /> : undefined
      }
    />
  );
}
