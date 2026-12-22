import type { TextViewBlock, TextViewDocument, TextViewInline } from "nsh/base";

export function eachInline(doc: TextViewDocument, visit: (items: TextViewInline[]) => void, visitBlock?: (block: TextViewBlock) => void): void {
  const content = (items: TextViewInline[]) => {
    visit(items);
    for (const item of items) if ("content" in item && item.content) content(item.content);
  };
  const blocks = (list: TextViewBlock[]) => {
    for (const block of list) {
      visitBlock?.(block);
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
}
