import page from "../../render-page.json";
import theme from "../../theme.json";

export const RENDER_MIN_HEIGHT = 80;
export const RENDER_MAX_HEIGHT = 2000;
export const RENDER_MAX_FIT_HEIGHT = 20_000;

export type Appearance = "light" | "dark";

export const SCROLL_SCRIPT = page.script;
export const RENDER_POLICY = page.policy.join("; ");

type Tokens = Record<string, string>;

const palettes: Record<Appearance, Tokens> = {
  light: theme.cssVars.light,
  dark: theme.cssVars.dark,
};

const surface = (color: string) => `color-mix(in srgb, ${color} 14%, transparent)`;

function variables(appearance: Appearance): Record<string, string> {
  const colors = palettes[appearance];
  const token = (name: string) => {
    const value = colors[name];
    if (value === undefined) throw new Error(`theme token ${name} is missing`);
    return value;
  };
  return {
    ...Object.fromEntries(Object.entries(page.tokens).map(([variable, name]) => [variable, token(name)])),
    ...Object.fromEntries(Object.entries(page.surfaces).map(([variable, name]) => [variable, surface(token(name))])),
    "--radius": theme.cssVars.theme["radius-box"],
    "--font-sans": page.fonts.sans,
    "--font-mono": page.fonts.mono,
  };
}

const FRAME_SCRIPT = String.raw`(() => {
  const root = document.documentElement;
  const post = (data) => window.nsh?.postMessage(data);
  const send = (value) => post(JSON.stringify(value));
  window.s1SetQuote = (text) => { if (typeof text === "string" && text.length <= 4096) send({ quote: text }); };
  document.addEventListener("mouseenter", () => post("s1-hover-in"));
  document.addEventListener("mouseleave", () => post("s1-hover-out"));
  let reported = -1, width = innerWidth, view = innerHeight, follows = 0;
  const tall = () => {
    const body = document.body;
    if (body && !body.offsetHeight && body.childElementCount) return innerHeight;
    return Math.ceil(root.scrollHeight > root.clientHeight ? root.scrollHeight : root.getBoundingClientRect().height);
  };
  window.s1Report = (height) => send({ height });
  window.s1Measure = () => {
    const height = tall();
    if (height === reported || (follows && height > innerHeight && height - innerHeight <= follows)) return;
    reported = height;
    window.s1Report(height);
  };
  addEventListener("resize", () => {
    const own = innerWidth === width && innerHeight !== view && reported >= 0;
    width = innerWidth;
    view = innerHeight;
    if (!own) return;
    reported = tall();
    follows = Math.max(0, reported - view);
  });
  const scrolls = (from, delta) => {
    for (let at = from; at && at !== root && at.nodeType === 1; at = at.parentElement) {
      const { overflowY } = getComputedStyle(at);
      if ((overflowY === "auto" || overflowY === "scroll") && at.scrollHeight > at.clientHeight &&
        (delta < 0 ? at.scrollTop > 0 : at.scrollTop + at.clientHeight < at.scrollHeight - 1)) return true;
    }
    const page = document.scrollingElement || root;
    return delta < 0 ? page.scrollTop > 0 : page.scrollTop + page.clientHeight < page.scrollHeight - 1;
  };
  addEventListener("wheel", (event) => {
    if (event.ctrlKey || Math.abs(event.deltaY) <= Math.abs(event.deltaX) || scrolls(event.target, event.deltaY)) return;
    event.preventDefault();
    send({ wheel: event.deltaMode === 1 ? event.deltaY * 16 : event.deltaY });
  }, { passive: false });
  addEventListener("keydown", (event) => { if (event.key === "Escape" && !event.defaultPrevented) post("s1-escape"); });
  window.s1Watch = () => {
    const sizes = new ResizeObserver(window.s1Measure);
    const observe = () => { if (document.body) sizes.observe(document.body); };
    sizes.observe(root);
    observe();
    addEventListener("DOMContentLoaded", () => { observe(); window.s1Measure(); });
    addEventListener("load", window.s1Measure);
    if (document.body) window.s1Measure();
  };
})();`;

const DOCTYPE = /^\s*<!doctype[^>]*>/i;

export function inlineScript(source: string): string {
  return `<script>${source.replace(/<\/script/gi, "<\\/script")}</script>`;
}

export function renderDocument(body: string, appearance: Appearance, options: { watch: boolean; css?: string }): string {
  const declarations = Object.entries(variables(appearance)).map(([name, value]) => `${name}:${value};`).join("");
  const css = `:root{color-scheme:${appearance};${declarations}}${page.css}${options.css ?? ""}`;
  const start = options.watch ? "window.s1Watch();" : "";
  return [
    "<!doctype html><html><head>",
    `<meta http-equiv="Content-Security-Policy" content="${RENDER_POLICY}">`,
    '<meta charset="utf-8"><meta name="viewport" content="width=device-width, initial-scale=1">',
    `<style>${css}</style>`,
    inlineScript(FRAME_SCRIPT + (options.watch ? SCROLL_SCRIPT : "") + start),
    body.replace(DOCTYPE, ""),
  ].join("");
}

const mermaidCss = (appearance: Appearance) => {
  const well = palettes[appearance]["surface-1"];
  if (well === undefined) throw new Error("theme token surface-1 is missing");
  return `html{padding:12px 14px;background:linear-gradient(${well},${well}) var(--background)}#d{width:100%}svg{display:block;margin:0 auto;height:auto}foreignObject{overflow:visible}`;
};
const MERMAID_FILL_CSS = "svg{max-width:none!important;width:100%}";

export function mermaidDocument(code: string, library: string, appearance: Appearance, fill: boolean): string {
  const config = {
    startOnLoad: false,
    securityLevel: "strict",
    theme: appearance === "dark" ? "dark" : "neutral",
    fontFamily: page.fonts.sans,
    themeVariables: { background: "transparent", fontFamily: page.fonts.sans },
  };
  const source = JSON.stringify(code).replace(/</g, "\\u003c");
  const run =
    `mermaid.initialize(${JSON.stringify(config)});` +
    `mermaid.render("s1-diagram",${source}).then(function(r){document.getElementById("d").innerHTML=r.svg;window.s1Watch();},function(){window.s1Report(0);});`;
  return renderDocument(`<div id="d"></div>${inlineScript(library)}${inlineScript(run)}`, appearance, {
    watch: false,
    css: mermaidCss(appearance) + (fill ? MERMAID_FILL_CSS : ""),
  });
}

function frameField(data: string, field: string): unknown {
  let value: unknown;
  try {
    value = JSON.parse(data);
  } catch {
    return null;
  }
  if (typeof value !== "object" || value === null || Array.isArray(value)) return null;
  const keys = Object.keys(value);
  if (keys.length !== 1 || keys[0] !== field) return null;
  return (value as Record<string, unknown>)[field];
}

export function readFrameQuote(data: string): string | null {
  if (data.length > 24_600) return null;
  const quote = frameField(data, "quote");
  return typeof quote === "string" && quote.length <= 4096 && quote.trim() ? quote : null;
}

export function readWheel(data: string): number | null {
  const delta = frameField(data, "wheel");
  return typeof delta === "number" && Number.isFinite(delta) && delta !== 0 ? Math.max(-4000, Math.min(4000, delta)) : null;
}

export function readHeight(data: string): number | null {
  const height = frameField(data, "height");
  return typeof height === "number" && Number.isFinite(height) && height >= 0 ? height : null;
}

export function clampHeight(height: number, max = RENDER_MAX_HEIGHT): number {
  return Math.min(max, Math.max(RENDER_MIN_HEIGHT, Math.ceil(height)));
}
