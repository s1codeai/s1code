import { effect, signal, untracked, View, type JSX } from "nsh";
import { pending } from "../lib/timers";
import { TextView, type TextViewCustomNode } from "nsh/base";
import { bodyText, raised } from "./styles";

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
  let shown = latest;
  const visible = signal(latest);
  const frame = pending();
  const show = () => {
    shown = latest;
    visible.set(latest);
  };
  effect(() => {
    latest = props.text;
    if (!props.streaming) {
      frame.cancel();
      show();
    } else if (!frame.waiting() && latest !== shown) {
      frame.frame(show);
    }
  });
  return (
    <TextView
      testID={props.testID}
      markdown={visible()}
      options={{ streaming: props.streaming === true }}
      extensions={(props.tags ?? []).map((tag) => ({ name: tag, tag }))}
      renderCustom={props.renderTag}
      onLinkPress={({ url }) => props.onLinkPress?.(url)}
      class={`text-prose ${props.size === "small" ? "text-[12px] leading-[18px]" : bodyText()}`}
      classes={{
        root: props.size === "small" ? "text-fg-2" : "text-prose",
        heading: "text-fg-1",
        strong: "text-fg-1",
        code: "font-mono text-[13.5px] text-fg-1 rounded-[4px] bg-surface-2 px-[3px]",
        codeBlock: `my-1 rounded-(--radius-box) ${raised}`,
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
