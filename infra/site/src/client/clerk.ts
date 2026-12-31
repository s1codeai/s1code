import type { BrowserClerk, LoadedClerk, UserResource } from "@clerk/shared/types";

declare const CLERK_ORIGIN: string;
declare const CLERK_KEY: string;
declare const CLERK_SCRIPT: string;
declare const CLERK_PORTAL: string;

export const chinese = document.documentElement.lang === "zh-CN";
export const pick = (en: string, zh: string) => (chinese ? zh : en);
export const PORTAL = CLERK_PORTAL;
export const params = new URLSearchParams(location.search);

const SIGN_IN = "/sign-in";
export const SIGN_IN_URL =
  location.origin +
  (location.pathname.endsWith(SIGN_IN) ? location.pathname : `/${chinese ? "zh" : "en"}${SIGN_IN}`);

const origins = [location.origin, CLERK_ORIGIN, CLERK_PORTAL];

export const destination = (fallback: string) => {
  const requested = params.get("redirect_url");
  if (!requested) return fallback;
  const url = URL.parse(requested, location.origin);
  return url && origins.includes(url.origin) ? url.href : fallback;
};

export const addressOf = (user: UserResource) => user.primaryEmailAddress?.emailAddress ?? user.id;

export const signInPage = (returnTo: string, extra: Record<string, string> = {}) =>
  `${SIGN_IN_URL}?${new URLSearchParams({ redirect_url: returnTo, ...extra })}`;

export const clerk = new Promise<LoadedClerk>((resolve, reject) => {
  const script = document.createElement("script");
  script.src = CLERK_SCRIPT;
  script.async = true;
  script.crossOrigin = "anonymous";
  script.dataset["clerkPublishableKey"] = CLERK_KEY;
  script.addEventListener("error", () => reject(new Error("clerk_unreachable")));
  script.addEventListener("load", () => {
    const { Clerk } = window as unknown as { Clerk: BrowserClerk };
    Clerk.load({
      signInUrl: SIGN_IN_URL,
      signUpUrl: SIGN_IN_URL,
      allowedRedirectOrigins: origins,
      telemetry: false,
    }).then(() => resolve(Clerk as LoadedClerk), reject);
  });
  document.head.append(script);
});
clerk.catch(() => {});

type Problem = { code?: string; errors?: { code: string }[] };
export const codeOf = (error: unknown) => {
  const problem = error as Problem | null;
  return problem?.errors?.[0]?.code ?? problem?.code ?? "";
};

const refused = () =>
  pick(
    "This sign-in looked unusual and was refused. Try another way to sign in.",
    "这次登录看起来异常，已被拒绝。请换一种方式登录。",
  );

const MESSAGES: Record<string, () => string> = {
  form_code_incorrect: () =>
    pick("That code did not match. Use the newest email.", "验证码不对，请用最新一封邮件里的。"),
  verification_expired: () =>
    pick("That code expired. Send a new one.", "验证码过期了，请重新发送。"),
  verification_failed: () =>
    pick("Too many wrong codes. Send a new one.", "输错次数太多，请重新发送验证码。"),
  form_param_format_invalid: () => pick("Check the email address.", "请检查邮箱地址。"),
  too_many_requests: () =>
    pick("Too many tries. Wait a minute and try again.", "尝试太频繁，请过一分钟再试。"),
  user_locked: () =>
    pick(
      "Too many tries. This account is paused for an hour.",
      "尝试次数太多，这个账号暂停登录一小时。",
    ),
  protect_check_failed: () =>
    pick("The security check did not pass. Try again.", "安全检查没有通过，请再试一次。"),
  action_blocked: refused,
  device_blocked: refused,
  oauth_access_denied: () =>
    pick("You cancelled, and nothing changed.", "你取消了，什么都没有改变。"),
};

export const messageFor = (error: unknown) =>
  (
    MESSAGES[codeOf(error)] ??
    (() => pick("Could not reach the sign-in service. Try again.", "连不上登录服务，请再试一次。"))
  )();

export const find = <T extends Element = HTMLElement>(
  selector: string,
  root: ParentNode = document,
) => root.querySelector<T>(selector)!;

const alert = find(".er");
export const say = (text: string) => {
  alert.textContent = text;
  alert.hidden = !text;
};
