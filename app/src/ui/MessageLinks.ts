import type { JSX } from "nsh";
import { TextView, type TextViewDocument } from "nsh/base";
import { eachInline } from "./textDocument";

export type MessageLinks = {
  address: (url: string) => string | undefined;
  render: (address: string, label: string) => JSX.Element;
};

export const HOST_LINK = "hostLink";

export function mayHaveHostLinks(text: string) {
  return text.includes(":") && (text.includes("]") || text.includes("<") || /https?:|www\./i.test(text));
}

export function routeLinks(doc: TextViewDocument, links?: MessageLinks) {
  if (!links) return doc;
  eachInline(doc, (items) => {
    for (const [i, item] of items.entries()) {
      const url = item.type === "link" ? links.address(item.url) : undefined;
      if (item.type !== "link" || !url) continue;
      const text = TextView.plainText({ blocks: [{ type: "paragraph", content: item.content }] });
      items[i] = { type: "custom", name: HOST_LINK, text: text || url, attributes: { url } };
    }
  });
  return doc;
}
