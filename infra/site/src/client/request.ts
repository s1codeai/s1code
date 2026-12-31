import type { OAuthConsentScope, UserResource } from "@clerk/shared/types";
import { addressOf, clerk as loading, find, pick, signInPage } from "./clerk.ts";

const SCOPES: Record<string, () => string> = {
  openid: () => pick("Know which account is yours", "知道哪个账号是你的"),
  profile: () => pick("Read your name and picture", "读取你的名字和头像"),
  email: () => pick("Read your email address", "读取你的邮箱"),
  offline_access: () => pick("Stay signed in until you sign out", "保持登录，直到你退出"),
};

const form = find<HTMLFormElement>("form");
const buttons = [...form.querySelectorAll<HTMLButtonElement>("[name=consented]")];

export const enable = (enabled: boolean) => {
  for (const button of buttons) button.disabled = !enabled;
};

export const introduce = (user: UserResource, app: string, scopes: OAuthConsentScope[]) => {
  find("[data-app]").textContent = app;
  find("[data-email]").textContent = addressOf(user);
  const list = find("[data-scopes]");
  const sample = list.firstElementChild!;
  list.replaceChildren(
    ...scopes
      .filter(({ requiresConsent }) => requiresConsent)
      .map(({ scope, description }) => {
        const item = sample.cloneNode(true) as HTMLElement;
        item.lastElementChild!.textContent = SCOPES[scope]?.() ?? description ?? scope;
        return item;
      }),
  );
  enable(true);
  form.removeAttribute("data-pending");
};

export const offerSwitch = (back: () => string) =>
  find("[data-switch]").addEventListener("click", async () => {
    const clerk = await loading;
    await clerk.signOut({ redirectUrl: signInPage(back()) });
  });
