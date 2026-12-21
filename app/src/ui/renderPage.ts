import theme from "../../theme.json";

export const RENDER_MIN_HEIGHT = 80;
export const RENDER_MAX_HEIGHT = 2000;
export const RENDER_MAX_FIT_HEIGHT = 20_000;

export type Appearance = "light" | "dark";

export const RENDER_POLICY = [
  "default-src 'none'",
  "script-src 'unsafe-inline' 'unsafe-eval'",
  "style-src 'unsafe-inline'",
  "img-src data:",
  "font-src data:",
  "media-src data:",
  "connect-src 'none'",
  "form-action 'none'",
  "frame-src 'none'",
  "child-src 'none'",
  "worker-src 'none'",
  "manifest-src 'none'",
  "object-src 'none'",
  "base-uri 'none'",
].join("; ");

type Tokens = Record<string, string>;

const palettes: Record<Appearance, Tokens> = {
  light: theme.cssVars.light,
  dark: theme.cssVars.dark,
};

const FONTS = {
  sans: '-apple-system, BlinkMacSystemFont, "Segoe UI", system-ui, sans-serif',
  mono: '"SF Mono", "SFMono-Regular", Menlo, Consolas, "Liberation Mono", monospace',
};

const surface = (color: string) => `color-mix(in srgb, ${color} 14%, transparent)`;

function variables(appearance: Appearance): Record<string, string> {
  const tokens = palettes[appearance];
  const token = (name: string) => {
    const value = tokens[name];
    if (value === undefined) throw new Error(`theme token ${name} is missing`);
    return value;
  };
  const accent = token("focus");
  return {
    "--background": token("background"),
    "--foreground": token("foreground"),
    "--muted": token("muted"),
    "--muted-foreground": token("muted-foreground"),
    "--card": token("card"),
    "--card-foreground": token("card-foreground"),
    "--popover": token("popover"),
    "--popover-foreground": token("popover-foreground"),
    "--secondary": token("secondary"),
    "--secondary-foreground": token("secondary-foreground"),
    "--border": token("border"),
    "--input": token("input"),
    "--ring": token("ring"),
    "--primary": token("primary"),
    "--primary-foreground": token("primary-foreground"),
    "--accent": accent,
    "--accent-foreground": token("on-ink"),
    "--accent-surface": surface(accent),
    "--accent-surface-foreground": token("foreground"),
    "--destructive": token("destructive"),
    "--destructive-foreground": token("destructive"),
    "--destructive-surface": surface(token("destructive")),
    "--warning": token("warning"),
    "--warning-foreground": token("warning"),
    "--warning-surface": surface(token("warning")),
    "--success": token("success"),
    "--success-foreground": token("success"),
    "--info": token("diff-blue"),
    "--info-foreground": token("diff-blue"),
    "--code-background": token("surface-2"),
    "--code-foreground": token("fg-2"),
    "--chart-1": token("chart-1"),
    "--chart-2": token("chart-2"),
    "--chart-3": token("chart-3"),
    "--chart-4": token("chart-4"),
    "--chart-5": token("merged"),
    "--chart-6": token("destructive"),
    "--radius": theme.cssVars.theme["radius-box"],
    "--font-sans": FONTS.sans,
    "--font-mono": FONTS.mono,
  };
}

const BASE_CSS =
  "html{box-sizing:border-box;padding:8px;background:var(--background);color:var(--foreground);font-family:var(--font-sans);font-size:14px;line-height:1.5;-webkit-font-smoothing:antialiased;-webkit-text-size-adjust:100%;scrollbar-width:none}" +
  "html::-webkit-scrollbar{display:none}html,body{overscroll-behavior:none}body{margin:0}code,kbd,pre,samp{font-family:var(--font-mono)}" +
  ":where(:focus-visible){outline:2px solid var(--ring)}:focus-visible{outline-width:2px!important;outline-offset:-2px!important}";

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
  const css = `:root{color-scheme:${appearance};${declarations}}${BASE_CSS}${options.css ?? ""}`;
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
    fontFamily: FONTS.sans,
    themeVariables: { background: "transparent", fontFamily: FONTS.sans },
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
