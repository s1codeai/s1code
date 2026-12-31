import shortcodes from "../../assets/emoji/shortcodes.json";

const emoji = new Map(Object.entries(shortcodes));

const FENCE = String.raw`(?:^|\n)[ \t]{0,3}(?<fence>${"`"}{3,}|~{3,})[^\n]*(?:\n[\s\S]*?)?(?:\n[ \t]{0,3}\k<fence>[${"`"}~]*[ \t]*(?=\n|$)|$)`;
const CODE = String.raw`(?<!${"`"})(?<ticks>${"`"}+)(?!${"`"})[\s\S]*?(?<!${"`"})\k<ticks>(?!${"`"})`;
const COMMENT = String.raw`<!--[\s\S]*?-->`;
const DRAWING = String.raw`<svg\b[^>]*>[\s\S]*?<\/svg\s*>`;
const MEDIA = String.raw`<(?<media>video|audio)\b[^>]*>[\s\S]*?<\/\k<media>\s*>`;
const FRAME = String.raw`<iframe\b[^>]*>(?:[\s\S]*?<\/iframe\s*>)?`;
const UNSHOWN = String.raw`<\/?(?:script|style|iframe|object|embed|canvas|textarea|select|template|noscript|title|video|audio)\b`;
const TAG = String.raw`<\/?[a-z][^<>\n]*>`;
const LINK_END = String.raw`\]\([^()\s]*\)`;
const SHORTCODE = String.raw`(?<![\w:/]):(?<name>[a-z0-9_+-]+):(?![\w:])`;

const PIECES = new RegExp([FENCE, CODE, COMMENT, DRAWING, MEDIA, FRAME, UNSHOWN, TAG, LINK_END, SHORTCODE]
  .map((part) => `(?:${part})`).join("|"), "gi");
const WORTH_READING = new RegExp(`${UNSHOWN}|<svg\\b|${SHORTCODE}`, "i");
const FRONT_MATTER = /^---[ \t]*\n(?=[\w"'-]+[ \t]*:)([\s\S]*?)\n(?:---|\.\.\.)[ \t]*(?:\n|$)/;
const MAX_DRAWING = 128 * 1024;

const attribute = (tag: string, name: string) => new RegExp(`\\s${name}\\s*=\\s*(?:"([^"]*)"|'([^']*)')`, "i").exec(tag)?.slice(1).find(Boolean);
const quoted = (text: string) => text.replace(/&(?!\w+;|#)/g, "&amp;").replace(/</g, "&lt;").replace(/"/g, "&quot;");
const literal = (tag: string) => tag.replace(/</g, "&lt;");

function drawing(svg: string): string {
  if (svg.length > MAX_DRAWING) return literal(svg.slice(0, svg.indexOf(">") + 1));
  const open = svg.slice(0, svg.indexOf(">") + 1);
  const named = attribute(open, "xmlns") ? svg : svg.replace(/^<svg/i, '<svg xmlns="http://www.w3.org/2000/svg"');
  const label = attribute(open, "aria-label") ?? /<title[^>]*>([^<]*)<\/title>/i.exec(svg)?.[1] ?? "";
  const size = ["width", "height"].map((name) => {
    const value = attribute(open, name);
    return value && /^\d/.test(value) && !value.endsWith("%") ? ` ${name}="${Number.parseFloat(value)}"` : "";
  }).join("");
  return `<img src="data:image/svg+xml;base64,${Buffer.from(named).toString("base64")}" alt="${quoted(label)}"${size}>`;
}

function reference(element: string): string {
  const address = attribute(element, "src");
  if (!address || /[<>\s]/.test(address)) return literal(element);
  const name = attribute(element, "title") ?? address;
  return `<a href="${quoted(address)}">${quoted(name)}</a>`;
}

export function readableMarkdown(source: string): string {
  const front = FRONT_MATTER.exec(source);
  const body = front ? source.slice(front[0].length) : source;
  const head = front ? `~~~~yaml\n${front[1] ?? ""}\n~~~~\n\n` : "";
  if (!WORTH_READING.test(body)) return head + body;
  return head + body.replace(PIECES, (piece: string, ...rest: unknown[]) => {
    const groups = rest.at(-1) as Partial<Record<"fence" | "ticks" | "media" | "name", string>>;
    if (groups.fence || groups.ticks || piece.startsWith("<!--")) return piece;
    if (groups.name) return emoji.get(groups.name) ?? piece;
    if (/^<svg\b/i.test(piece)) return drawing(piece);
    if (groups.media || /^<iframe\b[^>]*>/i.test(piece)) return reference(piece);
    return new RegExp(`^(?:${UNSHOWN})`, "i").test(piece) ? literal(piece) : piece;
  });
}
