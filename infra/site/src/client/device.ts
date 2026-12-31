import {
  addressOf,
  clerk as loading,
  codeOf,
  find,
  messageFor,
  params,
  pick,
  say,
  signInPage,
} from "./clerk.ts";
import { team } from "./crew.ts";
import { enable, introduce, offerSwitch } from "./request.ts";
import { slots } from "./slots.ts";

type View = "code" | "ask" | "approved" | "denied" | "used";

const PLACE: Record<View, number> = { code: 0, ask: 370, approved: Infinity, denied: 0, used: 0 };
const LENGTH = 8;

const PROBLEMS: Record<string, () => string> = {
  resource_not_found: () =>
    pick(
      "No device is waiting with that code. Check the letters.",
      "没有设备在等这个代码，请再核对一下。",
    ),
  oauth_device_code_expired: () =>
    pick("That code expired. Start again on your device.", "代码过期了，请在设备上重新开始。"),
};

const you = team(PLACE.code);
const clean = (text: string) => text.toUpperCase().replace(/[^A-Z]/g, "");
let code = clean(params.get("user_code") ?? "");

const show = (view: View) => {
  for (const section of document.querySelectorAll<HTMLElement>("[data-view]")) {
    section.hidden = section.dataset["view"] !== view;
  }
  you.go(PLACE[view]);
};

const refuse = (error: unknown) => {
  show("code");
  say((PROBLEMS[codeOf(error)] ?? (() => messageFor(error)))());
  letters.refuse();
};

const look = async () => {
  history.replaceState(null, "", `?${new URLSearchParams({ user_code: code })}`);
  const clerk = await loading;
  const info = await clerk.oauthApplication.lookupDeviceVerification({ userCode: code });
  if (info.status !== "pending") return show(info.status === "denied" ? "denied" : "used");
  introduce(clerk.user!, info.oauthApplicationName, info.scopes);
  find("[data-code]").textContent = `${code.slice(0, 4)}-${code.slice(4)}`;
  show("ask");
};

const letters = slots(find(".sl"), clean, async (typed) => {
  say("");
  you.go(typed.length * 24);
  if (typed.length < LENGTH) return;
  code = typed;
  letters.lock(true);
  const problem = await look().then(
    () => null,
    (error: unknown) => ({ error }),
  );
  letters.lock(false);
  if (problem) refuse(problem.error);
});

find("form").addEventListener("submit", async (event) => {
  event.preventDefault();
  const button = event.submitter as HTMLButtonElement;
  const approved = button.value === "true";
  const clerk = await loading;
  enable(false);
  button.setAttribute("aria-busy", "true");
  try {
    await clerk.oauthApplication.submitDeviceVerification({ userCode: code, approved });
    show(approved ? "approved" : "denied");
  } catch (error) {
    if (codeOf(error) === "bad_request") show("used");
    else refuse(error);
  }
  button.removeAttribute("aria-busy");
});

offerSwitch(() => location.href);

const begin = async () => {
  if (code.length === LENGTH) show("ask");
  const { user } = await loading;
  if (!user) return location.replace(signInPage(location.href));
  const address = addressOf(user);
  you.name(address);
  find("[data-view=approved] [data-email]").textContent = address;
  if (code.length === LENGTH) await look();
  else letters.focus();
};
begin().catch(refuse);
