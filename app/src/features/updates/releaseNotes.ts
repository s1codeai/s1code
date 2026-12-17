import { plainMarkdown } from "../thread/preview";

const attribution = /\s+by (@\S+) in (https:\/\/github\.com\/[\w.-]+\/[\w.-]+\/pull\/(\d+))\s*$/i;
const changelog = /^\*\*Full Changelog\*\*:\s*(https:\/\/github\.com\/[\w.-]+\/[\w.-]+\/compare\/[^\s()]+)\s*$/i;

export function releaseMarkdown(notes: string): string {
  return notes.split(/\r?\n/).map((line) => line
    .replace(attribution, " by $1 [#$3]($2)")
    .replace(changelog, "[Full Changelog]($1)")).join("\n");
}

export function releaseHighlights(notes: string) {
  const items: string[] = [];
  let fenced = false;
  for (const line of notes.split(/\r?\n/)) {
    const text = line.trim();
    if (/^(```|~~~)/.test(text)) {
      fenced = !fenced;
      continue;
    }
    if (fenced || !text || /^[-*_\s]+$/.test(text)) continue;
    if (/^#{1,6}\s+New Contributors\s*$/i.test(text)) break;
    if (/^\*\*Full Changelog\*\*:/i.test(text)) continue;
    if (/^#{1,6}\s/.test(text)) continue;
    const title = plainMarkdown(text.replace(attribution, ""));
    if (title) items.push(title);
  }
  return items;
}
