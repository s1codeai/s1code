import type { LoadedClerk, SignInResource, SignUpResource } from "@clerk/shared/types";
import {
  PORTAL,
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

type View = "start" | "code" | "busy";
type Provider = "oauth_github" | "oauth_google";
type Attempt = { kind: "in"; at: SignInResource } | { kind: "up"; at: SignUpResource };

const PLACE: Record<View, number> = { start: 0, code: 190, busy: 330 };
const RESEND_SECONDS = 30;

const you = team(PLACE.start);
const target = destination(`${PORTAL}/user`);
const form = find<HTMLFormElement>(".mail");
const email = find<HTMLInputElement>("input", form);
const digits = find<HTMLInputElement>(".sl input");
const boxes = [...document.querySelectorAll<HTMLElement>(".sl i")];
const again = find<HTMLButtonElement>("[data-again]");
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
};

const working = async (button: HTMLButtonElement | null, task: () => Promise<void>) => {
  say("");
  for (const control of controls) control.disabled = true;
  button?.setAttribute("aria-busy", "true");
  try {
    await task();
  } catch (error) {
    say(messageFor(error));
  } finally {
    for (const control of controls) control.disabled = false;
    button?.removeAttribute("aria-busy");
  }
};

const finish = async (session: string | null) => {
  const clerk = await loading;
  if (!session)
    return location.assign(`${PORTAL}/sign-in?${new URLSearchParams({ redirect_url: target })}`);
  you.go(560);
  await clerk.setActive({ session, redirectUrl: target });
};

const send = async (current: Attempt) => {
  if (current.kind === "up") {
    await current.at.prepareEmailAddressVerification({ strategy: "email_code" });
    return;
  }
  const factor = current.at.supportedFirstFactors?.find(
    ({ strategy }) => strategy === "email_code",
  );
  if (factor?.strategy !== "email_code") return finish(null);
  await current.at.prepareFirstFactor({
    strategy: "email_code",
    emailAddressId: factor.emailAddressId,
  });
};

const open = async (address: string): Promise<Attempt> => {
  const { client } = await loading;
  try {
    return { kind: "in", at: await client.signIn.create({ identifier: address }) };
  } catch (error) {
    if (codeOf(error) !== "form_identifier_not_found") throw error;
    return { kind: "up", at: await client.signUp.create({ emailAddress: address }) };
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
  const current = attempt!;
  const result =
    current.kind === "in"
      ? await current.at.attemptFirstFactor({ strategy: "email_code", code })
      : await current.at.attemptEmailAddressVerification({ code });
  await finish(result.status === "complete" ? result.createdSessionId : null);
};

email.addEventListener("input", () => {
  form.classList.toggle("ok", email.validity.valid);
  you.name(email.value || pick("You", "你"));
});

form.addEventListener("submit", (event) => {
  event.preventDefault();
  const address = email.value.trim();
  void working(find<HTMLButtonElement>("button", form), async () => {
    attempt = await open(address);
    await send(attempt);
    find("[data-view=code] [data-email]").textContent = address;
    digits.value = "";
    draw();
    show("code");
    cool();
  });
});

digits.addEventListener("input", async () => {
  digits.value = digits.value.replace(/\D/g, "").slice(0, 6);
  draw();
  say("");
  find(".sl").classList.remove("bad");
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

again.addEventListener("click", () =>
  working(null, async () => {
    await send(attempt!);
    digits.value = "";
    draw();
    digits.focus();
    cool();
  }),
);

find("[data-other]").addEventListener("click", () => {
  say("");
  show("start");
  email.focus();
});

for (const button of document.querySelectorAll<HTMLButtonElement>("[data-provider]")) {
  button.addEventListener("click", () =>
    working(button, async () => {
      you.go(120);
      const { client } = await loading;
      await client.signIn.authenticateWithRedirect({
        strategy: button.dataset["provider"] as Provider,
        redirectUrl: signInPage(target, { returned: "1" }),
        redirectUrlComplete: target,
      });
    }),
  );
}

const language = find<HTMLAnchorElement>("[data-language]");
language.search = location.search;

const returned = async (clerk: LoadedClerk) => {
  show("busy");
  const start = signInPage(target);
  await clerk.handleRedirectCallback(
    {
      signInUrl: start,
      signUpUrl: start,
      continueSignUpUrl: `${PORTAL}/sign-up/continue`,
      signInForceRedirectUrl: target,
      signUpForceRedirectUrl: target,
    },
    async (to) => location.assign(clerk.buildUrlWithAuth(to)),
  );
};

const begin = async () => {
  const clerk = await loading;
  if (params.has("returned")) return returned(clerk);
  if (clerk.session) {
    you.go(560);
    await clerk.redirectWithAuth(target);
    return;
  }
  const failure = clerk.client.signIn.firstFactorVerification.error;
  if (failure) say(messageFor({ errors: [failure] }));
};
begin().catch((error) => {
  show("start");
  say(messageFor(error));
});
