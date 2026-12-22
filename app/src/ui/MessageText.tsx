import type { JSX, Modifiers } from "nsh";
import { TextView, type TextViewDocument, type TextViewInline } from "nsh/base";
import { bodyText } from "./styles";
import { HOST_LINK, routeLinks, type MessageLinks } from "./MessageLinks";
import { markdownParts } from "./Markdown";
import { Mention, type MentionHint, type MentionKind } from "./Mention";

export type MessagePart =
  | { kind: "custom"; copyText: string; render: () => JSX.Element }
  | { kind: "attachment"; attachmentId: string; token: string; copyText: string; render: () => JSX.Element }
  | { kind: "text"; text: string }
  | { kind: "mention"; mention: MentionKind; label: string; copyText: string; agentKind?: string; hint?: MentionHint; onPress?: () => void };

const options = { preserveLineBreaks: true, html: false, images: false };

export function messageCopyText(parts: MessagePart[]): string {
  return parts.map((part) => (part.kind === "text" ? part.text : part.copyText)).join("");
}

function messageDocument(parts: MessagePart[]): TextViewDocument {
  const first = parts[0];
  if (first?.kind === "text" && parts.length === 1) return TextView.parse(first.text, options);
  const content: TextViewInline[] = [];
  for (const [index, part] of parts.entries()) {
    if (part.kind !== "text") {
      content.push({ type: "custom", name: "mention", attributes: { index: String(index) }, text: part.copyText });
      continue;
    }
    part.text.split("\n").forEach((line, i) => {
      if (i > 0) content.push({ type: "break" });
      if (!line) return;
      const block = TextView.parse(line.trim(), options).blocks[0];
      if (block?.type !== "paragraph") {
        content.push({ type: "text", text: line });
        return;
      }
      const leading = line.slice(0, line.length - line.trimStart().length);
      const trailing = line.slice(line.trimEnd().length);
      if (leading) content.push({ type: "text", text: leading });
      content.push(...block.content);
      if (trailing) content.push({ type: "text", text: trailing });
    });
  }
  return { blocks: [{ type: "paragraph", content }] };
}

export function MessageText(props: { parts: MessagePart[]; testID?: string; hostLinks?: MessageLinks; onLinkPress?: (url: string, modifiers: Modifiers) => void }) {
  const mention = (index: string | undefined) => {
    const part = props.parts[Number(index)];
    return part?.kind === "text" ? undefined : part;
  };
  return (
    <TextView
      testID={props.testID}
      selectable
      document={routeLinks(messageDocument(props.parts), props.hostLinks)}
      class={`text-fg-1 ${bodyText()}`}
      classes={{ ...markdownParts, root: "text-fg-1", paragraph: "text-fg-1" }}
      onLinkPress={({ url, modifiers }) => props.onLinkPress?.(url, modifiers)}
      renderCustom={(node) => node.name === HOST_LINK && props.hostLinks && node.attributes?.url
        ? props.hostLinks.render(node.attributes.url, node.text ?? node.attributes.url) : (
        <If when={mention(node.attributes?.index)}>
          {(part) => {
            const value = part();
            return value.kind !== "mention" ? value.render() : (
              <Mention
                kind={value.mention}
                agentKind={value.agentKind}
                label={value.label}
                place="message"
                copyText={value.copyText}
                hint={value.hint}
                onPress={value.onPress}
              />
            );
          }}
        </If>
      )}
    />
  );
}
