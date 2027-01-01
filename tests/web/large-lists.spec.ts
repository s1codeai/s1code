import { unlink, writeFile } from "node:fs/promises";
import { join } from "node:path";
import { expect, test, type Locator, type Page } from "@playwright/test";
import { activeCheckout, openSeededThread, seededThread } from "./checkout";

async function scrollToEnd(row: Locator) {
  await row.evaluate((element) => {
    for (let parent = element.parentElement; parent; parent = parent.parentElement) {
      if (parent.scrollHeight > parent.clientHeight && ["auto", "scroll"].includes(getComputedStyle(parent).overflowY)) {
        parent.scrollTop = parent.scrollHeight;
        return;
      }
    }
    throw new Error("No scrolling ancestor");
  });
}

for (const kind of ["edit_diff", "read_search"] as const) {
  test(`a long ${kind} detail renders only nearby rows and reaches the last one`, async ({ page }) => {
    const count = 600;
    const edit = kind === "edit_diff";
    const path = "src/parser.rs";
    const detail = edit
      ? {
          kind, action: "edit", path, added: count, removed: 0,
          hunks: [{ old_start: 0, old_lines: 0, new_start: 1, new_lines: count,
            lines: Array.from({ length: count }, (_, i) => `+value_${i + 1}`) }],
        }
      : {
          kind, action: "search", target: "value", matches: count,
          locations: Array.from({ length: count }, (_, i) => ({ path, line: i + 1 })),
        };
    await page.routeWebSocket("**/s1-dev/socket?*", (route) => {
      const server = route.connectToServer();
      server.onMessage((data) => {
        const frame = JSON.parse(String(data));
        if (frame.result?.mode === "snapshot" && frame.result.turns?.length) {
          const { turn_id, started_at, ended_at } = frame.result.turns[0];
          const item = { turn_id, status: "completed", created_at: started_at, updated_at: ended_at ?? started_at };
          frame.result.items = [
            { ...item, item_id: "itm_prompt", kind: "user_msg", text: "Inspect the parser" },
            { ...item, item_id: "itm_tool", ...detail },
            { ...item, item_id: "itm_answer", kind: "agent_msg", text: "Done" },
          ];
        }
        route.send(JSON.stringify(frame));
      });
    });
    await page.goto("/");
    const conversation = page.getByTestId("conversation");
    await conversation.getByTestId("worked").click();
    const step = conversation.getByTestId("step-itm_tool");
    await step.click();
    const row = (n: number) => edit
      ? conversation.getByText(`value_${n}`, { exact: true })
      : conversation.getByRole("button", { name: `${path}:${n}`, exact: true });
    await expect(row(1)).toBeInViewport();
    await expect(row(count)).toHaveCount(0);
    await scrollToEnd(row(1));
    await expect(row(count)).toBeInViewport();
    if (edit) {
      await step.click();
      await expect(conversation.getByTestId("tool-file-edit")).toHaveCount(0);
    } else {
      await row(count).click();
      await expect(page.getByTestId(`tab-file-${path}`)).toBeVisible();
    }
  });
}

async function manyChats(page: Page, group: "normal" | "done" | "pinned" | "children" = "normal") {
  let update: ((source: "agent" | "user", at?: number) => void) | undefined;
  await page.routeWebSocket("**/s1-dev/socket?*", (route) => {
    const server = route.connectToServer();
    let seq = 0;
    server.onMessage((data) => {
      const frame = JSON.parse(String(data));
      if (frame.stream === "env") {
        seq = Math.max(frame.seq, seq + 1);
        frame.seq = seq;
      }
      const seed = frame.result?.threads?.find((thread: { title: string }) => thread.title === seededThread);
      if (seed) {
        seq = frame.result.env_seq;
        const lastMessage = seed.latest_user_message_at ?? seed.created_at;
        if (group === "done") {
          frame.result.threads = frame.result.threads.filter((thread: { archived: boolean; organization?: { settled_override?: string } }) =>
            !thread.archived && thread.organization?.settled_override !== "settled");
        }
        const organization = { pinned: { pinned_at: seed.updated_at }, done: { settled_override: "settled", settled_at: seed.updated_at } };
        const chats = Array.from({ length: 200 }, (_, index) => ({
          ...seed, thread_id: `thr_extra_${index}`, title: `Extra chat ${index}`, updated_at: seed.updated_at - index - 1,
          created_at: seed.created_at - index - 1, latest_user_message_at: lastMessage - index - 1, run_started_at: lastMessage - index - 1,
          archived: false,
          organization: group === "pinned" ? { pinned_at: organization.pinned.pinned_at - index } : group === "done" ? organization.done : {},
          parent_thread_id: group === "children" ? seed.thread_id : undefined,
        }));
        frame.result.threads.push(...chats);
        const thread = chats[3];
        update = (source, at = Math.max(seed.updated_at, thread.updated_at) + 1) => {
          thread.title = source === "user" ? "New message" : "New activity";
          thread.updated_at = at;
          if (source === "user") thread.latest_user_message_at = thread.run_started_at = at;
          route.send(JSON.stringify({ stream: "env", seq: ++seq, event: { type: "thread_upserted", thread } }));
        };
      }
      route.send(JSON.stringify(frame));
    });
  });
  await page.goto("/");
  if (group === "children") {
    const parent = page.getByTestId("sidebar").getByRole("button", { name: seededThread, exact: true });
    await parent.getByTestId("row-leading").hover();
    await parent.getByTestId(/^thread-fold-/).click();
  }
  return (source: "agent" | "user", at?: number) => {
    if (!update) throw new Error("The thread snapshot has not arrived");
    update(source, at);
  };
}

test("Done opens into view at the bottom of a full sidebar and folds back to where it was", async ({ page }) => {
  await page.setViewportSize({ width: 1200, height: 360 });
  await manyChats(page, "done");
  const header = page.getByTestId("done-toggle");
  const first = page.getByTestId("thread-thr_extra_0");
  const top = async () => Math.round((await header.boundingBox())?.y ?? 0);
  await header.scrollIntoViewIfNeeded();
  const rest = await top();
  await header.click();
  await expect(first).toBeInViewport({ ratio: 1 });
  await expect.poll(() => top()).toBeLessThan(rest);
  await header.click();
  await expect(first).toHaveCount(0);
  const bottomPadding = 8;
  await expect.poll(async () => Math.abs((await top()) - rest)).toBeLessThanOrEqual(bottomPadding);
});

for (const [locale, now, minute, hour] of [["en", "now", "1m", "1h"], ["zh-CN", "刚刚", "1分", "1时"]] as const) {
  test(`sidebar time stays in place, the pin shows on hover and agent activity is ignored in ${locale}`, async ({ page }) => {
    const start = Date.now();
    await page.clock.install({ time: start });
    await page.addInitScript((lang) => localStorage.setItem("nsh:dev.s1code.app:locale", lang), locale);
    const update = await manyChats(page, "pinned");
    const row = page.getByTestId("thread-thr_extra_3");
    const pin = row.getByTestId("thread-pinned-thr_extra_3");
    const slot = row.getByTestId("row-mark");
    const time = row.getByTestId("row-label");
    await expect(row).toBeVisible();
    update("user", start);
    await expect(row).toHaveAccessibleName("New message");
    await expect(time).toHaveText(now);
    await expect(pin).toHaveCount(0);
    const position = await slot.boundingBox();
    if (!position) throw new Error("Missing mark slot");
    const checkTime = async (label: string) => {
      await expect(time).toHaveText(label);
      await expect.poll(() => slot.boundingBox()).toEqual(position);
      const gap = (await time.boundingBox())!.x - position.x - position.width;
      expect(gap).toBeGreaterThanOrEqual(4);
      expect(gap).toBeLessThanOrEqual(14);
    };
    await checkTime(now);
    await page.clock.fastForward(65_000);
    await checkTime(minute);
    update("agent", start + 65_000);
    await expect(row).toHaveAccessibleName("New activity");
    await checkTime(minute);
    await page.clock.fastForward(3_600_000);
    await checkTime(hour);
    update("user", start + 3_665_000);
    await expect(row).toHaveAccessibleName("New message");
    await checkTime(now);
    await row.hover();
    await expect(pin).toBeVisible();
    await expect.poll(() => slot.boundingBox()).toEqual(position);
    const button = (await pin.boundingBox())!;
    const archive = (await page.getByTestId("thread-archive-thr_extra_3").boundingBox())!;
    expect([button.y, button.width, button.height]).toEqual([archive.y, archive.width, archive.height]);
    expect(button.x + button.width).toBeLessThanOrEqual(archive.x);
    await page.getByTestId("nav-search").hover();
    await expect(pin).toHaveCount(0);
  });
}

test("an open chat search keeps its query and reflects a single live rename", async ({ page }) => {
  const update = await manyChats(page);
  await expect(page.getByTestId("thread-thr_extra_3")).toBeVisible();
  await page.keyboard.press("ControlOrMeta+k");
  const query = page.getByTestId("search-command").locator("input");
  const dialog = page.getByTestId("search-dialog");
  await query.fill("Extra chat 3");
  const old = dialog.getByText("Extra chat 3", { exact: true });
  await expect(old).toBeVisible();
  update("agent");
  await expect(old).toHaveCount(0);
  await expect(query).toHaveValue("Extra chat 3");
  await query.fill("New activity");
  await expect(dialog.getByText("New activity", { exact: true })).toBeVisible();
  await query.fill("Extra chat 199");
  await expect(dialog.getByText("Extra chat 199", { exact: true })).toBeVisible();
});

test("a live update keeps a sidebar rename focused and applies the new order after cancellation", async ({ page }) => {
  const update = await manyChats(page);
  await page.getByTestId(/^workspace-more-(?!menu-)/).click();
  await expect(page.getByTestId("thread-thr_extra_8")).toBeInViewport();
  const row = page.getByTestId("thread-thr_extra_1");
  const other = page.getByTestId("thread-thr_extra_3");
  const first = page.getByTestId("sidebar").getByTestId(/^thread-thr_extra_/).first();
  await expect(first).toHaveAccessibleName("Extra chat 0");
  update("agent");
  await expect(other).toHaveAccessibleName("New activity");
  await expect(first).toHaveAccessibleName("Extra chat 0");
  await row.click({ button: "right" });
  await page.getByTestId("thread-menu-rename").click();
  const input = row.getByRole("textbox");
  await input.fill("Uncommitted draft");
  await expect(input).toBeFocused();
  update("user");
  await expect(other).toHaveAccessibleName("New message");
  await expect(first).toHaveAccessibleName("Extra chat 0");
  await expect(input).toHaveValue("Uncommitted draft");
  await expect(input).toBeFocused();
  await input.press("Escape");
  await expect(row).toHaveAccessibleName("Extra chat 1");
  await expect(first).toHaveAccessibleName("New message");
});

for (const group of ["pinned", "children"] as const) {
  test(`long ${group} lists recycle rows without transferring their menus`, async ({ page }) => {
    await manyChats(page, group);
    const first = page.getByTestId("thread-thr_extra_0");
    const last = page.getByTestId("thread-thr_extra_199");
    await expect(first).toBeInViewport();
    await expect(last).toHaveCount(0);
    await scrollToEnd(first);
    await expect(last).toBeInViewport();
    await expect(first).not.toBeInViewport();
    await expect(page.getByTestId("thread-thr_extra_100")).toHaveCount(0);
    await last.click({ button: "right" });
    await page.getByTestId("thread-menu-rename").click();
    await expect(last.getByRole("textbox")).toHaveValue("Extra chat 199");
  });
}

test("a long Done list shows its count while folded, sits last and reaches its last chat", async ({ page }) => {
  await manyChats(page, "done");
  const id = (key: string) => page.getByTestId(key);
  const toggle = id("done-toggle");
  await expect(id("done-toggle-count")).toHaveText("200");
  await expect(id("thread-thr_extra_0")).toHaveCount(0);
  const scroll = (await id("sidebar-scroll").boundingBox())!;
  const folded = (await toggle.boundingBox())!;
  expect(folded.y).toBeGreaterThan((await id("workspaces-toggle").boundingBox())!.y);
  expect(folded.y + folded.height).toBeLessThanOrEqual(scroll.y + scroll.height);
  await toggle.click();
  await expect(id("done-toggle-count")).toHaveCount(0);
  const last = id("thread-thr_extra_199");
  await expect(last).toHaveCount(0);
  await scrollToEnd(toggle);
  await expect(last).toBeInViewport();
  await expect(id("thread-thr_extra_100")).toHaveCount(0);
  await last.hover();
  await id("thread-archive-thr_extra_199").hover();
  await expect(page.getByText("Put back", { exact: true })).toBeVisible();
  await last.click({ button: "right" });
  await id("thread-menu-delete").click();
  await expect(id("confirm-target")).toHaveText("Extra chat 199");
  await id("confirm-cancel").click();
  await expect(id("confirm-dialog")).toBeHidden();
});

test("folding a scrolled Done list slides everything to its folded place without a jump", async ({ page }) => {
  await page.emulateMedia({ reducedMotion: "no-preference" });
  await manyChats(page, "done");
  const id = (key: string) => page.getByTestId(key);
  const toggle = id("done-toggle");
  const workspaces = id("workspaces-toggle");
  const first = id("thread-thr_extra_0");
  await expect(id("done-toggle-count")).toHaveText("200");
  const top = async (row: Locator) => (await row.boundingBox())!.y;
  const folded = await top(toggle);
  const start = await top(workspaces);
  await toggle.click();
  await expect(id("done-toggle-count")).toHaveCount(0);
  await expect.poll(async () => (await top(first)) - (await top(toggle))).toBeGreaterThan(0);
  await expect.poll(() => page.evaluate(() => document.getAnimations().filter((motion) => motion.playState === "running").length)).toBe(0);
  const opened = await top(toggle);
  expect(opened).toBeLessThan(folded - 100);
  const scrolled = opened - (await id("sidebar-scroll").boundingBox())!.y - 60;
  await toggle.evaluate((element, distance) => {
    let list = element.parentElement;
    while (list && !["auto", "scroll"].includes(getComputedStyle(list).overflowY)) list = list.parentElement;
    if (!list) throw new Error("No scrolling ancestor");
    list.scrollTop = distance;
    return new Promise((resolve) => requestAnimationFrame(() => requestAnimationFrame(resolve)));
  }, scrolled);
  await expect.poll(() => top(toggle)).toBeCloseTo(opened - scrolled, 0);

  const frames = await page.evaluateHandle(() => {
    const at = (key: string) => document.querySelector(`[data-testid="${key}"]`)!.getBoundingClientRect().top;
    const seen: { done: number; workspaces: number }[] = [];
    const slid = new Set<string>();
    document.addEventListener("transitionrun", (event) => {
      const key = (event.target as HTMLElement).dataset.testid;
      if (event.propertyName === "transform" && key) slid.add(key);
    });
    const sample = () => {
      seen.push({ done: at("done-toggle"), workspaces: at("workspaces-toggle") });
      requestAnimationFrame(sample);
    };
    sample();
    return { seen, slid };
  });
  await toggle.click();
  await expect(first).toHaveCount(0);
  await expect.poll(() => top(toggle)).toBeCloseTo(folded, 0);
  await expect.poll(() => top(workspaces)).toBeCloseTo(start, 0);
  const { seen, slid } = await frames.evaluate(({ seen, slid }) => ({ seen, slid: [...slid] }));
  expect(slid).toContain("done-section");
  for (const key of ["done", "workspaces"] as const) {
    const back = seen.findIndex((frame, index) => index > 0 && frame[key] < seen[index - 1]![key] - 0.5);
    expect(back, `${key} moves back up at ${JSON.stringify(seen.slice(Math.max(0, back - 1), back + 1))}`).toBe(-1);
  }
});

test("pressing Done again while it folds turns it back and keeps its rows", async ({ page }) => {
  await page.emulateMedia({ reducedMotion: "no-preference" });
  await manyChats(page, "done");
  const toggle = page.getByTestId("done-toggle");
  const first = page.getByTestId("thread-thr_extra_0");
  const idle = () => expect.poll(() => page.evaluate(() => document.getAnimations().filter((motion) => motion.playState === "running").length)).toBe(0);
  await toggle.click();
  await expect(first).toBeInViewport();
  await idle();
  const opened = (await toggle.boundingBox())!.y;
  await first.evaluate((element) => { element.dataset.kept = "yes"; });
  await toggle.evaluate((element) => { element.click(); element.click(); });
  await expect(toggle).toHaveAttribute("aria-expanded", "true");
  await idle();
  await expect.poll(async () => (await toggle.boundingBox())?.y).toBeCloseTo(opened, 0);
  await expect(first).toHaveAttribute("data-kept", "yes");
  await first.hover();
  await expect(page.getByTestId("thread-archive-thr_extra_0")).toBeVisible();
});

test("expanding many chats mounts nearby rows and keeps the last chat's menu attached to it", async ({ page }) => {
  await page.emulateMedia({ reducedMotion: "no-preference" });
  await manyChats(page);
  const more = page.getByTestId(/^workspace-more-(?!menu-)/);
  await more.click();
  await expect(more).toHaveAccessibleName(/^Show all \(\d+\)$/);
  await expect(page.getByTestId(/^workspace-less-/)).toBeVisible();
  await more.click();
  await expect(page.getByTestId(/^workspace-less-/)).toHaveCount(0);
  const first = page.getByTestId("thread-thr_extra_8");
  const last = page.getByTestId("thread-thr_extra_199");
  await expect(first).toBeInViewport();
  await expect(last).toHaveCount(0);
  await scrollToEnd(first);
  await expect(last).toBeInViewport();
  await expect(first).toBeHidden();
  await last.click({ button: "right" });
  await page.getByTestId("thread-menu-rename").click();
  await expect(last.getByRole("textbox")).toHaveValue("Extra chat 199");
  await page.keyboard.press("Escape");
  await expect(last.getByRole("textbox")).toHaveCount(0);
  await more.click();
  await expect(last).toBeHidden();
  await expect(page.getByTestId("sidebar").getByRole("button", { name: seededThread })).toBeInViewport();
});

test("the first press after scrolling opens a newly visible chat", async ({ page }) => {
  await page.addInitScript(() => localStorage.setItem("nsh:dev.s1code.app:sidebar.view", JSON.stringify({ grouping: "none" })));
  await manyChats(page);
  const first = page.getByTestId("thread-thr_extra_0");
  const last = page.getByTestId("thread-thr_extra_199");
  await expect(first).toBeInViewport();
  await expect(last).toHaveCount(0);
  await first.hover();
  await page.mouse.wheel(0, 10000);
  await expect(last).toBeInViewport();
  await last.click();
  await expect(page.getByTestId("thread-title")).toHaveText("Extra chat 199");
});

test("a recycled file row opens the right file and adds its path to the draft", async ({ page }) => {
  await page.routeWebSocket("**/s1-dev/socket?*", (route) => {
    const server = route.connectToServer();
    server.onMessage((data) => {
      const frame = JSON.parse(String(data));
      const directory = frame.result?.etag ? frame.result.body : frame.result;
      if (directory?.dir === "src" && directory.entries) {
        const extra = Array.from({ length: 300 }, (_, index) => ({
          path: `src/extra-${index}.rs`, name: `extra-${index}.rs`, kind: "file",
        }));
        directory.entries.unshift(...extra);
      }
      route.send(JSON.stringify(frame));
    });
  });
  await page.goto("/");
  await expect(page.getByTestId("agent-menu")).toBeVisible();
  await page.keyboard.press("ControlOrMeta+Shift+f");
  await page.getByTestId("file-dir-src").click();
  const first = page.getByTestId("file-tree-src/extra-0.rs");
  const parser = page.getByTestId("file-tree-src/parser.rs");
  await expect(first).toBeInViewport();
  await expect(parser).toHaveCount(0);
  await scrollToEnd(first);
  await expect(parser).toBeInViewport();
  await expect(first).toBeHidden();
  await parser.click({ button: "right" });
  await page.getByTestId("file-add-to-chat").click();
  await expect(page.getByTestId("composer-input")).toContainText("parser.rs");
  await parser.click();
  await expect(page.getByTestId("tab-file-src/parser.rs")).toBeVisible();
  await expect(page.getByTestId("file-text")).toBeVisible();
  await page.getByTestId("files-collapse").click();
  await expect(page.getByTestId("file-dir-src")).toBeInViewport();
  await expect(parser).toBeHidden();
});

for (const panel of ["changes", "history"] as const) {
  test(`the ${panel} file list requests only statistics and keeps the final file actionable`, async ({ page, baseURL }) => {
    const path = `large-${panel}-fixture.txt`;
    const id = (key: string) => page.getByTestId(key);
    let expanded = false;
    await page.routeWebSocket("**/s1-dev/socket?*", (route) => {
      const server = route.connectToServer();
      route.onMessage((data) => {
        const request = JSON.parse(String(data));
        if (expanded && request.op === "git.diff" && request.params.stat_only) {
          const files = Array.from({ length: 300 }, (_, index) => ({
            path: index === 299 ? path : `aux-${index}.txt`, status: "modified", additions: 2, deletions: 1,
          }));
          route.send(JSON.stringify({ id: request.id, ok: true, result: { files, patch: "" } }));
          return;
        }
        server.send(data);
      });
    });
    await openSeededThread(page);
    const fixture = join(await activeCheckout(page, baseURL ?? ""), path);
    await writeFile(fixture, "A change for the last row.\n", { flag: "wx" });
    try {
      await page.reload();
      await id("toggle-workbench").click();
      await id(`launch-${panel}`).click();
      const commit = panel === "changes";
      if (commit) await id("changes-git-action-menu").click();
      expanded = true;
      await (commit ? id("changes-git-action-commit-only") : page.getByTestId(/^history-commit-/).first()).click();
      const prefix = commit ? "git-include-" : "history-file-";
      const first = id(prefix + "aux-0.txt");
      const last = id(prefix + path);
      await expect(first).toBeInViewport();
      await expect(last).toHaveCount(0);
      await scrollToEnd(first);
      await expect(last).toBeInViewport();
      await expect(first).not.toBeInViewport();
      await expect(id(prefix + "aux-150.txt")).toHaveCount(0);
      await last.click();
      if (commit) {
        const dialog = id("git-commit-dialog");
        await expect(dialog).toContainText("299 of 300 files");
        await expect(dialog).toContainText("+598");
        await expect(last).toHaveAttribute("aria-checked", "false");
        await id("git-include-all").click();
        await expect(last).toHaveAttribute("aria-checked", "true");
        await expect(dialog).toContainText("+600");
        await id("dialog-close").click();
        await expect(dialog).toBeHidden();
      } else {
        await expect(id("diff-panel")).toBeVisible();
      }
    } finally {
      await unlink(fixture);
    }
  });
}

test("deep workspace menus and settings keep the right project after scrolling", async ({ page }) => {
  await page.routeWebSocket("**/s1-dev/socket?*", (route) => {
    const server = route.connectToServer();
    server.onMessage((data) => {
      const frame = JSON.parse(String(data));
      const seed = frame.result?.projects?.find((project: { name: string }) => project.name === "repo");
      if (seed) {
        for (let index = 0; index < 120; index++) {
          const name = `Workspace ${index}`;
          frame.result.projects.push({
            ...seed, project_id: `prj_extra_${String(index).padStart(3, "0")}`, name, repository_identity: undefined,
            workspace_root: `${seed.workspace_root}/${name}`,
          });
        }
      }
      route.send(JSON.stringify(frame));
    });
  });
  await page.goto("/");
  const id = (name: string) => page.getByTestId(name);
  const sidebar = id("sidebar");
  const first = sidebar.getByTestId("workspace-prj_extra_000");
  const last = sidebar.getByTestId("workspace-prj_extra_119");
  await expect(first).toBeInViewport();
  await expect(last).toHaveCount(0);
  await scrollToEnd(first);
  await expect(last).toBeInViewport();
  await expect(sidebar.getByTestId("workspace-prj_extra_060")).toHaveCount(0);
  await last.click({ button: "right" });
  await id("workspace-menu-rename").click();
  await expect(id("workspace-rename-prj_extra_119").getByRole("textbox")).toHaveValue("Workspace 119");
  await page.keyboard.press("Escape");
  await expect(id("workspace-rename-prj_extra_119")).toHaveCount(0);
  await id("nav-settings").click();
  await id("settings-nav-projects").click();
  const settings = id("settings-page-projects");
  await expect(settings.getByTestId("workspace-prj_extra_000")).toBeInViewport();
  await expect(settings.getByTestId("workspace-prj_extra_119")).toHaveCount(0);
  await id("settings-search").getByRole("textbox").fill("Workspace 119");
  await id("settings-results").getByText("Workspace 119", { exact: true }).first().click();
  await expect(id("settings-page-project").getByText("Workspace 119", { exact: true })).toBeInViewport();
  await expect(id("project-remove")).toBeVisible();
});

test("review restores a deep list and opens the recycled row's own issue", async ({ page }) => {
  const host = "github.com";
  const repository = { project_id: "repo", project_name: "repo", host, name: "example/repo" };
  const issues = Array.from({ length: 150 }, (_, index) => {
    const number = index + 1;
    const stamp = new Date(Date.UTC(2026, 0, 1, 0, 0, 150 - index)).toISOString();
    const summary = { display_key: `#${number}`, title: `Review issue ${number}`, state: { category: "open", name: "Open" },
      author: "reporter", assignees: [], labels: [], updated_at: stamp, comment_count: 1 };
    return { repository, item: { kind: "issue", value: { number, key: { tracker: "github", host, scope: repository.name, key: String(number) },
      url: `https://github.com/${repository.name}/issues/${number}`, summary, created_at: stamp } } };
  });
  await page.routeWebSocket("**/s1-dev/socket?*", (route) => {
    const server = route.connectToServer();
    route.onMessage((data) => {
      const { id, op, params } = JSON.parse(String(data));
      const send = (result: unknown) => route.send(JSON.stringify({ id, ok: true, result }));
      if (op === "sourceControl.list") {
        send({ project_count: 1, repositories: [repository], entries: params.filters.kind === "issues" ? issues : [], failures: [], next_cursors: {} });
      } else if (op === "sourceControl.issue.get") {
        const issue = issues[params.number - 1]!.item.value;
        send({ ...issue.summary, body: `Details for issue ${issue.number}`, created_at: issue.created_at, states: [issue.summary.state],
          can_set_state: false, comments: [], comments_truncated: false, linked_pull_requests: [] });
      } else if (op === "sourceControl.issue.timeline") {
        send({ events: [], reactions: [], viewer: "viewer", can_edit: false, can_label: false, can_assign: false, can_comment: false });
      } else server.send(data);
    });
  });
  await page.goto("/");
  const id = (name: string) => page.getByTestId(name);
  await id("nav-review").click();
  await id("review-issues").click();
  const row = (n: number) => id("forge-scroll").getByRole("button", { name: `Review issue ${n}`, exact: true });
  await expect(row(1)).toBeInViewport();
  await expect(row(150)).toHaveCount(0);
  await scrollToEnd(row(1));
  await expect(row(150)).toBeInViewport();
  await expect(row(75)).toHaveCount(0);
  await id("review-pull-requests").click();
  await expect(id("forge-page-pullRequests")).toBeVisible();
  await id("review-issues").click();
  await expect(row(150)).toBeInViewport();
  await row(150).click();
  await expect(id("forge-detail")).toContainText("Details for issue 150");
});

for (const layout of ["split", "stacked"]) {
  test(`a long ${layout} diff renders the last change and returns to the first`, async ({ page }) => {
    const path = "long.txt";
    const count = 1600;
    const lines = Array.from({ length: count }, (_, i) => `+addition ${i + 1}\n`).join("");
    const patch = `diff --git a/${path} b/${path}\n--- a/${path}\n+++ b/${path}\n@@ -0,0 +1,${count} @@\n${lines}`;
    await page.routeWebSocket("**/s1-dev/socket?*", route => {
      const server = route.connectToServer();
      server.onMessage(data => {
        const frame = JSON.parse(String(data));
        if (frame.result?.env_seq != null) frame.result.settings.diff = { ...frame.result.settings.diff, layout, files_collapsed: false };
        route.send(JSON.stringify(frame));
      });
      route.onMessage(data => {
        const { id, op } = JSON.parse(String(data));
        if (op !== "git.diff") return server.send(data);
        const files = [{ path, status: "modified", additions: count, deletions: 0 }];
        route.send(JSON.stringify({ id, ok: true, result: { files, patch } }));
      });
    });
    await openSeededThread(page);
    await page.getByTestId("toggle-workbench").click();
    await page.getByTestId("launch-changes").click();
    await page.getByTestId("maximize-workbench").click();
    await page.getByTestId("diff-options-trigger").click();
    await expect(page.getByTestId(`diff-layout-${layout}`)).toHaveAttribute("aria-checked", "true");
    await page.keyboard.press("Escape");
    const diff = page.getByTestId("workbench-diff");
    const line = (n: number) => diff.getByText(`addition ${n}`, { exact: true });
    const toggle = page.getByTestId(`diff-file-toggle-${path}`).filter({ visible: true });
    await expect(toggle).toHaveAccessibleName("Expand file");
    await toggle.click();
    await expect(line(1)).toBeInViewport();
    await expect(line(800)).toHaveCount(0);
    await scrollToEnd(line(1));
    await expect(line(count)).toBeInViewport();
    await expect(line(800)).toHaveCount(0);
    await expect(line(count - 2)).toBeInViewport();
    const copied = await line(count - 2).or(line(count)).evaluateAll(([start, end]) => {
      const selection = window.getSelection();
      if (!selection || !start || !end) throw new Error("Missing diff selection");
      selection.setBaseAndExtent(start, 0, end, end.childNodes.length);
      const data = new DataTransfer();
      start.dispatchEvent(new ClipboardEvent("copy", { bubbles: true, cancelable: true, clipboardData: data }));
      selection.removeAllRanges();
      return data.getData("text/plain");
    });
    expect(copied).toBe([count - 2, count - 1, count].map(n => `addition ${n}`).join("\n"));
    await diff.hover();
    await page.mouse.wheel(0, -1000000);
    await expect(line(1)).toBeInViewport();
  });
}

const longMarkdown = Array.from({ length: 320 }, (_, i) =>
  `## Section ${i}\n\nSome **strong text** and an inline \`sample()\` followed by a list.\n\n- One\n- Two\n`,
).join("\n");

test("scrolling a large file preserves the selected range without sending the document on each frame", async ({ page }) => {
  const path = "large.rs";
  const text = Array.from({ length: 9000 }, (_, i) => `const ITEM_${i}: u32 = ${i};`).join("\n");
  await page.routeWebSocket("**/s1-dev/socket?*", route => {
    const server = route.connectToServer();
    route.onMessage(data => {
      const { id, op, params } = JSON.parse(String(data));
      const send = (result: object) => route.send(JSON.stringify({ id, ok: true, result }));
      if (op === "workspace.entries") return send({ root: "/repo", dir: "", entries: [{ name: path, path, kind: "file" }] });
      if (op === "workspace.file.read" && params.path === path) return send({ path, text, size_bytes: text.length });
      server.send(data);
    });
  });
  await page.goto("/");
  await expect(page.getByTestId("agent-menu")).toBeVisible();
  await page.keyboard.press("ControlOrMeta+Shift+f");
  await page.getByTestId(`file-tree-${path}`).click();
  const editor = page.getByTestId("file-text");
  await expect(editor).toContainText("ITEM_0");
  await editor.click({ position: { x: 130, y: 18 } });
  await page.keyboard.press("ControlOrMeta+a");
  const menu = page.getByTestId("file-more-trigger");
  await expect(menu).toHaveAccessibleDescription(/Lines 1–9,?000 selected/);
  await editor.hover();
  await page.mouse.wheel(0, -1000000);
  await expect(editor).toContainText("ITEM_0");
  const repeated = await editor.evaluate(async (root, text) => {
    const viewport = [root, ...root.querySelectorAll<HTMLElement>("*")].find(node =>
      node.scrollHeight > node.clientHeight && ["auto", "scroll"].includes(getComputedStyle(node).overflowY));
    if (!viewport) throw new Error("Missing file viewport");
    const parse = JSON.parse;
    let copies = 0;
    JSON.parse = (source, reviver) => {
      const value = parse(source, reviver);
      if (source.length >= text.length && Array.isArray(value) && value.some(op => op?.[2]?.value?.[3] === text)) copies++;
      return value;
    };
    try {
      const reached = new Promise<void>(done => {
        const changes = new MutationObserver(() => {
          if (root.textContent?.includes("ITEM_8999")) {
            changes.disconnect();
            done();
          }
        });
        changes.observe(root, { subtree: true, childList: true, characterData: true });
      });
      viewport.scrollTop = viewport.scrollHeight;
      await reached;
      return copies;
    } finally {
      JSON.parse = parse;
    }
  }, text);
  expect(repeated).toBe(0);
  await expect(menu).toHaveAccessibleDescription(/Lines 1–9,?000 selected/);
  await page.keyboard.press("ArrowLeft");
  await expect(menu).toHaveAccessibleDescription("");
});

test("a long Markdown file mounts nearby sections and still exposes its source", async ({ page }) => {
  const path = "long.md";
  const document = "```ts\nconst answer = 42;\n```\n\n" + longMarkdown;
  let reads = 0;
  await page.routeWebSocket("**/s1-dev/socket?*", route => {
    const server = route.connectToServer();
    route.onMessage(data => {
      const { id, op, params } = JSON.parse(String(data));
      const send = (result: object) => route.send(JSON.stringify({ id, ok: true, result }));
      if (op === "workspace.entries") return send({ root: "/repo", dir: "", entries: [{ name: path, path, kind: "file" }] });
      if (op === "workspace.file.read" && params.path === path) {
        reads++;
        return send({ path, text: document, size_bytes: document.length });
      }
      server.send(data);
    });
  });
  await openSeededThread(page);
  await page.keyboard.press("ControlOrMeta+Shift+f");
  await page.getByTestId("file-tree-long.md").click();
  const preview = page.getByTestId("file-markdown");
  const section = (n: number) => preview.getByText(`Section ${n}`, { exact: true });
  await expect(section(0)).toBeInViewport();
  await expect(section(319)).toHaveCount(0);
  const code = preview.getByTestId("code-block");
  const numbers = page.getByTestId("code-block-numbers");
  await code.hover();
  await code.getByTestId("code-block-options").click();
  await expect(numbers).toBeChecked();
  await numbers.click();
  await expect(numbers).not.toBeChecked();
  await page.keyboard.press("Escape");
  await expect(numbers).toBeHidden();
  await scrollToEnd(section(0));
  await expect(section(319)).toBeInViewport();
  await expect(section(0)).not.toBeInViewport();
  await expect(section(160)).toHaveCount(0);
  await expect(code).toHaveCount(0);
  const panel = page.getByTestId("workbench-pane");
  const original = await preview.elementHandle();
  const initialReads = reads;
  await page.setViewportSize({ width: 920, height: 670 });
  await expect(panel).toHaveCSS("width", "320px");
  await expect(page.getByTestId("files-tree")).toBeHidden();
  await expect.poll(() => preview.evaluate((view, before) => view === before, original)).toBe(true);
  await expect.poll(async () => (await preview.boundingBox())?.width).toBeGreaterThan(290);
  await expect(section(0)).not.toBeInViewport();
  await page.setViewportSize({ width: 1200, height: 800 });
  await expect(panel).toHaveCSS("width", "540px");
  await expect.poll(() => preview.evaluate((view, before) => view === before, original)).toBe(true);
  await expect(section(0)).not.toBeInViewport();
  expect(reads).toBe(initialReads);
  await preview.hover();
  await page.mouse.wheel(0, -1000000);
  await expect(section(0)).toBeInViewport();
  await code.hover();
  await code.getByTestId("code-block-options").click();
  await expect(numbers).not.toBeChecked();
  await page.keyboard.press("Escape");
  await expect(numbers).toBeHidden();
  await page.getByTestId("file-markdown-toggle").click();
  await expect(page.getByTestId("file-text")).toContainText("Section 0");
  await page.getByTestId("file-markdown-toggle").click();
  await expect(section(0)).toBeInViewport();
});

test("a large answer opens at the last section and scrolls back to the prompt", async ({ page }) => {
  await page.routeWebSocket("**/s1-dev/socket?*", route => {
    const server = route.connectToServer();
    server.onMessage(data => {
      const frame = JSON.parse(String(data));
      if (frame.result?.mode === "snapshot" && frame.result.turns?.length) {
        const { turn_id, started_at, ended_at } = frame.result.turns[0];
        const item = { turn_id, status: "completed", created_at: started_at, updated_at: ended_at ?? started_at };
        frame.result.items = [
          { ...item, item_id: "itm_start", kind: "user_msg", text: "Read every section" },
          { ...item, item_id: "itm_long", kind: "agent_msg", text: longMarkdown },
        ];
      }
      route.send(JSON.stringify(frame));
    });
  });
  await page.goto("/");
  const chat = page.getByTestId("conversation");
  const section = (n: number) => chat.getByText(`Section ${n}`, { exact: true });
  await expect(section(319)).toBeInViewport();
  await expect(section(160)).toHaveCount(0);
  await chat.hover();
  await page.mouse.wheel(0, -100000);
  await expect(chat.getByTestId("bubble-itm_start")).toBeInViewport();
  await expect(section(0)).toBeInViewport();
  await expect(section(160)).toHaveCount(0);
  await page.getByTestId("scroll-bottom").click();
  await expect(section(319)).toBeInViewport();
});

async function longModelList(page: Page) {
  await page.routeWebSocket("**/s1-dev/socket?*", route => {
    const server = route.connectToServer();
    server.onMessage(data => {
      const frame = JSON.parse(String(data));
      const agents = frame.result?.agents ?? frame.event?.agents;
      const fake = agents?.find((agent: { agent_id: string }) => agent.agent_id === "fake");
      if (fake) {
        const extra = Array.from({ length: 200 }, (_, index) => ({
          model_id: `catalog-${index}`, name: `Catalog choice ${index}`,
        }));
        fake.models.push(...extra);
      }
      route.send(JSON.stringify(frame));
    });
  });
  await openSeededThread(page);
}

test("keyboard navigation reaches unmounted model search results in both directions", async ({ page }) => {
  await longModelList(page);
  const id = (key: string) => page.getByTestId(key);
  await id("nav-new").click();
  await id("new-agent-menu").click();
  await id("picker-open-search").click();
  const search = id("picker-search").locator("input");
  await search.fill("Catalog choice");
  const first = id("model-catalog-0");
  const last = id("model-catalog-199");
  await expect(first).toBeInViewport();
  await expect(last).toHaveCount(0);
  await search.press("ArrowUp");
  await expect(last).toBeInViewport();
  await expect(last).toBeFocused();
  await expect(id("model-catalog-100")).toHaveCount(0);
  await page.keyboard.press("Home");
  await expect(first).toBeInViewport();
  await expect(first).toBeFocused();
  await page.keyboard.press("ArrowUp");
  await expect(search).toBeFocused();
  await search.fill("Catalog choice 199");
  await expect(last).toBeInViewport();
  await expect(first).toHaveCount(0);
});

test("agent settings reveal a deep model and filter without mounting the whole catalog", async ({ page }) => {
  await longModelList(page);
  const id = (key: string) => page.getByTestId(key);
  await id("nav-settings").click();
  await id("settings-search").getByRole("textbox").fill("Catalog choice 199");
  await id("settings-results").getByText("Catalog choice 199", { exact: true }).click();
  await expect(id("model-fake-catalog-199")).toBeInViewport();
  await expect(id("model-fake-catalog-100")).toHaveCount(0);
  await id("models-fake-search").locator("input").fill("Catalog choice 1");
  await id("model-fake-catalog-1").scrollIntoViewIfNeeded();
  await expect(id("model-fake-catalog-1")).toBeInViewport();
  await expect(id("model-fake-catalog-0")).toHaveCount(0);
});

test("worktree settings render the viewport and retain the branch for a recycled path", async ({ page }) => {
  const worktrees = Array.from({ length: 250 }, (_, index) => ({
    path: `/worktrees/${index}`, branch: `topic-${index}`, project_id: "prj_many", project_name: "Test repository",
    threads: [], orphan: true,
  }));
  await page.routeWebSocket("**/s1-dev/socket?*", route => {
    const server = route.connectToServer();
    route.onMessage(data => {
      const { op, id } = JSON.parse(String(data));
      if (op === "worktree.list") return route.send(JSON.stringify({ id, ok: true, result: { worktrees } }));
      server.send(data);
    });
  });
  await openSeededThread(page);
  await page.getByTestId("nav-settings").click();
  await page.getByTestId("settings-nav-worktrees").click();
  await page.getByTestId("worktree-list-open").click();
  await page.getByTestId("worktree-bulk-prj_many").scrollIntoViewIfNeeded();
  const row = (n: number) => page.getByTestId(`managed-worktree-/worktrees/${n}`);
  await expect(row(0)).toBeAttached();
  await expect(row(249)).toHaveCount(0);
  await page.getByTestId("settings-managed-worktrees").evaluate(el => el.scrollIntoView({ block: "end" }));
  await expect(row(249)).toBeInViewport();
  await expect(row(249)).toContainText("topic-249");
  await expect(row(125)).toHaveCount(0);
  await expect(row(249).getByTestId("remove-worktree-/worktrees/249")).toBeVisible();
});
