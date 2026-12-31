import { crew } from "../agents.ts";
import { trackArt } from "../art.ts";
import { CLERK } from "../clerk.ts";
import {
  document,
  google,
  icon,
  logo,
  translator,
  wordmark,
  type Lang,
  type Translate,
} from "../ui.ts";

const PLACE = { start: 0, consent: 370 } as const;

type Auth = { lang: Lang; styles: string; script: string };

const frame = (
  { lang, styles, script }: Auth,
  page: { path: string; title: string; views: string; position: number; footer: string },
) => {
  const t = translator(lang);
  return document({
    lang,
    path: page.path,
    title: page.title,
    styles,
    script,
    head: `<meta name="referrer" content="strict-origin-when-cross-origin"><link rel="preload" as="script" crossorigin="anonymous" href="${CLERK.script}">`,
    body: `<div class="top">${wordmark(null)}</div><main class="page"><div class="f">${page.views}<p class="er" role="alert" hidden></p><noscript><p class="er">${t("Signing in needs JavaScript.", "登录需要开启 JavaScript。")}</p></noscript></div>${trackArt("a", crew(t("You", "你"), page.position))}</main><div class="foot">${page.footer}<span class="ck">${icon("shield")}Secured by Clerk</span></div>`,
  });
};

const language = (t: Translate, lang: Lang, path: string) =>
  `<a data-language href="/${lang === "zh" ? "en" : "zh"}${path}">${t("中文", "English")}</a>`;

export const signIn = (auth: Auth) => {
  const t = translator(auth.lang);
  const provider = (strategy: string, style: string, mark: string, name: string) =>
    `<button class="b ${style}" type="button" data-provider="${strategy}">${mark}${t(`Continue with ${name}`, `用 ${name} 继续`)}</button>`;
  return frame(auth, {
    path: "/sign-in",
    title: t("Sign in · S1 Connect", "登录 · S1 Connect"),
    position: PLACE.start,
    footer: `<a href="/privacy">${t("Privacy", "隐私")}</a>${language(t, auth.lang, "/sign-in")}`,
    views: `<section data-view="start"><h1>${t("Sign in", "登录")}</h1><p class="why">${t("S1 Connect reaches your own machines from any of your devices. It does not store your code or chats.", "用 S1 Connect 在任何设备上连到自己的机器。它不保存你的代码和对话。")}</p><div class="st">${provider("oauth_github", "s", logo("github"), "GitHub")}${provider("oauth_google", "o", google, "Google")}<div class="or">${t("or", "或")}</div><form class="mail"><input name="email" type="email" required autocomplete="email" placeholder="you@example.com" aria-label="${t("Email", "邮箱")}"><button>${t("Email a code", "发送验证码")}</button></form></div><p class="nt">${t("No password to remember. New accounts start here too.", "不用记密码，新账号也从这里开始。")}</p></section>
<section data-view="code" hidden><h1>${t("Check your email", "看一下邮箱")}</h1><p class="why">${t("Six digits are on their way to <b data-email></b>.", "6 位数字已发到 <b data-email></b>。")}</p><div class="sl">${"<i></i>".repeat(6)}<input inputmode="numeric" autocomplete="one-time-code" maxlength="6" pattern="[0-9]*" aria-label="${t("Code", "验证码")}"></div><div class="lk"><button class="u" type="button" data-again>${t("Send a new code", "重新发送")}</button><button class="u" type="button" data-other>${t("Use another email", "换个邮箱")}</button></div></section>
<section data-view="busy" hidden><h1>${t("Signing you in", "正在登录")}</h1><p class="why">${t("One moment.", "请稍等。")}</p><div data-check></div></section>
<section data-view="in" hidden><h1>${t("You’re in.", "登录好了。")}</h1><p class="why">${t("This browser is signed in as <b data-email></b>. To reach your machines, sign in from s1code too.", "这个浏览器已登录 <b data-email></b>。要连自己的机器，请在 s1code 里也登录一次。")}</p><div class="st"><a class="b s" href="s1code://open">${t("Open s1code", "打开 s1code")}</a></div><div class="lk"><button class="u" type="button" data-sign-out>${t("Sign out", "退出登录")}</button></div></section>`,
  });
};

const request = (t: Translate, why: string, before = "", after = "") =>
  `<form method="post" data-pending><h1>${t("Let <span data-app>s1code</span> in?", "允许 <span data-app>s1code</span> 登录？")}</h1><p class="why">${why}</p><ul class="gv"><li>${icon("person")}<span data-email>you@example.com</span><button class="u" type="button" data-switch>${t("Not you?", "不是你？")}</button></li></ul><ul class="gv" data-scopes><li>${icon("check")}<span>${t("Read your name and picture", "读取你的名字和头像")}</span></li><li>${icon("check")}<span>${t("Read your email address", "读取你的邮箱")}</span></li><li>${icon("check")}<span>${t("Stay signed in until you sign out", "保持登录，直到你退出")}</span></li></ul>${before}<div class="two"><button class="b o" name="consented" value="false" disabled>${t("Cancel", "取消")}</button><button class="b s" name="consented" value="true" disabled>${t("Allow", "允许")}</button></div>${after}</form>`;

export const consent = (auth: Auth) => {
  const t = translator(auth.lang);
  return frame(auth, {
    path: "/oauth-consent",
    title: t("Allow sign-in · S1 Connect", "允许登录 · S1 Connect"),
    position: PLACE.consent,
    footer: "",
    views: request(
      t,
      t("It asks to use your S1 Connect account.", "它想使用你的 S1 Connect 账号。"),
      "<div data-fields></div>",
      `<details class="nt"><summary>${t("Then you go back to <b data-destination>127.0.0.1</b>.", "完成后回到 <b data-destination>127.0.0.1</b>。")}</summary><code data-redirect></code></details>`,
    ),
  });
};

export const device = (auth: Auth) => {
  const t = translator(auth.lang);
  const view = (name: string, title: string, text: string, rest = "") =>
    `<section data-view="${name}" hidden><h1>${title}</h1><p class="why">${text}</p>${rest}</section>`;
  return frame(auth, {
    path: "/device",
    title: t("Allow sign-in · S1 Connect", "允许登录 · S1 Connect"),
    position: PLACE.start,
    footer: "",
    views: `<section data-view="code"><h1>${t("Enter your code", "输入代码")}</h1><p class="why">${t("The device you are signing in shows eight letters.", "要登录的设备上会显示 8 个字母。")}</p><div class="sl w">${"<i></i>".repeat(8)}<input autocomplete="off" autocapitalize="characters" spellcheck="false" maxlength="9" aria-label="${t("Code", "代码")}"></div></section>
<section data-view="ask" hidden>${request(t, t("Only allow this if your device shows <b data-code>the same code</b>.", "请先确认你的设备上显示的也是 <b data-code>这个代码</b>。"))}</section>
${view("approved", t("You’re in.", "登录好了。"), t("The device that showed the code is signed in as <b data-email></b>. You can close this tab.", "显示代码的那台设备已登录 <b data-email></b>，可以关掉这个标签页了。"))}
${view("denied", t("Not signed in.", "没有登录。"), t("You cancelled, and nothing changed.", "你取消了，什么都没有改变。"))}
${view("used", t("This code was already used.", "这个代码已经用过了。"), t("If your device still needs a sign-in, start again on it.", "如果设备还没有登录，请在它上面重新开始。"))}`,
  });
};
