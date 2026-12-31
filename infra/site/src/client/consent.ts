import { clerk as loading, find, messageFor, params, pick, say, signInPage } from "./clerk.ts";
import { team } from "./crew.ts";

declare const CLERK_ORIGIN: string;

const SCOPES: Record<string, () => string> = {
  openid: () => pick("Know which account is yours", "知道哪个账号是你的"),
  profile: () => pick("Read your name and picture", "读取你的名字和头像"),
  email: () => pick("Read your email address", "读取你的邮箱"),
  offline_access: () => pick("Stay signed in until you sign out", "保持登录，直到你退出"),
};
const OWNED_BY_THE_FORM = ["consented", "organization_id"];

const you = team(370);
const form = find<HTMLFormElement>("form");
const buttons = [...form.querySelectorAll<HTMLButtonElement>("[name=consented]")];
const request = `${CLERK_ORIGIN}/oauth/authorize?${params}`;

const load = async () => {
  const clientId = params.get("client_id");
  const redirectUri = params.get("redirect_uri");
  const scope = params.get("scope");
  if (!clientId || !redirectUri) {
    return say(pick("This page only works when an app opens it.", "这个页面只能由应用打开。"));
  }
  const clerk = await loading;
  if (!clerk.user) return location.replace(signInPage(request));
  const info = await clerk.oauthApplication.getConsentInfo({
    oauthClientId: clientId,
    ...(scope && { scope }),
    redirectUri,
  });
  const address = clerk.user.primaryEmailAddress?.emailAddress ?? clerk.user.id;
  find("[data-app]").textContent = info.oauthApplicationName;
  find("[data-email]").textContent = address;
  find("[data-destination]").textContent = new URL(redirectUri).host;
  find("[data-redirect]").textContent = redirectUri;
  you.name(address);

  const list = find("[data-scopes]");
  const sample = list.firstElementChild!;
  list.replaceChildren(
    ...info.scopes
      .filter(({ requiresConsent }) => requiresConsent)
      .map(({ scope, description }) => {
        const item = sample.cloneNode(true) as HTMLElement;
        item.lastElementChild!.textContent = SCOPES[scope]?.() ?? description ?? scope;
        return item;
      }),
  );
  find("[data-fields]").replaceChildren(
    ...[...params]
      .filter(([name]) => !OWNED_BY_THE_FORM.includes(name))
      .map(([name, value]) =>
        Object.assign(document.createElement("input"), { type: "hidden", name, value }),
      ),
  );
  form.action = clerk.oauthApplication.buildConsentActionUrl({ clientId });
  for (const button of buttons) button.disabled = false;
  form.removeAttribute("data-pending");
};

form.addEventListener("submit", (event) => {
  const allowed = (event.submitter as HTMLButtonElement).value === "true";
  you.go(allowed ? 560 : 0);
});

find("[data-switch]").addEventListener("click", async () => {
  const clerk = await loading;
  await clerk.signOut({ redirectUrl: signInPage(request) });
});

load().catch((error) => say(messageFor(error)));
