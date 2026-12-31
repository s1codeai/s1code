import type {
  LoadedClerk,
  SignInResource,
  SignUpResource,
  UserResource,
} from "@clerk/shared/types";
import {
  PORTAL,
  SIGN_IN_URL,
  addressOf,
  clerk as loading,
  codeOf,
  destination,
  find,
  messageFor,
  params,
  pick,
  say,
  signInPage,
} from "./clerk.ts";
import { team } from "./crew.ts";

type View = "start" | "code" | "busy" | "in";
type Provider = "oauth_github" | "oauth_google";
type Attempt = { kind: "in"; at: SignInResource } | { kind: "up"; at: SignUpResource };

const PLACE: Record<View, number> = { start: 0, code: 190, busy: 330, in: Infinity };
const RESEND_SECONDS = 30;
const CHECK = "#check";

const you = team(PLACE.start);
const asked = destination("");
const target = asked || SIGN_IN_URL;
const known = params.has("returned") || /__client_uat(_\w+)?=[1-9]/.test(document.cookie);
const form = find<HTMLFormElement>(".mail");
const email = find<HTMLInputElement>("input", form);
const digits = find<HTMLInputElement>(".sl input");
const boxes = [...document.querySelectorAll<HTMLElement>(".sl i")];
const again = find<HTMLButtonElement>("[data-again]");
const check = find<HTMLDivElement>("[data-check]");
const controls = [...document.querySelectorAll<HTMLButtonElement>("[data-provider], .mail button")];
let attempt: Attempt | null = null;

const show = (view: View) => {
  for (const section of document.querySelectorAll<HTMLElement>("[data-view]")) {
    section.hidden = section.dataset["view"] !== view;
  }
  you.go(PLACE[view]);
  if (view === "code") digits.focus();
};

const draw = () => {
  boxes.forEach((box, i) => {
    box.textContent = digits.value[i] ?? "";
    box.className = i === digits.value.length ? "at" : "";
  });
  find(".sl").classList.remove("bad");
};

const failed = (error: unknown) => {
  if (!find("[data-view=busy]").hidden) show("start");
  say(messageFor(error));
};

const working = async (button: HTMLButtonElement | null, task: () => Promise<void>) => {
  say("");
  for (const control of controls) control.disabled = true;
  button?.setAttribute("aria-busy", "true");
  try {
    await task();
  } catch (error) {
    failed(error);
  } finally {
    for (const control of controls) control.disabled = false;
    button?.removeAttribute("aria-busy");
  }
};

const welcome = (user: UserResource) => {
  const address = addressOf(user);
  find("[data-view=in] [data-email]").textContent = address;
  you.name(address);
  show("in");
};

const finish = async (session: string | null) => {
  const clerk = await loading;
  if (!session)
    return location.assign(`${PORTAL}/sign-in?${new URLSearchParams({ redirect_url: target })}`);
  if (!asked) {
    await clerk.setActive({ session });
    return welcome(clerk.user!);
  }
  you.go(560);
  await clerk.setActive({ session, redirectUrl: target });
};

const cleared = async <T extends SignInResource | SignUpResource>(at: T): Promise<T> => {
  if (!at.protectCheck) return at;
  show("busy");
  const setWidgetVisible = async (visible: boolean) => void check.classList.toggle("on", visible);
  try {
    for (let tries = 0; at.protectCheck && tries < 3; tries++) {
      const { sdkUrl, token, uiHints } = at.protectCheck;
      const { default: prove } = await import(sdkUrl);
      await at.submitProtectCheck({
        proofToken: await prove(check, { token, uiHints, setWidgetVisible }),
      });
    }
  } catch {}
  check.replaceChildren();
  await setWidgetVisible(false);
  if (at.protectCheck) throw { code: "protect_check_failed" };
  return at;
};

const prepare = async ({ kind, at }: Attempt) => {
  if (kind === "up") return at.prepareEmailAddressVerification({ strategy: "email_code" });
  const factor = at.supportedFirstFactors?.find(({ strategy }) => strategy === "email_code");
  if (factor?.strategy !== "email_code") return finish(null);
  return at.prepareFirstFactor({ strategy: "email_code", emailAddressId: factor.emailAddressId });
};

const send = async (current: Attempt) => {
  const at = await prepare(current);
  if (at?.protectCheck) {
    await cleared(at);
    await prepare(current);
  }
  digits.value = "";
  draw();
  show("code");
  cool();
};

const open = async (address: string): Promise<Attempt> => {
  const { client } = await loading;
  try {
    return { kind: "in", at: await cleared(await client.signIn.create({ identifier: address })) };
  } catch (error) {
    if (codeOf(error) !== "form_identifier_not_found") throw error;
    return { kind: "up", at: await cleared(await client.signUp.create({ emailAddress: address })) };
  }
};

const cool = () => {
  const name = pick("Send a new code", "重新发送");
  let left = RESEND_SECONDS;
  again.disabled = true;
  const tick = () => {
    again.textContent = left ? `${name} (${left})` : name;
    again.disabled = left > 0;
    if (left--) setTimeout(tick, 1000);
  };
  tick();
};

const verify = async (code: string) => {
  const { kind, at } = attempt!;
  const result = await cleared(
    kind === "in"
      ? await at.attemptFirstFactor({ strategy: "email_code", code })
      : await at.attemptEmailAddressVerification({ code }),
  );
  await finish(result.status === "complete" ? result.createdSessionId : null);
};

const leave = async (strategy: Provider) => {
  const { client } = await loading;
  const request = {
    strategy,
    redirectUrl: signInPage(target, { returned: "1" }),
    redirectUrlComplete: target,
  };
  try {
    await client.signIn.authenticateWithRedirect(request);
  } catch (error) {
    if (codeOf(error) !== "protect_check_required") throw error;
    await cleared(client.signIn);
    await client.signIn.authenticateWithRedirect({ ...request, continueSignIn: true });
  }
};

email.addEventListener("input", () => {
  form.classList.toggle("ok", email.validity.valid);
  you.name(email.value);
});

form.addEventListener("submit", (event) => {
  event.preventDefault();
  const address = email.value.trim();
  void working(find<HTMLButtonElement>("button", form), async () => {
    attempt = await open(address);
    find("[data-view=code] [data-email]").textContent = address;
    await send(attempt);
  });
});

digits.addEventListener("input", async () => {
  digits.value = digits.value.replace(/\D/g, "").slice(0, 6);
  draw();
  say("");
  you.go(PLACE.code + digits.value.length * 23);
  if (digits.value.length < 6) return;
  digits.disabled = true;
  await working(null, () => verify(digits.value));
  digits.disabled = false;
  if (find(".er").hidden) return;
  find(".sl").classList.add("bad");
  digits.focus();
  digits.select();
});

again.addEventListener("click", () => working(null, () => send(attempt!)));

find("[data-other]").addEventListener("click", () => {
  say("");
  show("start");
  email.focus();
});

for (const button of document.querySelectorAll<HTMLButtonElement>("[data-provider]")) {
  button.addEventListener("click", () =>
    working(button, () => {
      you.go(120);
      return leave(button.dataset["provider"] as Provider);
    }),
  );
}

const leaving = find<HTMLButtonElement>("[data-sign-out]");
leaving.addEventListener("click", () =>
  working(leaving, async () => (await loading).signOut({ redirectUrl: SIGN_IN_URL })),
);

const language = find<HTMLAnchorElement>("[data-language]");
language.search = location.search;

const resume = async ({ client: { signIn, signUp } }: LoadedClerk) => {
  const newcomer = signIn.protectCheck && signIn.firstFactorVerification.status === "transferable";
  await cleared(signIn);
  if (signIn.createdSessionId) return finish(signIn.createdSessionId);
  const account = await cleared(newcomer ? await signUp.create({ transfer: true }) : signUp);
  await finish(account.createdSessionId);
};

const returned = async (clerk: LoadedClerk) => {
  const start = signInPage(target);
  await clerk.handleRedirectCallback(
    {
      signInUrl: start,
      signUpUrl: start,
      continueSignUpUrl: `${PORTAL}/sign-up/continue`,
      signInForceRedirectUrl: target,
      signUpForceRedirectUrl: target,
      signInProtectCheckUrl: CHECK,
      signUpProtectCheckUrl: CHECK,
    },
    async (to) => (to === CHECK ? resume(clerk) : location.assign(clerk.buildUrlWithAuth(to))),
  );
};

const begin = async () => {
  if (known) show("busy");
  const clerk = await loading;
  if (params.has("returned")) return returned(clerk);
  if (clerk.user) {
    if (!asked) return welcome(clerk.user);
    you.go(560);
    await clerk.redirectWithAuth(target);
    return;
  }
  if (known) show("start");
  const failure = clerk.client.signIn.firstFactorVerification.error;
  if (failure) say(messageFor({ errors: [failure] }));
};
begin().catch(failed);
