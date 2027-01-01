import type { JSX, Modifiers } from "nsh";
import { TextView, type TextViewCustomNode, type TextViewDocument, type TextViewInline } from "nsh/base";
import { bodyText } from "./styles";
import { HOST_LINK, linkMenu, inlineText, routeLinks, type MessageLinks } from "./MessageLinks";
import { markdownParts } from "./Markdown";
import { eachInline } from "./textDocument";
import { Mention, type MentionHint, type MentionKind } from "./Mention";
import { SelectedText } from "./Result";

export type MessagePart =
  | { kind: "custom"; contextId?: string; copyText: string; render: () => JSX.Element }
  | { kind: "attachment"; attachmentId: string; token: string; copyText: string; render: () => JSX.Element }
  | { kind: "text"; text: string }
  | { kind: "mention"; mention: MentionKind; label: string; copyText: string; agentKind?: string; hint?: MentionHint; onPress?: () => void; menu?: (trigger: JSX.Element) => JSX.Element };

const options = { preserveLineBreaks: true, html: false, images: false };

export function messageCopyText(parts: MessagePart[]): string {
  return parts.map((part) => (part.kind === "text" ? part.text : part.copyText)).join("");
}

const OPEN = String.fromCodePoint(0xe000);
const CLOSE = String.fromCodePoint(0xe001);
const SLOT = new RegExp(`${OPEN}(\\d+)${CLOSE}`, "g");

export function messageDocument(parts: MessagePart[]): TextViewDocument {
  const doc = TextView.parse(parts.map((part, index) => part.kind === "text" ? part.text : `${OPEN}${index}${CLOSE}`).join(""), options);
  if (parts.every((part) => part.kind === "text")) return doc;
  const copied = (index: string) => {
    const part = parts[Number(index)];
    return !part || part.kind === "text" ? "" : part.copyText;
  };
  const literal = (text: string) => text.replace(SLOT, (_, index: string) => copied(index));
  const filled = (text: string) => text.split(SLOT).flatMap((piece, i): TextViewInline[] => {
    if (i % 2 === 1) return [{ type: "custom", name: "mention", attributes: { index: piece }, text: copied(piece) }];
    return piece ? [{ type: "text", text: piece }] : [];
  });
  eachInline(doc, (items) => {
    items.splice(0, items.length, ...items.flatMap((item): TextViewInline[] => {
      if (item.type === "text") return filled(item.text);
      if (item.type === "code") return [{ ...item, code: literal(item.code) }];
      return [item];
    }));
  }, (block) => {
    if (block.type === "codeBlock") block.code = literal(block.code);
  });
  return doc;
}

export type MessageReference = { kind: "web" | "file" | "thread" | "pullRequest" | "issue"; href: string; label: string };

export type MessageReferences = {
  link: (url: string, text: string) => MessageReference | undefined;
  code: (code: string) => MessageReference | undefined;
  render: (node: TextViewCustomNode) => JSX.Element;
};

const REFERENCE = "reference";

function referenceNode({ kind, href, label }: MessageReference): TextViewInline {
  if (kind === "web") return { type: "link", url: href, content: [{ type: "text", text: label }] };
  return { type: "custom", name: REFERENCE, text: label, attributes: { kind, href: encodeURIComponent(href) } };
}

export function referDocument(doc: TextViewDocument, references: Pick<MessageReferences, "link" | "code">): TextViewDocument {
  eachInline(doc, (items) => {
    for (const [i, item] of items.entries()) {
      let found: MessageReference | undefined;
      if (item.type === "link") found = references.link(item.url, inlineText(item.content));
      if (item.type === "code") found = references.code(item.code);
      if (found) items[i] = referenceNode(found);
    }
  });
  return doc;
}

export function MessageText(props: { parts: MessagePart[]; testID?: string; hostLinks?: MessageLinks; references?: MessageReferences; onLinkPress?: (url: string, modifiers: Modifiers) => void }) {
  const around = SelectedText();
  const mention = (index: string | undefined) => {
    const part = props.parts[Number(index)];
    return part?.kind === "text" ? undefined : part;
  };
  const document = () => {
    const parsed = messageDocument(props.parts);
    return routeLinks(props.references ? referDocument(parsed, props.references) : parsed, props.hostLinks);
  };
  const custom = (node: TextViewCustomNode) => {
    if (node.name === HOST_LINK && props.hostLinks && node.attributes?.url) {
      return props.hostLinks.render(node.attributes.url, node.text ?? node.attributes.url);
    }
    if (props.references && node.name === REFERENCE) return props.references.render(node);
    return (
      <If when={mention(node.attributes?.index)}>
        {(part) => {
          const value = part();
          if (value.kind !== "mention") return value.render();
          const shown = (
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
          return value.menu?.(shown) ?? shown;
        }}
      </If>
    );
  };
  return (
    <TextView
      testID={props.testID}
      selectable={!around}
      {...linkMenu(props.hostLinks)}
      document={document()}
      class={`text-fg-1 ${bodyText()}`}
      classes={{ ...markdownParts(), root: "text-fg-1", paragraph: "text-fg-1" }}
      onLinkPress={({ url, modifiers }) => props.onLinkPress?.(url, modifiers)}
      renderCustom={custom}
    />
  );
}
