import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { after, before, test } from "node:test";
import { chromium, type Browser, type BrowserContextOptions, type Page } from "playwright-core";
import { CLERK } from "../src/clerk.ts";
import { ORIGIN, serve } from "./serve.ts";

const STAND_IN = readFileSync(new URL("clerk-stand-in.js", import.meta.url), "utf8");
const AUTHORIZE = `${CLERK.origin}/oauth/authorize?client_id=desk&state=abc`;
const SIGN_IN = `/en/sign-in?${new URLSearchParams({ redirect_url: AUTHORIZE })}`;
const REQUEST = new URLSearchParams({
  client_id: "desk",
  redirect_uri: "http://127.0.0.1:51234/callback",
  scope: "openid email teams:read",
  state: "abc",
  code_challenge: "xyz",
  consented: "true",
  organization_id: "org_forced",
});

const DEVICE = "/en/device?user_code=WDJB-MJHT";

type Plan = {
  newcomer?: boolean;
  signedIn?: boolean;
  returnedWith?: string;
  check?: string;
  decided?: boolean;
  stubborn?: boolean;
};

let browser: Browser;
before(async () => {
  browser = await chromium.launch({ channel: "chrome" });
});
after(() => browser.close());

const visit = async (path: string, plan: Plan = {}, options: BrowserContextOptions = {}) => {
  const context = await browser.newContext({ reducedMotion: "reduce", ...options });
  const requests = await serve(context, STAND_IN);
  await context.addInitScript(
    (value) => sessionStorage.setItem("plan", value),
    JSON.stringify(plan),
  );
  const page = await context.newPage();
  const problems: string[] = [];
  page.on("pageerror", (error) => problems.push(error.message));
  page.on("console", (message) => message.type() === "error" && problems.push(message.text()));
  await page.goto(ORIGIN + path);
  return { page, requests, problems, close: () => context.close() };
};

const calls = (page: Page, name: string) =>
  page.evaluate(
    (wanted) =>
      (window as unknown as { calls: [string, unknown][] }).calls
        .filter(([called]) => called === wanted)
        .map(([, value]) => value),
    name,
  );

const shifted = (page: Page) =>
  page.evaluate(
    () =>
      new Promise<number>((resolve) => {
        let total = 0;
        const add = (entries: PerformanceEntryList) => {
          for (const entry of entries) total += (entry as unknown as { value: number }).value;
        };
        const observer = new PerformanceObserver((list) => add(list.getEntries()));
        observer.observe({ type: "layout-shift", buffered: true });
        requestAnimationFrame(() =>
          setTimeout(() => {
            add(observer.takeRecords());
            resolve(total);
          }),
        );
      }),
  );

const enter = async (page: Page, code: string) => {
  await page.fill("[name=email]", "mia@example.com");
  await page.click(".mail button");
  await page.locator(".sl input").pressSequentially(code);
};

test("an email code signs a returning person in and goes back to the request", async () => {
  const { page, problems, close } = await visit(SIGN_IN);
  await enter(page, "482913");
  await page.waitForURL(AUTHORIZE);
  assert.deepEqual(problems, []);
  await close();
});

test("an unknown email starts an account with the same code", async () => {
  const { page, close } = await visit(SIGN_IN, { newcomer: true });
  await enter(page, "4829");
  assert.deepEqual(await calls(page, "signUp.create"), [{ emailAddress: "mia@example.com" }]);
  await page.locator(".sl input").pressSequentially("13");
  await page.waitForURL(AUTHORIZE);
  await close();
});

test("a wrong code says so and can be typed again", async () => {
  const { page, close } = await visit(SIGN_IN);
  await enter(page, "000000");
  await page.getByRole("alert").getByText("That code did not match").waitFor();
  await page.keyboard.type("482913");
  await page.waitForURL(AUTHORIZE);
  await close();
});

test("a provider returns to this page, which finishes the sign-in", async () => {
  const { page, close } = await visit(SIGN_IN);
  await page.click("[data-provider=oauth_google]");
  await page.waitForFunction(() => document.querySelector("[aria-busy]") === null);
  const [request] = (await calls(page, "signIn.redirect")) as {
    redirectUrl: string;
    strategy: string;
  }[];
  assert.equal(request!.strategy, "oauth_google");
  await page.goto(request!.redirectUrl);
  await page.waitForURL(AUTHORIZE);
  await close();
});

test("a security check can interrupt any step of an email sign-in", async () => {
  await Promise.all(
    ["signIn", "signUp"].flatMap((kind) =>
      ["create", "prepare", "attempt"].map(async (step) => {
        const plan = { check: `${kind}.${step}`, newcomer: kind === "signUp" };
        const { page, problems, close } = await visit(SIGN_IN, plan);
        const pass = page.getByRole("button", { name: "Pass" });
        await page.fill("[name=email]", "mia@example.com");
        await page.click(".mail button");
        if (step !== "attempt") await pass.click();
        await page.getByRole("heading", { name: "Check your email" }).waitFor();
        const sent = await calls(page, `${kind}.prepare`);
        assert.equal(sent.length, step === "prepare" ? 2 : 1, plan.check);
        await page.locator(".sl input").pressSequentially("482913");
        if (step === "attempt") await pass.click();
        await page.waitForURL(AUTHORIZE);
        assert.deepEqual(problems, [], plan.check);
        await close();
      }),
    ),
  );
});

test("a security check can interrupt a provider on the way out and on the way back", async () => {
  const back = `${SIGN_IN}&returned=1`;
  const out = await visit(SIGN_IN, { check: "signIn.redirect" });
  await out.page.click("[data-provider=oauth_github]");
  await out.page.getByRole("button", { name: "Pass" }).click();
  await out.page.waitForFunction(() => document.querySelector("[aria-busy]") === null);
  const requests = await calls(out.page, "signIn.redirect");
  assert.deepEqual(
    requests.map((request) => (request as { continueSignIn?: boolean }).continueSignIn),
    [undefined, true],
  );
  await out.close();
  await Promise.all(
    [
      { check: "callback" },
      { check: "callback", newcomer: true },
      { check: "signUp.create", newcomer: true },
    ].map(async (plan) => {
      const { page, problems, close } = await visit(back, plan);
      await page.getByRole("button", { name: "Pass" }).click();
      await page.waitForURL(AUTHORIZE);
      assert.deepEqual(problems, [], JSON.stringify(plan));
      await close();
    }),
  );
});

test("a security check that fails or never ends says so and starts over", async () => {
  await Promise.all(
    [["Fail"], ["Pass", "Pass", "Pass"]].map(async (answers) => {
      const stubborn = answers.length > 1;
      const plan = { check: "signUp.attempt", newcomer: true, stubborn };
      const { page, close } = await visit(SIGN_IN, plan);
      await enter(page, "482913");
      for (const name of answers) await page.getByRole("button", { name }).click();
      await page.getByRole("alert").getByText("The security check did not pass").waitFor();
      await enter(page, "482913");
      await page.waitForURL(AUTHORIZE);
      await close();
    }),
  );
});

test("cancelling at a provider explains itself", async () => {
  const { page, close } = await visit(SIGN_IN, { returnedWith: "oauth_access_denied" });
  await page.getByRole("alert").getByText("You cancelled").waitFor();
  await close();
});

test("your lane is as long as your address", async () => {
  const { page, close } = await visit(SIGN_IN);
  const lane = () =>
    page.evaluate(() => {
      const car = document.querySelector("[data-car]")!;
      const text = [...car.querySelectorAll("text")].find(({ style }) => style.opacity === "1")!;
      const drawn = car.querySelector("path")!.getAttribute("stroke-dasharray")!;
      return { length: parseFloat(drawn), text: text.getComputedTextLength() };
    });
  const lengths: number[] = [];
  for (const address of [
    "",
    "mia@example.com",
    "mia.example+home@example.com",
    "a.much.longer.name+tag@mail.example.com",
    `${"long".repeat(20)}@example.com`,
  ]) {
    await page.fill("[name=email]", address);
    const { length, text } = await lane();
    assert.ok(length - text > 8, `${address} is ${text} long in a lane of ${length}`);
    if (address) assert.ok(length - text < 14, `${address} leaves ${length - text} empty`);
    lengths.push(length);
  }
  const [resting, ...typed] = lengths;
  assert.deepEqual(
    typed,
    typed.toSorted((a, b) => a - b),
  );
  await page.fill("[name=email]", "");
  assert.equal((await lane()).length, resting);
  await close();
});

test("the logo stands beside its name as it does in the app", async () => {
  for (const path of ["/en", SIGN_IN, "/privacy"]) {
    const { page, close } = await visit(path);
    const marks = await page.evaluate(() =>
      [...document.querySelectorAll(".wm")]
        .filter((name) => name.clientWidth)
        .map((name) => {
          const foot = document.createElement("i");
          foot.style.display = "inline-block";
          const text = document.createElement("span");
          text.append(name.lastChild!, foot);
          name.append(text);
          const mark = name.querySelector("svg")!.getBoundingClientRect();
          const size = parseFloat(getComputedStyle(name).fontSize);
          return [(mark.bottom - foot.getBoundingClientRect().bottom) / size, mark.height / size];
        }),
    );
    assert.ok(marks.length > 0, path);
    for (const [below, height] of marks) {
      assert.ok(
        Math.abs(below! - 0.5 / 13) < 0.005,
        `the logo is ${below} off its line on ${path}`,
      );
      assert.ok(Math.abs(height! - 11 / 13) < 0.01, `the logo is ${height} tall on ${path}`);
    }
    await close();
  }
});

test("a person who is already signed in goes straight on", async () => {
  const { page, close } = await visit(SIGN_IN, { signedIn: true });
  await page.waitForURL(AUTHORIZE);
  await close();
});

test("someone who comes without a request sees the account here and can sign out", async () => {
  const { page, problems, close } = await visit("/en/sign-in", { signedIn: true });
  await page.getByRole("heading", { name: "You’re in." }).waitFor();
  await page.locator("[data-view=in]").getByText("mia@example.com").waitFor();
  assert.equal(await page.getByText("Open s1code").getAttribute("href"), "s1code://open");
  await page.getByRole("button", { name: "Sign out" }).click();
  await page.getByRole("heading", { name: "Sign in" }).waitFor();
  assert.equal(page.url(), `${ORIGIN}/en/sign-in`);
  assert.deepEqual(problems, []);
  await close();
});

test("signing in without a request ends on this page", async () => {
  const { page, problems, close } = await visit("/en/sign-in");
  await enter(page, "482913");
  await page.getByRole("heading", { name: "You’re in." }).waitFor();
  await page.locator("[data-view=in]").getByText("mia@example.com").waitFor();
  assert.equal(page.url(), `${ORIGIN}/en/sign-in`);
  assert.deepEqual(problems, []);
  await close();
  const other = await visit("/zh/sign-in");
  await other.page.click("[data-provider=oauth_github]");
  await other.page.waitForFunction(() => document.querySelector("[aria-busy]") === null);
  const [request] = (await calls(other.page, "signIn.redirect")) as {
    redirectUrlComplete: string;
  }[];
  assert.equal(request!.redirectUrlComplete, `${ORIGIN}/zh/sign-in`);
  await other.close();
});

test("someone who is signed in, or comes back from a provider, never sees the form", async () => {
  await Promise.all(
    [
      { path: "/en/sign-in", known: true },
      { path: "/en/sign-in?returned=1", known: false },
    ].map(async ({ path, known }) => {
      const context = await browser.newContext({ reducedMotion: "reduce" });
      await serve(context, "");
      await context.route(CLERK.script, () => {});
      if (known) {
        await context.addCookies([
          { name: "__client_uat", value: "1798690000", url: ORIGIN, secure: true },
        ]);
      }
      const page = await context.newPage();
      await page.goto(ORIGIN + path, { waitUntil: "commit" });
      await page.getByRole("heading", { name: "Signing you in" }).waitFor();
      assert.equal(await page.locator("[data-view=start]").isVisible(), false, path);
      await context.close();
    }),
  );
});

test("sign-in never forwards to an address outside the account's own pages", async () => {
  for (const target of [
    "https://evil.example/",
    "https://prod-1.s1code.dev/",
    "javascript:alert(1)",
    "//evil.example",
  ]) {
    const { page, close } = await visit(
      `/en/sign-in?${new URLSearchParams({ redirect_url: target })}`,
      { signedIn: true },
    );
    await page.getByRole("heading", { name: "You’re in." }).waitFor();
    assert.equal(new URL(page.url()).origin, ORIGIN);
    await close();
  }
});

test("an unreachable sign-in service is reported on the page", async () => {
  const context = await browser.newContext({ reducedMotion: "reduce" });
  await serve(context, "");
  await context.route(CLERK.script, (route) => route.abort());
  const page = await context.newPage();
  await page.goto(ORIGIN + SIGN_IN);
  await page.getByRole("alert").getByText("Could not reach").waitFor();
  await context.close();
});

test("consent names the app, the account, the scopes and where it returns to", async () => {
  const { page, problems, close } = await visit(`/en/oauth-consent?${REQUEST}`, { signedIn: true });
  await page.locator("[name=consented]:enabled").first().waitFor();
  assert.equal(await page.locator("h1").innerText(), "Let <b>Desk</b> client in?");
  assert.equal(await page.locator("[data-email]").innerText(), "mia@example.com");
  assert.deepEqual(await page.locator("[data-scopes] span").allInnerTexts(), [
    "Read your email address",
    "Read your teams",
  ]);
  assert.equal(await page.locator("[data-destination]").innerText(), "127.0.0.1:51234");
  await page.click("summary");
  assert.equal(
    await page.locator("[data-redirect]").innerText(),
    "http://127.0.0.1:51234/callback",
  );
  const [cancel, allow] = await page.locator("[name=consented]").all();
  assert.equal((await cancel!.boundingBox())!.width, (await allow!.boundingBox())!.width);
  assert.deepEqual(problems, []);
  await close();
});

test("the answer carries the request, and nothing in the address can answer for the person", async () => {
  for (const [name, value] of [
    ["Allow", "true"],
    ["Cancel", "false"],
  ] as const) {
    const { page, close } = await visit(`/en/oauth-consent?${REQUEST}`, { signedIn: true });
    const posted = page.waitForRequest((request) => request.method() === "POST");
    await page.getByRole("button", { name }).click();
    const request = await posted;
    assert.equal(request.url(), "https://clerk.s1code.dev/v1/me/oauth/consent/desk");
    assert.equal(request.headers()["origin"] ?? ORIGIN, ORIGIN);
    const body = new URLSearchParams(request.postData()!);
    assert.deepEqual(body.getAll("consented"), [value]);
    assert.equal(body.has("organization_id"), false);
    assert.equal(body.get("state"), "abc");
    assert.equal(body.get("code_challenge"), "xyz");
    await close();
  }
});

test("consent sends a signed-out person to sign in and back to the same request", async () => {
  const { page, close } = await visit(`/zh/oauth-consent?${REQUEST}`);
  await page.waitForURL(/\/zh\/sign-in\?/);
  const back = new URL(new URL(page.url()).searchParams.get("redirect_url")!);
  assert.equal(back.origin + back.pathname, `${CLERK.origin}/oauth/authorize`);
  assert.equal(back.searchParams.get("client_id"), "desk");
  await close();
});

test("another account can answer the same request", async () => {
  const { page, close } = await visit(`/en/oauth-consent?${REQUEST}`, { signedIn: true });
  await page.locator("[name=consented]:enabled").first().waitFor();
  await page.click("[data-switch]");
  await page.waitForURL(/\/en\/sign-in\?/);
  assert.match(new URL(page.url()).searchParams.get("redirect_url")!, /client_id=desk/);
  await close();
});

test("a device code names the app, the account and the code before it is allowed", async () => {
  for (const [name, approved, heading] of [
    ["Allow", true, "You’re in."],
    ["Cancel", false, "Not signed in."],
  ] as const) {
    const { page, problems, close } = await visit(DEVICE, { signedIn: true });
    const button = page.getByRole("button", { name });
    await page.locator("[name=consented]:enabled").first().waitFor();
    assert.equal(await page.locator("h1:visible").innerText(), "Let s1code in?");
    assert.match(await page.locator(".why:visible").innerText(), /your device shows WDJB-MJHT/);
    assert.equal(await page.locator(".gv [data-email]").innerText(), "mia@example.com");
    assert.deepEqual(await page.locator("[data-scopes] span").allInnerTexts(), [
      "Read your email address",
    ]);
    await button.click();
    await page.getByRole("heading", { name: heading }).waitFor();
    assert.deepEqual(await calls(page, "device.submit"), [{ userCode: "WDJBMJHT", approved }]);
    assert.deepEqual(problems, []);
    await close();
  }
});

test("a device code can be typed or pasted, and a wrong one says what to do", async () => {
  const { page, close } = await visit("/en/device", { signedIn: true });
  const field = page.locator(".sl input");
  await page.waitForFunction(() => document.activeElement?.matches(".sl input"));
  for (const [typed, problem] of [
    ["abcd efgh", "No device is waiting with that code"],
    ["late-late", "That code expired"],
  ] as const) {
    await field.pressSequentially(typed);
    await page.getByRole("alert").getByText(problem).waitFor();
    assert.equal(await page.locator(".sl.bad").count(), 1);
  }
  await field.fill("wdjb-mjht");
  await page.getByRole("heading", { name: "Let s1code in?" }).waitFor();
  assert.equal(new URL(page.url()).searchParams.get("user_code"), "WDJBMJHT");
  assert.equal(await page.getByRole("alert").count(), 0);
  await close();
});

test("a device code that is spent asks for nothing", async () => {
  const spent = await visit("/en/device?user_code=GONE-GONE", { signedIn: true });
  await spent.page.getByRole("heading", { name: "This code was already used." }).waitFor();
  await spent.close();
  const late = await visit(DEVICE, { signedIn: true, decided: true });
  await late.page.getByRole("button", { name: "Allow" }).click();
  await late.page.getByRole("heading", { name: "This code was already used." }).waitFor();
  await late.close();
});

test("a device code survives signing in first and changing the account", async () => {
  const { page, close } = await visit("/zh/device?user_code=WDJB-MJHT");
  await page.waitForURL(/\/zh\/sign-in\?/);
  const back = new URL(new URL(page.url()).searchParams.get("redirect_url")!);
  assert.equal(back.pathname + back.search, "/zh/device?user_code=WDJB-MJHT");
  await close();
  const other = await visit("/en/device", { signedIn: true });
  await other.page.locator(".sl input").fill("WDJBMJHT");
  await other.page.click("[data-switch]");
  await other.page.waitForURL(/\/en\/sign-in\?/);
  assert.match(new URL(other.page.url()).searchParams.get("redirect_url")!, /user_code=WDJBMJHT/);
  await other.close();
});

test("home is one request and settles without shifting", async () => {
  const { page, requests, problems, close } = await visit(
    "/",
    {},
    { reducedMotion: "no-preference" },
  );
  await page.evaluate(() => {
    const rest = new Promise((resolve) =>
      document.addEventListener("scrollend", resolve, { once: true }),
    );
    document.querySelector("#download")!.scrollIntoView({ behavior: "instant" });
    return rest;
  });
  const shift = await shifted(page);
  assert.ok(shift < 0.01, `layout shifted by ${shift}`);
  assert.deepEqual(
    requests.filter((url) => !/favicon/.test(url)),
    [`${ORIGIN}/`],
  );
  assert.deepEqual(problems, []);
  await close();
});

test("the sign-in pages hold still while Clerk loads", async () => {
  await Promise.all(
    [
      { width: 390, height: 844 },
      { width: 1440, height: 900 },
    ].map(async (viewport) => {
      const start = await visit(SIGN_IN, {}, { viewport });
      await start.page.waitForFunction(() => "Clerk" in window);
      const own = new URLSearchParams({
        client_id: "s1code",
        redirect_uri: "http://127.0.0.1:51234/callback",
        scope: "openid profile email offline_access",
      });
      const asked = await visit(`/en/oauth-consent?${own}`, { signedIn: true }, { viewport });
      await asked.page.locator("form:not([data-pending])").waitFor();
      for (const { page, close } of [start, asked]) {
        const shift = await shifted(page);
        assert.ok(shift < 0.01, `${page.url()} shifted by ${shift} at ${viewport.width}px`);
        await close();
      }
    }),
  );
});

test("a link to a section lands on it", async () => {
  await Promise.all(
    [
      { width: 390, height: 844 },
      { width: 1440, height: 700 },
    ].map(async (viewport) => {
      const { page, close } = await visit("/en", {}, { viewport, reducedMotion: "no-preference" });
      for (const name of ["performance", "download"]) {
        const rest = page.evaluate(
          () =>
            new Promise((resolve) =>
              document.addEventListener("scrollend", resolve, { once: true }),
            ),
        );
        await page.evaluate(
          (id) => document.querySelector<HTMLElement>(`a[href="#${id}"]`)!.click(),
          name,
        );
        await rest;
        const [top, left] = await page.evaluate(
          (id) => [
            document.getElementById(id)!.getBoundingClientRect().top,
            document.documentElement.scrollHeight - innerHeight - scrollY,
          ],
          name,
        );
        assert.ok(
          Math.abs(top!) < 2 || (top! > 0 && left! < 2),
          `#${name} rests ${top}px from the top at ${viewport.width}px`,
        );
      }
      await close();
    }),
  );
});

test("the artwork stays clear of the navigation and the words", async () => {
  await Promise.all(
    [
      { width: 1920, height: 1080 },
      { width: 1440, height: 900 },
      { width: 1199, height: 700 },
      { width: 1199, height: 1300 },
      { width: 900, height: 1100 },
      { width: 390, height: 844 },
    ].map(async (viewport) => {
      const { page, close } = await visit("/en", {}, { viewport });
      const [above, left, right] = await page.evaluate(() => {
        const box = (selector: string) => document.querySelector(selector)!.getBoundingClientRect();
        const art = box(".hero .track");
        const words = box(".hero .w").left + document.querySelector(".hero .lead")!.clientWidth;
        const beside = art.top < box("h1").bottom && box("h1").top < art.bottom;
        return [
          art.top - box("header nav a:last-child").bottom,
          beside ? art.left - words : 0,
          innerWidth - art.right,
        ];
      });
      const size = `${viewport.width}x${viewport.height}`;
      assert.ok(above! >= 24, `the artwork is ${above}px below the navigation at ${size}`);
      assert.ok(left! >= 0 && right! >= 0, `the artwork leaves its column at ${size}`);
      await close();
    }),
  );
});

test("home switches scenes, copies the command and offers Windows its installer", async () => {
  const { page, close } = await visit(
    "/en",
    {},
    {
      permissions: ["clipboard-read", "clipboard-write"],
      userAgent: "Mozilla/5.0 (Windows NT 10.0; Win64; x64)",
    },
  );
  assert.match((await page.getAttribute("[data-download]", "href"))!, /windows-x64-setup\.exe$/);
  await page.click("[data-scene=machines]");
  await page.locator("[data-view=machines]").waitFor();
  assert.equal(await page.locator("[data-view=project]").isVisible(), false);
  await page.click("[data-copy]");
  assert.match(
    await page.evaluate(() => navigator.clipboard.readText()),
    /^curl -fsSL .*install\.sh/,
  );
  await close();
});

test("a short screen can still reach the whole form", async () => {
  await Promise.all(
    [SIGN_IN, `/en/oauth-consent?${REQUEST}`].map(async (path) => {
      const { page, close } = await visit(
        path,
        { signedIn: path !== SIGN_IN },
        { viewport: { width: 740, height: 360 } },
      );
      const [mark, title, foot, end] = await page.evaluate(() => {
        const box = (selector: string) => document.querySelector(selector)!.getBoundingClientRect();
        return [
          box(".top").bottom,
          box("h1").top,
          box(".foot").bottom,
          document.documentElement.scrollHeight,
        ];
      });
      assert.ok(title! >= mark! && mark! > 0, `${path} hides its title`);
      assert.ok(foot! <= end!, `${path} cuts its end`);
      await close();
    }),
  );
});

test("no page scrolls sideways on a phone", async () => {
  const viewport = { width: 360, height: 740 };
  await Promise.all(
    [
      "/en",
      "/zh",
      "/en/sign-in",
      "/zh/sign-in",
      `/en/oauth-consent?${REQUEST}`,
      "/en/device",
      DEVICE,
      "/privacy",
      "/lost",
    ].map(async (path) => {
      const { page, close } = await visit(
        path,
        { signedIn: /consent|device/.test(path) },
        { viewport },
      );
      const extra = await page.evaluate(() => document.documentElement.scrollWidth - innerWidth);
      assert.ok(extra <= 0, `${path} is ${extra}px too wide`);
      await close();
    }),
  );
});
