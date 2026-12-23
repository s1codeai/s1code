import type { JSX } from "nsh";
import { TextView, type TextViewDocument, type TextViewInline } from "nsh/base";
import { eachInline } from "./textDocument";

export type MessageLinks = {
  address: (url: string, label: string) => string | undefined;
  render: (address: string, label: string) => JSX.Element;
};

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
