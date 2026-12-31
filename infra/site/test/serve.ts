import { readFileSync } from "node:fs";
import type { BrowserContext } from "playwright-core";
import { headers, render } from "../build.ts";
import { CLERK } from "../src/clerk.ts";
import worker from "../worker.ts";

export const ORIGIN = "https://s1code.dev";
const CHECK = "https://check.protect.clerk.com/v1.js";
export const pages = await render();

const rules = new Map(
  headers(pages)
    .trim()
    .split(/\n(?=\/)/)
    .map((block) => {
      const [path, ...lines] = block.split("\n");
      return [
        path!,
        lines.map(
          (line) =>
            line
              .trim()
              .split(/: (.*)/s)
              .slice(0, 2) as [string, string],
        ),
      ];
    }),
);

const ASSETS = {
  fetch: async (request: Request) => {
    const path = new URL(request.url).pathname;
    const html = pages.get(`${path.slice(1)}/index.html`) ?? pages.get(`${path.slice(1)}.html`);
    if (html) {
      return new Response(html, {
        headers: [
          ["content-type", "text/html; charset=utf-8"],
          ...rules.get("/*")!,
          ...rules.get(path)!,
        ],
      });
    }
    return new Response(null, { status: 404 });
  },
};

export const answer = async (request: Request) => {
  const direct = await ASSETS.fetch(request);
  return direct.ok ? direct : worker.fetch(request, { ASSETS });
};

const check = readFileSync(new URL("check-stand-in.js", import.meta.url), "utf8");

export const serve = async (context: BrowserContext, clerk = "") => {
  const requests: string[] = [];
  await context.route("**/*", async (route) => {
    const url = route.request().url();
    if (url.startsWith("data:")) return route.continue();
    requests.push(url);
    if (url === CLERK.script || url === CHECK) {
      return route.fulfill({
        contentType: "text/javascript",
        headers: { "access-control-allow-origin": "*" },
        body: url === CHECK ? check : clerk,
      });
    }
    const { origin, pathname } = new URL(url);
    if (origin !== ORIGIN)
      return route.fulfill({ contentType: "text/html", body: "<h1>elsewhere</h1>" });
    if (/\.(svg|png|ico|jpg)$/.test(pathname)) {
      return route.fulfill({
        contentType: pathname.endsWith("svg") ? "image/svg+xml" : "image/png",
        body: readFileSync(new URL(`../static${pathname}`, import.meta.url)),
      });
    }
    const response = await answer(new Request(url, { headers: route.request().headers() }));
    return route.fulfill({
      status: response.status,
      headers: Object.fromEntries(response.headers),
      body: await response.text(),
    });
  });
  return requests;
};
