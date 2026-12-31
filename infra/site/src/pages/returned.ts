import { readFileSync } from "node:fs";
import { AGENTS } from "../agents.ts";
import { TRACK } from "../track.ts";
import { mark } from "../ui.ts";

const favicon = encodeURIComponent(
  readFileSync(new URL("../../static/favicon.svg", import.meta.url), "utf8"),
);
const COLORS = [AGENTS.claude.color, "var(--f1)", AGENTS.gemini.color, AGENTS.opencode.color];

const art = () => {
  const lanes = TRACK.flatMap(({ s, one }) => [s, one]).map(
    ({ forward }) => `<path d="${forward}"/>`,
  );
  const lit = TRACK.flatMap(({ s, one }, i) =>
    [s, one].map(
      (lane, part) =>
        `<path class="${part ? "then" : "first"}" style="stroke:${COLORS[i]}" pathLength="100" d="${lane.forward}"/>`,
    ),
  );
  return `<svg class="track" viewBox="99 99 314 314" aria-hidden="true"><g class="lanes">${lanes.join("")}</g><g class="lit">${lit.join("")}</g></svg>`;
};

const said = (en: string, zh: string) =>
  `<span lang="en">${en}</span><span lang="zh-CN">${zh}</span>`;
const view = (state: string, title: string, text: string) =>
  `<section class="${state}"><h1>${title}</h1><p>${text}</p></section>`;

export const returned = (styles: string) => `<!doctype html>
<html lang="en" data-state="{{state}}"><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1"><title>S1 Connect</title><link rel="icon" href="data:image/svg+xml,${favicon}">
<script>history.replaceState(null,"","/");if(/^zh/i.test(navigator.language))document.documentElement.lang="zh-CN"</script>
<style>${styles}</style><span class="wm">${mark()}Code</span><main>${art()}${view("app", said("You’re in.", "登录好了。"), said("<b>{{identity}}</b> is signed in on this computer. You can close this tab.", "这台电脑已登录 <b>{{identity}}</b>，可以关掉这个标签页了。"))}${view("terminal", said("You’re in.", "登录好了。"), said("<b>{{identity}}</b> is signed in. Close this tab and go back to your terminal.", "已登录 <b>{{identity}}</b>。关掉这个标签页，回到终端即可。"))}${view("cancelled", said("Not signed in.", "没有登录。"), said("You cancelled, and nothing changed. Start again from s1code.", "你取消了，什么都没有改变。想登录时回到 s1code 再点一次。"))}${view("failed", said("Sign-in failed.", "登录失败了。"), said("Nothing changed on this computer. Start again from s1code.", "这台电脑上什么都没有改变，请回到 s1code 重试。"))}${view("expired", said("This page expired.", "页面过期了。"), said("It belongs to an earlier sign-in. Start again from s1code.", "它属于之前的一次登录，请回到 s1code 重新开始。"))}<a class="btn" href="{{open}}">${said("Open s1code", "打开 s1code")}</a></main>
<script>const open=document.querySelector("a");if(open.getAttribute("href"))location.replace(open.href)</script></html>
`;
