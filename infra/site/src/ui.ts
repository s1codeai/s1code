import { createHash } from "node:crypto";
import { readFileSync } from "node:fs";

export type Lang = "en" | "zh";
export type Translate = (en: string, zh: string) => string;

export const translator =
  (lang: Lang): Translate =>
  (en, zh) =>
    lang === "zh" ? zh : en;

export const REPO = "https://github.com/s1codeai/s1code";
export const LATEST = `${REPO}/releases/latest/download`;
export const T3 = "https://github.com/pingdotgg/t3code";
export const SITE = "https://s1code.dev";

const S =
  "M194 99H238A33 33 0 0 1 238 165H194A29 29 0 0 0 194 223H224A95 95 0 0 1 224 413H132A33 33 0 0 1 132 347H224A29 29 0 0 0 224 289H194A95 95 0 0 1 194 99Z";
const ONE = "M332 99H380A33 33 0 0 1 413 132V380A33 33 0 0 1 347 380V165H332A33 33 0 0 1 332 99Z";
export const MARK = `<path d="${S}${ONE}"/>`;

const asset = (path: string) => {
  const source = readFileSync(new URL(`../../../app/assets/${path}.svg`, import.meta.url), "utf8");
  const [, attributes, body] = source.match(/<svg([^>]*)>([\s\S]*)<\/svg>/)!;
  return { viewBox: attributes!.match(/viewBox="([^"]+)"/)![1]!, body: body!.trim() };
};

export const iconBody = (name: string) =>
  asset(`icons/${name}`).body.replaceAll(' stroke="black"', "");

export const icon = (name: string) =>
  `<svg class="i" viewBox="0 0 16 16" aria-hidden="true">${iconBody(name)}</svg>`;

export const logoParts = (name: string) => {
  const { viewBox, body } = asset(`logos/${name}`);
  return { viewBox, body: body.replace(/ fill="(black|#000)"/g, "") };
};

export const logo = (name: string) => {
  const { viewBox, body } = logoParts(name);
  return `<svg class="lg" viewBox="${viewBox}" fill="currentColor" aria-hidden="true">${body}</svg>`;
};

export const mark = () =>
  `<svg viewBox="99 99 314 314" fill="currentColor" role="img" aria-label="S1">${MARK}</svg>`;
export const wordmark = (href: string | null = "/") =>
  href ? `<a class="wm" href="${href}">${mark()}Code</a>` : `<span class="wm">${mark()}Code</span>`;

export const apple = `<svg viewBox="0 0 24 24" fill="currentColor" aria-hidden="true"><path d="M17.05 12.54c-.03-2.85 2.33-4.22 2.44-4.29-1.33-1.94-3.4-2.21-4.13-2.24-1.76-.18-3.43 1.03-4.32 1.03s-2.27-1.01-3.73-.98c-1.92.03-3.69 1.12-4.67 2.83-1.99 3.46-.51 8.58 1.43 11.39.95 1.37 2.08 2.91 3.56 2.86 1.43-.06 1.97-.92 3.7-.92 1.72 0 2.21.92 3.72.89 1.54-.03 2.51-1.4 3.45-2.78 1.09-1.59 1.54-3.13 1.56-3.21-.03-.01-2.99-1.15-3.01-4.58zM14.22 4.17c.79-.95 1.32-2.28 1.17-3.6-1.13.05-2.51.75-3.32 1.7-.73.84-1.37 2.19-1.2 3.49 1.27.1 2.56-.64 3.35-1.59z"/></svg>`;
export const google = `<svg class="lg" viewBox="0 0 24 24" aria-hidden="true"><path fill="#4285F4" d="M23.5 12.3c0-.8-.1-1.6-.2-2.3H12v4.5h6.5a5.5 5.5 0 0 1-2.4 3.6v3h3.9c2.3-2.1 3.5-5.2 3.5-8.8z"/><path fill="#34A853" d="M12 24c3.2 0 6-1.1 8-2.9l-3.900-3c-1.100.7-2.500 1.200-4.100 1.200-3.100 0-5.800-2.100-6.700-5H1.300v3.100A12 12 0 0 0 12 24z"/><path fill="#FBBC05" d="M5.300 14.300a7.200 7.200 0 0 1 0-4.600V6.600H1.300a12 12 0 0 0 0 10.800z"/><path fill="#EA4335" d="M12 4.800c1.800 0 3.300.6 4.600 1.800l3.400-3.400A12 12 0 0 0 1.300 6.600l4 3.100c.9-2.900 3.600-4.900 6.700-4.900z"/></svg>`;

export type Page = {
  lang: Lang;
  path: string;
  title: string;
  description?: string;
  styles: string;
  script?: string;
  head?: string;
  body: string;
};

const fresh = (name: string) => {
  const content = readFileSync(new URL(`../static/${name}`, import.meta.url));
  return `/${name}?${createHash("sha256").update(content).digest("hex").slice(0, 8)}`;
};

const share = ({ title, description }: Page) => `<meta name="description" content="${description}">
<meta property="og:type" content="website"><meta property="og:title" content="${title}"><meta property="og:description" content="${description}"><meta property="og:url" content="${SITE}/"><meta property="og:image" content="${SITE}/og.jpg"><meta name="twitter:card" content="summary_large_image">`;

export const document = (page: Page) => `<!doctype html>
<html lang="${page.lang === "zh" ? "zh-CN" : "en"}"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1"><title>${page.title}</title>
${page.description ? share(page) : '<meta name="robots" content="noindex">'}
<link rel="icon" href="${fresh("favicon.ico")}" sizes="32x32"><link rel="icon" href="${fresh("favicon.svg")}" type="image/svg+xml"><link rel="apple-touch-icon" href="${fresh("apple-touch-icon.png")}">
<meta name="theme-color" content="#ffffff" media="(prefers-color-scheme:light)"><meta name="theme-color" content="#09090b" media="(prefers-color-scheme:dark)">
${page.head ?? ""}<style>${page.styles}</style></head><body>${page.body}${page.script ? `<script>${page.script}</script>` : ""}</body></html>
`;
