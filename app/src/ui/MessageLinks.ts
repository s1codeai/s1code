import type { JSX } from "nsh";
import { TextView, type TextViewContextMenuSelectEvent, type TextViewDocument, type TextViewInline, type TextViewMenuItem } from "nsh/base";
import { t } from "nsh/i18n";
import { eachInline } from "./textDocument";

export type MessageLinks = {
  address: (url: string, label: string) => string | undefined;
  render: (address: string, label: string) => JSX.Element;
  items: () => TextViewMenuItem[];
  choose: (id: string, url: string) => void;
};

export const linkMenu = (links: MessageLinks | undefined) => ({
  contextMenu: links?.items() ?? [{ id: "openLink", label: t("files.open") }, { id: "copyLink", label: t("browser.copy") }],
  onContextMenuSelect: ({ id, url }: TextViewContextMenuSelectEvent) => { if (url) links?.choose(id, url); },
});

export const HOST_LINK = "hostLink";

export function mayHaveHostLinks(text: string) {
  return text.includes(":") && (text.includes("]") || text.includes("<") || /https?:|www\./i.test(text));
}

export const inlineText = (content: TextViewInline[]) => TextView.plainText({ blocks: [{ type: "paragraph", content }] });

export function routeLinks(doc: TextViewDocument, links?: MessageLinks) {
  if (!links) return doc;
  eachInline(doc, (items) => {
    for (const [i, item] of items.entries()) {
      if (item.type !== "link") continue;
      const text = inlineText(item.content);
      const url = links.address(item.url, text || item.url);
      if (url) items[i] = { type: "custom", name: HOST_LINK, text: text || url, attributes: { url } };
    }
  });
  return doc;
}
