import { effect, signal, untracked, View, type JSX } from "nsh";
import { pending } from "../lib/timers";
import { TextView, type TextViewClasses, type TextViewCustomNode } from "nsh/base";
import { t } from "nsh/i18n";
import { bodyText, well } from "./styles";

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

const parts: TextViewClasses = {
  root: "text-prose",
  heading: "text-fg-1 font-semibold",
  heading1: "text-[21px] leading-7 tracking-tight",
  heading2: "text-[18px] leading-6 tracking-tight",
  heading3: "text-[16px] leading-6",
  heading4: "text-[15px] leading-6",
  heading5: "text-[15px] leading-6",
  heading6: "text-[15px] leading-6 text-fg-2",
  strong: "text-fg-1",
  strikethrough: "text-fg-3",
  highlight: "rounded-[3px] bg-warning/20 text-fg-1",
  link: "text-fg-1 underline",
  code: "rounded-[5px] bg-surface-2 px-1 font-mono text-[13px] text-fg-1",
  keyboard: "rounded-[5px] bg-surface-3 px-1.5 font-mono text-[12px] text-fg-2",
  codeBlock: `my-1 border-0 ${well}`,
  codeBlockHeader: "p-1.5",
  codeBlockCode: "px-3.5 py-3 font-mono text-[13px] leading-5 text-fg-2",
  list: "gap-1",
  listMarker: "text-fg-3",
  taskMarker: "rounded-[4px] border-line-2",
  taskMarkerChecked: "border-ink bg-ink text-on-ink",
  blockquote: "border-l-2 border-line-2 pl-3.5 text-fg-3",
  alert: `border-0 px-3.5 py-2.5 text-prose ${well}`,
  table: "my-1 overflow-hidden rounded-(--radius-box) border border-line-1",
  tableScroll: "-mr-px -mb-px",
  tableGrid: "border-0",
  tableHead: "bg-surface-1",
  tableCell: "border-line-1 px-3 py-1.5 text-[14px] leading-[22px]",
  tableHeaderCell: "text-[13px] font-medium text-fg-2",
  math: "text-fg-1",
  mathBlock: "my-1 text-fg-1",
  rule: "my-2 border-line-1",
  details: `px-3.5 py-2 ${well}`,
  summary: "text-fg-2",
  summaryMarker: "mr-1.5 text-fg-3",
  footnotes: "mt-2 gap-1 border-t border-line-1 pt-3 text-[13px] leading-5 text-fg-3",
  footnoteLabel: "text-fg-4",
  footnoteReference: "text-fg-3",
  image: "rounded-(--radius-box)",
};

const smallParts: TextViewClasses = {
  root: "text-fg-2",
  heading1: "text-[14px] leading-5",
  heading2: "text-[13px] leading-5",
  heading3: "text-[12px] leading-[18px]",
  heading4: "text-[12px] leading-[18px]",
  heading5: "text-[12px] leading-[18px]",
  heading6: "text-[12px] leading-[18px] text-fg-3",
  code: "rounded-[4px] bg-surface-2 px-[3px] font-mono text-[11.5px] text-fg-1",
  codeBlockCode: "px-3 py-2.5 font-mono text-[12px] leading-[18px] text-fg-2",
  tableCell: "border-line-1 px-2.5 py-1 text-[12px] leading-[18px]",
  tableHeaderCell: "text-[12px] font-medium text-fg-2",
};

export function Markdown(props: MarkdownProps) {
  const small = () => props.size === "small";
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
      selectable
      markdown={visible()}
      options={{ streaming: props.streaming === true }}
      extensions={(props.tags ?? []).map((tag) => ({ name: tag, tag }))}
      renderCustom={props.renderTag}
      onLinkPress={({ url }) => props.onLinkPress?.(url)}
      class={`text-prose ${small() ? "text-[12px] leading-[18px]" : bodyText()}`}
      codeBlockActions={[{ id: "copy", label: t("thread.copy") }]}
      classes={small() ? { ...parts, ...smallParts } : parts}
      streamingCaret={
        props.streaming ? <View class="ml-0.5 h-[12px] w-[2px] rounded-full bg-fg-3" /> : undefined
      }
    />
  );
}
