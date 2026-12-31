import page from "../../render-page.json";
import theme from "../../theme.json";

export const RENDER_MIN_HEIGHT = 80;
export const RENDER_MAX_HEIGHT = 2000;
export const RENDER_MAX_FIT_HEIGHT = 20_000;

export type Appearance = "light" | "dark";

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

const HEIGHT_SCRIPT =
  "window.s1SetQuote=function(text){if(window.nsh&&typeof text==='string'&&text.length<=4096)window.nsh.postMessage(JSON.stringify({quote:text}));};" +
  "function s1Pointer(active){if(window.nsh)window.nsh.postMessage(active?'s1-hover-in':'s1-hover-out');}" +
  "document.addEventListener('mouseenter',function(){s1Pointer(true);});document.addEventListener('mouseleave',function(){s1Pointer(false);});" +
  "(function(){var h=-1;function p(v){var b=window.nsh;if(b&&b.postMessage)b.postMessage(JSON.stringify({height:v}));}function s(){var r=document.documentElement,v=Math.ceil(r.scrollHeight>r.clientHeight?r.scrollHeight:r.getBoundingClientRect().height);if(v===h)return;h=v;p(v);}" +
  "window.s1Report=p;" +
  "function c(e,d){for(;e&&e!==document.documentElement&&e.nodeType===1;e=e.parentElement){var y=getComputedStyle(e).overflowY;if((y==='auto'||y==='scroll')&&e.scrollHeight>e.clientHeight&&(d<0?e.scrollTop>0:e.scrollTop+e.clientHeight<e.scrollHeight-1))return true;}var r=document.scrollingElement||document.documentElement;return d<0?r.scrollTop>0:r.scrollTop+r.clientHeight<r.scrollHeight-1;}" +
  "window.addEventListener('wheel',function(e){var b=window.nsh;if(e.ctrlKey||Math.abs(e.deltaY)<=Math.abs(e.deltaX)||c(e.target,e.deltaY))return;e.preventDefault();if(b&&b.postMessage)b.postMessage(JSON.stringify({wheel:e.deltaMode===1?e.deltaY*16:e.deltaY}));},{passive:false});" +
  "window.s1Watch=function(){if(window.ResizeObserver){var o=new ResizeObserver(s);o.observe(document.documentElement);if(document.body)o.observe(document.body);else document.addEventListener(\"DOMContentLoaded\",function(){if(document.body)o.observe(document.body);});}document.addEventListener(\"DOMContentLoaded\",s);window.addEventListener(\"load\",s);if(document.body)s();};})();";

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
    inlineScript(HEIGHT_SCRIPT + start),
    body.replace(DOCTYPE, ""),
  ].join("");
}

const mermaidCss = (appearance: Appearance) => {
  const well = palettes[appearance]["surface-1"];
  if (well === undefined) throw new Error("theme token surface-1 is missing");
  return `html{padding:12px 14px;background:linear-gradient(${well},${well}) var(--background)}#d{width:100%}svg{display:block;margin:0 auto;height:auto}`;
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
