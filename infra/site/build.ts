import { createHash } from "node:crypto";
import { cpSync, mkdirSync, readFileSync, readdirSync, rmSync, writeFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { build, transform } from "esbuild";
import { CLERK } from "./src/clerk.ts";
import { consent, device, signIn } from "./src/pages/auth.ts";
import { missing, privacy } from "./src/pages/doc.ts";
import { home } from "./src/pages/home.ts";
import { returned } from "./src/pages/returned.ts";
import type { Lang } from "./src/ui.ts";

const here = (path: string) => fileURLToPath(new URL(path, import.meta.url));

const styles = async (...names: string[]) => {
  const source = names
    .map((name) => readFileSync(here(`src/styles/${name}.css`), "utf8"))
    .join("\n");
  return (await transform(source, { loader: "css", minify: true })).code.trim();
};

const script = async (name: string) => {
  const result = await build({
    entryPoints: [here(`src/client/${name}.ts`)],
    bundle: true,
    minify: true,
    write: false,
    format: "iife",
    target: "es2022",
    define: {
      CLERK_ORIGIN: JSON.stringify(CLERK.origin),
      CLERK_KEY: JSON.stringify(CLERK.key),
      CLERK_SCRIPT: JSON.stringify(CLERK.script),
      CLERK_PORTAL: JSON.stringify(CLERK.portal),
    },
  });
  return result.outputFiles[0]!.text.trim().replaceAll("</script", "<\\/script");
};

export const render = async () => {
  const [homeStyles, authStyles, docStyles, homeScript, signInScript, consentScript, deviceScript] =
    await Promise.all([
      styles("base", "window", "home"),
      styles("base", "auth"),
      styles("base", "doc"),
      script("home"),
      script("sign-in"),
      script("consent"),
      script("device"),
    ]);
  const pages = new Map([
    ["privacy.html", privacy(docStyles)],
    ["404.html", missing(docStyles)],
  ]);
  for (const lang of ["en", "zh"] satisfies Lang[]) {
    pages.set(`${lang}/index.html`, home(lang, homeStyles, homeScript));
    pages.set(`${lang}/sign-in.html`, signIn({ lang, styles: authStyles, script: signInScript }));
    pages.set(
      `${lang}/oauth-consent.html`,
      consent({ lang, styles: authStyles, script: consentScript }),
    );
    pages.set(`${lang}/device.html`, device({ lang, styles: authStyles, script: deviceScript }));
  }
  return pages;
};

const CHALLENGE = "https://challenges.cloudflare.com";
const PROTECTION = "https://*.protect.clerk.com";

const policy = (html: string) => {
  const inline = [...html.matchAll(/<script>([\s\S]*?)<\/script>/g)].map(
    ([, code]) => `'sha256-${createHash("sha256").update(code!).digest("base64")}'`,
  );
  const rules = [
    "default-src 'none'",
    "style-src 'unsafe-inline'",
    "img-src 'self' data:",
    "base-uri 'none'",
    "frame-ancestors 'none'",
  ];
  if (html.includes(CLERK.script)) {
    rules.push(
      `script-src ${inline.join(" ")} ${CLERK.origin} ${CHALLENGE} ${PROTECTION}`,
      `connect-src 'self' ${CLERK.origin} ${PROTECTION}:*`,
      `frame-src ${CHALLENGE} ${PROTECTION}`,
      "worker-src 'self' blob:",
    );
  } else {
    rules.push("connect-src 'self'");
    if (inline.length) rules.push(`script-src ${inline.join(" ")}`);
  }
  return rules.join("; ");
};

const route = (path: string) => `/${path.replace(/(^|\/)index\.html$|\.html$/, "")}`;

export const headers = (pages: Map<string, string>) =>
  [
    "/*\n  X-Content-Type-Options: nosniff\n  Referrer-Policy: strict-origin-when-cross-origin\n  Strict-Transport-Security: max-age=31536000",
    ...readdirSync(here("static")).map(
      (name) => `/${name}\n  Cache-Control: public, max-age=86400`,
    ),
    ...[...pages].map(
      ([path, html]) =>
        `${route(path)}\n  Content-Security-Policy: ${policy(html)}\n  Cache-Control: public, max-age=300, stale-while-revalidate=86400`,
    ),
  ].join("\n") + "\n";

export const write = async (out: string) => {
  const pages = await render();
  rmSync(out, { recursive: true, force: true });
  cpSync(here("static"), out, { recursive: true });
  for (const [path, html] of pages) {
    mkdirSync(new URL(".", `file://${out}/${path}`), { recursive: true });
    writeFileSync(`${out}/${path}`, html);
  }
  writeFileSync(`${out}/_headers`, headers(pages));
  return pages;
};

export const RETURN_PAGE = here("../../crates/s1-client-core/src/net/remote/returned.html");
export const returnPage = async () => returned(await styles("base", "returned"));

if (import.meta.main) {
  if (process.argv.includes("--return-page")) writeFileSync(RETURN_PAGE, await returnPage());
  else await write(here("dist"));
}
