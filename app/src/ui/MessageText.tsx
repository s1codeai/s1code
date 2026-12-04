import { TextView, type TextViewDocument, type TextViewInline } from "nsh/base";
import { isCompact } from "./layout";
import { Mention, type MentionHint, type MentionKind } from "./Mention";

export type MessagePart =
  | { kind: "text"; text: string }
  | { kind: "mention"; mention: MentionKind; label: string; copyText: string; agentKind?: string; hint?: MentionHint; onPress?: () => void };

function textRuns(text: string): TextViewInline[] {
  const out: TextViewInline[] = [];
  text.split("\n").forEach((line, index) => {
    if (index > 0) out.push({ type: "break" });
    if (line.length > 0) out.push({ type: "text", text: line });
  });
  return out;
}

export function messageDocument(parts: MessagePart[]): TextViewDocument {
  const content: TextViewInline[] = parts.flatMap((part, index): TextViewInline[] =>
    part.kind === "text" ? textRuns(part.text) : [{ type: "custom", name: "mention", attributes: { index: String(index) }, text: part.copyText }],
  );
  return { blocks: [{ type: "paragraph", content }] };
}

export function MessageText(props: { parts: MessagePart[]; testID?: string }) {
  const mention = (index: string | undefined) => {
    const part = props.parts[Number(index)];
    return part?.kind === "mention" ? part : undefined;
  };
  return (
    <TextView
      testID={props.testID}
      selectable
      document={messageDocument(props.parts)}
      class="text-fg-1"
      classList={{ "text-[15px] leading-6": !isCompact(), "text-[14px] leading-[22px]": isCompact() }}
      classes={{ paragraph: "text-fg-1" }}
      renderCustom={(node) => (
        <If when={mention(node.attributes?.index)}>
          {(part) => (
            <Mention
              kind={part().mention}
              agentKind={part().agentKind}
              label={part().label}
              place="message"
              copyText={part().copyText}
              hint={part().hint}
              onPress={part().onPress}
            />
          )}
        </If>
      )}
    />
  );
}
