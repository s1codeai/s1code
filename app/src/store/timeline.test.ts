import { expect, test } from "nsh/test";
import { computed } from "nsh";
import { changesLayout, itemIndex, timelineItems } from "./timeline";
import type { ItemKind, ItemLayout, ItemView, TimelineUpdate, TurnView } from "./types";

function row(itemId: string, kind: ItemKind): ItemLayout {
  return { itemId, turnId: "turn", kind, status: "completed", text: "", images: [], attachments: [], createdAt: 0, target: "", path: "", tool: "", webSearch: false, wake: false, wokenBy: [], substantial: false, omitsSteps: false };
}

test("presentation updates leave the timeline intact while structural changes invalidate it", () => {
  const reply = row("message", "agentMsg");
  const command = row("command", "execCommand");
  const read = row("read", "readSearch");
  const edit = row("edit", "editDiff");
  const tool = row("tool", "generic");
  expect(changesLayout(reply, { ...reply, text: "Longer reply" })).toBe(false);
  expect(changesLayout(reply, { ...reply, phase: "commentary" })).toBe(true);
  expect(changesLayout(reply, { ...reply, substantial: true })).toBe(true);
  expect(changesLayout(reply, { ...reply, omitsSteps: true })).toBe(true);
  expect(changesLayout(command, { ...command, target: "cargo test" })).toBe(false);
  expect(changesLayout(read, { ...read, viewedImage: "screenshot.png" })).toBe(true);
  expect(changesLayout(edit, { ...edit, newPath: "dir/after.ts" })).toBe(true);
  expect(changesLayout(command, { ...command, exitCode: 1 })).toBe(true);
  expect(changesLayout(tool, { ...tool })).toBe(false);
  expect(changesLayout(tool, { ...tool, tool: "context_compaction" })).toBe(true);
  expect(changesLayout(tool, { ...tool, images: [{ mimeType: "image/png" }] })).toBe(true);
  expect(changesLayout(reply, { ...reply, turnId: "new" })).toBe(true);
  expect(changesLayout(reply, { ...reply, status: "failed" })).toBe(true);
  expect(changesLayout(reply, { ...reply, kind: "userMsg" })).toBe(true);
  const card = row("card", "ask");
  expect(changesLayout(card, { ...card })).toBe(false);
  expect(changesLayout(card, { ...card, status: "pending" })).toBe(true);
  const sent = row("sent", "userMsg");
  expect(changesLayout(sent, { ...sent, answersAsk: "card" })).toBe(true);
});

test("a new command does not rescan history or invalidate pending requests, plans and edits", () => {
  const rows = new Map<string, ItemLayout>();
  let reads = 0;
  const index = itemIndex(id => {
    reads++;
    return rows.get(id);
  });
  const add = (id: string, kind: ItemKind) => {
    rows.set(id, row(id, kind));
    return id;
  };
  const ids = [add("first", "question"), add("p", "plan"), add("edit", "editDiff"), add("other", "secretRequest")];
  index.reset(ids);
  const questions = index.ids("question");
  const plans = index.ids("plan");
  reads = 0;
  const command = add("command", "execCommand");
  ids.push(command);
  index.update(ids, [command], ids.length - 1);
  expect(reads).toBe(1);
  expect(index.ids("question") === questions).toBe(true);
  expect(index.ids("plan") === plans).toBe(true);
  const older = add("earlier", "question");
  index.update([older, ...ids], [older], 0);
  expect(index.ids("question")).toEqual(["earlier", "first"]);
  expect(index.ids("secretRequest")).toEqual(["other"]);
  expect(index.ids("editDiff")).toEqual(["edit"]);
  const late = add("late", "question");
  index.update([older, late, ...ids], [late], 1);
  expect(index.ids("question")).toEqual(["earlier", "late", "first"]);
  index.reset(["other"]);
  expect(index.ids("plan")).toEqual([]);
  expect(index.ids("question")).toEqual([]);
});

const patch = (seq: number, change: Partial<TimelineUpdate>): TimelineUpdate => ({
  read: true, seq, updated: [], appends: [], replaceTail: false, ...change,
});

test("turn summaries append and replace the changed tail until a new snapshot or a reset", () => {
  const store = timelineItems(() => undefined);
  const turn = (turnId: string) => ({ turnId, startedAt: 1 } as TurnView);
  const first = turn("first");
  const second = turn("second");
  store.apply(patch(1, { turns: [first] }));
  store.apply(patch(2, { turnsFrom: 1, turns: [second] }));
  expect(store.turns()).toEqual([first, second]);
  const ended = { ...second, endedAt: 5 };
  store.apply(patch(3, { turnsFrom: 1, turns: [ended, turn("third")] }));
  expect(store.turns()[0] === first).toBe(true);
  expect(store.turns()[1]).toEqual(ended);
  store.apply(patch(4, { turns: [first] }));
  expect(store.turns()).toEqual([first]);
  store.clear();
  expect(store.turns()).toEqual([]);
});

test("a long thread reads details only for readers and never duplicates an append already in their snapshot", () => {
  let reads = 0;
  let seq = 101;
  let text = "Hello";
  const store = timelineItems(id => {
    reads++;
    return { seq, item: { ...row(id, "agentMsg"), text } as ItemView };
  });
  const answer = row("answer", "agentMsg");
  const items = Array.from({ length: 10_000 }, (_, i) => row("item" + i, "readSearch"));
  store.apply(patch(100, { items }));
  const before = store.ids();
  store.apply(patch(101, { items: [answer], insertAt: before.length }));
  expect(store.ids().at(-1)).toBe("answer");
  expect(store.rowItems().appendedTo === before).toBe(true);
  expect(reads).toBe(0);
  const display = computed(() => store.item("answer")?.text);
  expect(display()).toBe("Hello");
  const append = (value: string) => ({ appends: [{ itemId: "answer", text: value }] });
  store.apply(patch(101, append("lo")));
  expect(display()).toBe("Hello");
  store.apply(patch(102, append("!")));
  expect(display()).toBe("Hello!");
  expect(reads).toBe(1);
  const previous = store.rowItems().item;
  seq = 104;
  text = "Updated";
  store.apply(patch(103, { updated: [answer, row("item31", "readSearch")] }));
  expect(previous === store.rowItems().item).toBe(true);
  expect(display()).toBe("Updated");
  store.apply(patch(104, append("d")));
  expect(display()).toBe("Updated");
  expect(reads).toBe(2);
  store.apply(patch(105, { updated: [{ ...answer, status: "failed" }] }));
  expect(previous === store.rowItems().item).toBe(false);
  expect(store.rowItems().item("answer")?.status).toBe("failed");
  text = "After reconnect";
  store.apply(patch(10, { items: [answer] }));
  expect(display()).toBe("After reconnect");
  expect(store.item("item31")).toBeUndefined();
  store.clear();
  expect(display()).toBeUndefined();
  text = "Restored";
  store.apply(patch(12, { items: [answer] }));
  expect(display()).toBe("Restored");
});

test("adding a previous page or a late item preserves the current order and reindexes changed kinds", () => {
  const store = timelineItems(() => null);
  const show = (itemId: string) => row(itemId, "plan");
  store.apply(patch(3, { items: [show("b"), show("d")] }));
  store.apply(patch(3, { items: [show("a")], insertAt: 0 }));
  store.apply(patch(4, { items: [show("c")], insertAt: 2 }));
  expect(store.ids()).toEqual(["a", "b", "c", "d"]);
  expect(store.itemIdsOfKind("plan")).toEqual(store.ids());
  store.apply(patch(5, { updated: [row("b", "question"), row("d", "secretRequest")] }));
  expect(store.itemIdsOfKind("plan")).toEqual(["a", "c"]);
  expect(store.itemIdsOfKind("question")).toEqual(["b"]);
  expect(store.itemIdsOfKind("secretRequest")).toEqual(["d"]);
  store.apply(patch(6, { items: [show("a")] }));
  expect(store.itemIdsOfKind("plan")).toEqual(["a"]);
  expect(store.itemIdsOfKind("question")).toEqual([]);
});

test("the outbox replaces only its suffix and invalidates an acknowledged local echo", () => {
  const reads: string[] = [];
  const store = timelineItems(id => {
    reads.push(id);
    return { seq: 1, item: row(id, "userMsg") as ItemView };
  });
  const prompt = (id: string) => row(id, "userMsg");
  store.apply(patch(1, { items: [prompt("before")] }));
  store.item("before");
  store.apply(patch(1, { items: [prompt("local/a"), prompt("local/b")], insertAt: 1, replaceTail: true }));
  expect(store.item("local/a")?.itemId).toBe("local/a");
  store.apply(patch(2, { items: [prompt("remote/a"), prompt("local/b")], insertAt: 1, replaceTail: true }));
  expect(store.ids()).toEqual(["before", "remote/a", "local/b"]);
  expect(store.item("local/a")).toBeUndefined();
  store.apply(patch(3, { items: [], insertAt: 2, replaceTail: true }));
  expect(store.ids()).toEqual(["before", "remote/a"]);
  expect(store.item("before")?.itemId).toBe("before");
  expect(reads).toEqual(["before", "local/a"]);
});
