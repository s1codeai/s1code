import type { JSX } from "nsh";
import { TextView, type TextViewBlock, type TextViewDocument, type TextViewInline } from "nsh/base";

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
  const content = (items: TextViewInline[]) => {
    for (const [i, item] of items.entries()) {
      if (item.type === "link") {
        const url = links.address(item.url);
        if (!url) continue;
        const text = TextView.plainText({ blocks: [{ type: "paragraph", content: item.content }] });
        items[i] = { type: "custom", name: HOST_LINK, text: text || url, attributes: { url } };
      } else if ("content" in item && item.content) content(item.content);
    }
  };
  const blocks = (list: TextViewBlock[]) => {
    for (const block of list) {
      if ("content" in block && block.content) content(block.content);
      if ("children" in block && block.children) blocks(block.children);
      if (block.type === "details") content(block.summary);
      if (block.type === "list") for (const item of block.items) blocks(item.children);
      if (block.type === "table") {
        for (const cell of block.head) content(cell.content);
        for (const row of block.rows ?? []) for (const cell of row) content(cell.content);
      }
    }
  };
  blocks(doc.blocks);
  for (const footnote of doc.footnotes ?? []) blocks(footnote.children);
  return doc;
}
