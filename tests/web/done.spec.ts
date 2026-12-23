import { expect, test, type Page } from "@playwright/test";

type Row = { thread_id: string; title: string; parent_thread_id?: string; archived?: boolean; created_at: number; updated_at: number; latest_user_message_at?: number; organization?: Record<string, unknown> };
type Held = { id: string; params: { thread_id: string; settled?: boolean } };

const chats = [
  { id: "thr_done_a", title: "Oldest open chat" },
  { id: "thr_done_b", title: "Middle open chat" },
  { id: "thr_done_c", title: "Newest open chat" },
];
const ids = new Set(chats.map((chat) => chat.id));

async function onlyThreeChats(page: Page) {
  const rows = new Map<string, Row>();
  const held: Held[] = [];
  let release: (() => void) | undefined;
  let send: (frame: unknown) => void = () => {};
  await page.routeWebSocket("**/s1-dev/socket?*", (route) => {
    const server = route.connectToServer();
    send = (frame) => route.send(JSON.stringify(frame));
    server.onMessage((data) => {
      const frame = JSON.parse(String(data));
      const threads: Row[] | undefined = frame.result?.threads;
      if (threads) {
        const seed = threads.find((row) => !row.archived && !row.parent_thread_id);
        if (seed) {
          const latest = threads.reduce((at, row) => Math.max(at, row.created_at, row.updated_at, row.latest_user_message_at ?? 0), 0);
          for (const [i, { id, title }] of chats.entries()) {
            const at = latest + i + 1;
            rows.set(id, { ...seed, thread_id: id, title, organization: {}, created_at: at, updated_at: at, latest_user_message_at: at });
          }
        }
        frame.result.threads = [...rows.values()];
      }
      if (frame.event?.type === "thread_upserted" && !ids.has(frame.event.thread.thread_id)) return;
      route.send(JSON.stringify(frame));
    });
    route.onMessage((data) => {
      const { id, op, params } = JSON.parse(String(data));
      if (!ids.has(params?.thread_id)) return server.send(data);
      if (op === "thread.subscribe") {
        const items = [{ item_id: `msg_${params.thread_id}`, turn_id: "turn_1", status: "completed", kind: "user_msg", text: "Hello", created_at: 1, updated_at: 1 }];
        return send({ id, ok: true, result: { mode: "snapshot", snapshot_seq: 1, items, turns: [], has_more: false } });
      }
      if (op === "thread.update") {
        held.push({ id, params });
        release?.();
        return;
      }
      send({ id, ok: true, result: {} });
    });
  });
  const next = async () => {
    while (held.length === 0) await new Promise<void>((resolve) => { release = resolve; });
    return held.shift()!;
  };
  const accept = ({ id, params }: Held) => {
    const row = rows.get(params.thread_id)!;
    send({ id, ok: true, result: { ...row, organization: { settled_override: "settled", settled_at: Date.now() } } });
  };
  const acceptOpen = ({ id, params }: Held) => {
    send({ id, ok: true, result: { ...rows.get(params.thread_id)!, organization: {} } });
  };
  const refuse = ({ id, params }: Held) => {
    send({ id, ok: false, error: { code: "settle_blocked", params: { thread_id: params.thread_id, reason: "queued_message" } } });
  };
  return { next, accept, acceptOpen, refuse };
}

test("done moves on before the daemon answers and comes back when refused", async ({ page }) => {
  const daemon = await onlyThreeChats(page);
  await page.goto("/");
  const sidebar = page.getByTestId("sidebar");
  const row = (id: string) => sidebar.getByTestId(`thread-${id}`).filter({ visible: true });
  const title = page.getByTestId("thread-title");
  const markDone = async (id: string) => {
    await row(id).hover();
    await page.getByTestId(`thread-archive-${id}`).click();
  };

  await row("thr_done_c").click();
  await expect(title).toHaveAccessibleName("Newest open chat");

  await markDone("thr_done_a");
  const other = await daemon.next();
  await expect(row("thr_done_a")).toBeHidden();
  await expect(title).toHaveAccessibleName("Newest open chat");

  await markDone("thr_done_c");
  const viewed = await daemon.next();
  await expect(row("thr_done_c")).toBeHidden();
  await expect(title).toHaveAccessibleName("Middle open chat");
  await expect(row("thr_done_b")).toHaveAttribute("aria-selected", "true");

  daemon.accept(other);
  daemon.accept(viewed);
  await expect(page.getByTestId("done-toggle-count")).toHaveText("2");
  await expect(row("thr_done_a")).toBeHidden();
  await expect(row("thr_done_c")).toBeHidden();

  await markDone("thr_done_b");
  const last = await daemon.next();
  await expect(row("thr_done_b")).toBeHidden();
  await expect(page.getByTestId("new-thread")).toBeVisible();
  daemon.refuse(last);
  await expect(row("thr_done_b")).toBeVisible();
  await expect(title).toHaveAccessibleName("Middle open chat");

  await markDone("thr_done_b");
  daemon.accept(await daemon.next());
  await expect(page.getByTestId("new-thread")).toBeVisible();
  await expect(page.getByTestId("done-toggle-count")).toHaveText("3");
});

test("marking a chat done leaves a folded workspace folded", async ({ page }) => {
  const daemon = await onlyThreeChats(page);
  await page.goto("/");
  const sidebar = page.getByTestId("sidebar");
  const row = (id: string) => sidebar.getByTestId(`thread-${id}`).filter({ visible: true });
  const title = page.getByTestId("thread-title");
  await row("thr_done_c").click();
  await expect(title).toHaveAccessibleName("Newest open chat");
  const workspace = sidebar.getByRole("button", { name: "repo", exact: true });
  await workspace.click();
  await expect(workspace).toHaveAttribute("aria-expanded", "false");
  await title.click({ button: "right" });
  await page.getByRole("menuitem", { name: "Mark as done" }).click();
  daemon.accept(await daemon.next());
  await expect(title).toHaveAccessibleName("Middle open chat");
  await expect(workspace).toHaveAttribute("aria-expanded", "false");
  await expect(page.getByTestId("done-toggle")).toHaveAttribute("aria-expanded", "false");
  await expect(row("thr_done_b")).toBeHidden();
});

test("undo puts every chat just marked done back and returns to the one that was open", async ({ page }) => {
  const daemon = await onlyThreeChats(page);
  await page.goto("/");
  const row = (id: string) => page.getByTestId("sidebar").getByTestId(`thread-${id}`).filter({ visible: true });
  const title = page.getByTestId("thread-title");
  const notice = page.getByTestId("notice");
  const markDone = async (id: string) => {
    await row(id).hover();
    await page.getByTestId(`thread-archive-${id}`).click();
    daemon.accept(await daemon.next());
  };
  await row("thr_done_c").click();
  await expect(title).toHaveAccessibleName("Newest open chat");
  await markDone("thr_done_a");
  await expect(notice).toContainText("Marked “Oldest open chat” as done");
  await markDone("thr_done_c");
  await expect(notice).toHaveCount(1);
  await expect(notice).toContainText("Marked 2 chats as done");
  await expect(title).toHaveAccessibleName("Middle open chat");
  await page.getByTestId("notice-action").click();
  await expect(notice).toHaveCount(0);
  for (let count = 0; count < 2; count++) daemon.acceptOpen(await daemon.next());
  await expect(row("thr_done_a")).toBeVisible();
  await expect(row("thr_done_c")).toHaveAttribute("aria-selected", "true");
  await expect(title).toHaveAccessibleName("Newest open chat");
});
