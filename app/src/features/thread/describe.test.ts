import { expect, test } from "nsh/test";
import { t } from "nsh/i18n";
import agyEdit from "../../../../crates/s1-provider/tests/fixtures/agy-edit.json";
import type { ItemView } from "../../store/client";
import { describeItem, exploredSummary } from "./describe";

function read(action: ItemView["action"], target: string, status: ItemView["status"]): ItemView {
  return { kind: "readSearch", action, target, status, preview: "", locations: [] } as unknown as ItemView;
}

test("an active exploration names the latest running file", () => {
  const active = read("read", "/project/beta.txt", "running");
  const label = exploredSummary([read("read", "/project/alpha.txt", "completed"), active]);
  expect(label.object).toBe("beta.txt");
  expect(label.live).toBe(true);
  expect(label.expandable).toBe(true);
});

test("a stopped read keeps its target and reports its outcome", () => {
  const label = describeItem(read("read", "/project/alpha.txt", "cancelled"), undefined);
  expect(label.object).toBe("alpha.txt");
  expect(label.trailer).toBe(t("step.stopped"));
  expect(label.live).toBe(false);
});

test("a failed command remains visible in a mixed summary", () => {
  const failed = { kind: "execCommand", status: "failed" } as ItemView;
  const label = exploredSummary([failed, read("read", "alpha.txt", "completed")]);
  expect(label.trailerTone).toBe("destructive");
  expect(label.trailer).toBe(t("explore.failed.one", { count: 1 }));
});

test("the recorded ACP edit keeps one identity as its status changes", () => {
  const byId = new Map<string, ItemView>();
  const labels = agyEdit.map((update) => {
    const status = update.status === "in_progress" ? "running" : update.status;
    byId.set(update.toolCallId, {
      kind: "editDiff", action: "edit", itemId: update.toolCallId, status,
      path: update.locations[0]?.path, hunks: [],
    } as unknown as ItemView);
    return exploredSummary([...byId.values()]);
  });
  expect(labels.map((label) => label.live)).toEqual([true, true, true, false]);
  expect(labels[1]?.object).toBe("alpha.txt");
  expect(labels.at(-1)?.verb).toBe(t("explore.edits.one", { count: 1 }));
});
