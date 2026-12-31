import { readFileSync } from "node:fs";
import { crew } from "../agents.ts";
import { trackArt } from "../art.ts";
import { REPO, document, wordmark } from "../ui.ts";

const header = `<header><div class="w">${wordmark()}<nav><a href="${REPO}">GitHub</a><a href="/#download">Download</a></nav></div></header>`;

export const privacy = (styles: string) =>
  document({
    lang: "en",
    path: "/privacy",
    title: "Privacy · s1code",
    description: "What s1code and S1 Connect keep, and what never leaves your machines.",
    styles,
    body: `${header}<main class="doc">${readFileSync(new URL("../privacy.html", import.meta.url), "utf8").trim()}</main><footer><div class="w"><a href="${REPO}/blob/main/LICENSE">MIT License</a><a href="${REPO}">GitHub</a><a href="${REPO}/releases">Changelog</a><a href="/privacy">Privacy</a></div></footer>`,
  });

export const missing = (styles: string) =>
  document({
    lang: "en",
    path: "/404",
    title: "Page not found · s1code",
    styles,
    body: `${header}<main class="lost">${trackArt("a", crew("404", 0))}<h1>No page here.</h1><a class="btn" href="/">Go to s1code.dev</a></main>`,
  });
