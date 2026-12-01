import { expect, test } from "nsh/test";
import { t } from "nsh/i18n";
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
