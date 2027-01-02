import { expect, test } from "nsh/test";
import type { ItemView, TaskNewsView } from "../../../store/types";
import { spokenText } from "./news";

const entry = (extra: Partial<TaskNewsView>): TaskNewsView => ({
  taskId: "ptk_1", title: "Turn the page", kind: "yours", yours: [], files: [], pullRequests: [], merges: false, ...extra,
});
const said = (...taskNews: TaskNewsView[]) => spokenText({ text: "", taskNews } as unknown as ItemView);

test("what waits for the user says what to look at, shows it and names the next step", () => {
  const pull = "https://github.com/s1-test/demo/pull/5";
  const ready = entry({
    summary: "The page turns.", pullRequests: [pull], files: ["![page.png](/a/page.png)"],
    yours: [{ text: "feels calm", yours: true, state: "open", proof: "page.png\nlook at the left" }],
  });
  const text = said(ready);
  expect(text).toContain("The page turns.");
  expect(text).toContain("- feels calm\n  page.png\n  look at the left\n\n![page.png](/a/page.png)");
  expect(text.endsWith(pull)).toBe(true);
  expect(said(entry({}))).not.toBe(said(entry({ merges: true })));
});

test("stuck work gives its reason and several tasks share one message", () => {
  const text = said(
    entry({ kind: "stuck", title: "Sign it", stuck: { trouble: "needs", text: "a key\nfor signing" } }),
    entry({ kind: "merged", title: "Faster start", summary: "It opens in 0.3 s." }),
  );
  expect(text).toContain("Sign it");
  expect(text).toContain("> a key\n> for signing");
  expect(text.indexOf("Faster start")).toBeGreaterThan(text.indexOf("Sign it"));
  expect(text.endsWith("It opens in 0.3 s.")).toBe(true);
});

test("an ordinary message keeps its own words", () => {
  expect(spokenText({ text: "On it.", taskNews: [] } as unknown as ItemView)).toBe("On it.");
  expect(spokenText(undefined)).toBe("");
});
