import {
  addressOf,
  clerk as loading,
  find,
  messageFor,
  params,
  pick,
  say,
  signInPage,
} from "./clerk.ts";
import { team } from "./crew.ts";
import { introduce, offerSwitch } from "./request.ts";

declare const CLERK_ORIGIN: string;

const OWNED_BY_THE_FORM = ["consented", "organization_id"];

const you = team(370);
const form = find<HTMLFormElement>("form");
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
  find("[data-destination]").textContent = new URL(redirectUri).host;
  find("[data-redirect]").textContent = redirectUri;
  find("[data-fields]").replaceChildren(
    ...[...params]
      .filter(([name]) => !OWNED_BY_THE_FORM.includes(name))
      .map(([name, value]) =>
        Object.assign(document.createElement("input"), { type: "hidden", name, value }),
      ),
  );
  form.action = clerk.oauthApplication.buildConsentActionUrl({ clientId });
  you.name(addressOf(clerk.user));
  introduce(clerk.user, info.oauthApplicationName, info.scopes);
};

form.addEventListener("submit", (event) => {
  const allowed = (event.submitter as HTMLButtonElement).value === "true";
  you.go(allowed ? 560 : 0);
});

offerSwitch(() => request);

load().catch((error) => say(messageFor(error)));
