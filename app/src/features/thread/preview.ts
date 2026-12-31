const PREVIEW_LIMIT = 96;

export function plainMarkdown(line: string): string {
  return line
    .replace(/^\s{0,3}(?:#{1,6}\s+|>\s?|[-*+]\s+(?:\[[ xX]\]\s+)?|\d+[.)]\s+)/, "")
    .replace(/!?\[([^\]]*)\]\([^)]*\)/g, "$1")
    .replace(/(\*\*|__)(.+?)\1/g, "$2")
    .replace(/~~(.+?)~~/g, "$1")
    .replace(/(^|[^\p{L}\p{N}*_])[*_](?=\S)(.+?)(?<=\S)[*_](?![\p{L}\p{N}*_])/gu, "$1$2")
    .replace(/`([^`]+)`/g, "$1")
    .replace(/\s+/g, " ")
    .trim();
}

export function resultPreview(result: string): { text: string; more: boolean } {
  const lines = result.split(/\r?\n/);
  let fenced = false;
  for (let index = 0; index < lines.length; index++) {
    const line = lines[index] ?? "";
    if (/^\s*(```|~~~)/.test(line)) {
      fenced = !fenced;
      continue;
    }
    if (fenced) continue;
    const plain = plainMarkdown(line);
    if (!plain || /^[-*_=\s]+$/.test(plain)) continue;
    const rest = lines.slice(index + 1).some((other) => other.trim().length > 0);
    const characters = Array.from(plain);
    if (characters.length > PREVIEW_LIMIT) return { text: characters.slice(0, PREVIEW_LIMIT).join("").trimEnd() + "…", more: true };
    return { text: plain, more: rest || index > 0 };
  }
  return { text: "", more: result.trim().length > 0 };
}
