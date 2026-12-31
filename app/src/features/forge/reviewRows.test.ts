import { expect, test } from "nsh/test";
import type { ForgeEntryView, ForgeGroup } from "../../store/types";
import { holdRow, rowGroups, type RowGroup } from "./reviewRows";

function row(number: number, group: ForgeGroup | null, updatedAt: string, issue = false): ForgeEntryView {
  return {
    target: { envId: "local", projectId: "p", host: "github.com", repository: "a/b", number }, url: `https://github.com/a/b/${number}`, title: `Row ${number}`,
    author: "me", labels: [], labelColors: [], assignees: [], commentCount: 0, updatedAt, createdAt: updatedAt,
    issueState: issue ? { category: "open", name: "Open" } : null, pullRequestState: issue ? null : "open", draft: false, viewer: "me", viewerReviewRequested: false,
    group, attention: null, headSha: null, stackNumber: null, stackMember: false, headBranch: null, baseBranch: null, reviewDecision: null, mergeability: null,
    checks: null, additions: null, deletions: null,
  };
}
const numbers = (groups: RowGroup[]) => Object.fromEntries(groups.map(({ key, rows }) => [key, rows.map(({ target }) => target.number)]));
const idOf = (number: number) => JSON.stringify(["pullRequests", "local", "github.com/a/b", number]);

test("pull requests and issues share one list by time inside each group", () => {
  const pulls = [row(1, "needsMe", "2026-01-01"), row(2, "mine", "2026-01-02"), row(3, "others", "2026-01-05")];
  const issues = [row(4, "mine", "2026-01-03", true), row(5, "others", "2026-01-04", true)];
  expect(numbers(rowGroups([pulls, issues], false))).toEqual({ needsMe: [1], mine: [4, 2], others: [3, 5] });
  expect(numbers(rowGroups([[row(1, null, "2026-01-01")], [row(4, null, "2026-01-03", true)]], false))).toEqual({ results: [4, 1] });
});

test("the opened row keeps its place after it is finished and leaves with the selection", () => {
  const before = rowGroups([[row(1, "needsMe", "2026-01-03"), row(2, "needsMe", "2026-01-02"), row(3, "needsMe", "2026-01-01")]], false);
  const opened = holdRow(before, idOf(2), "open", undefined);
  const moved = rowGroups([[row(1, "needsMe", "2026-01-03"), row(3, "needsMe", "2026-01-01"), row(2, "mine", "2026-01-04")]], false);
  const kept = holdRow(moved, idOf(2), "open", opened.held);
  expect(numbers(kept.groups)).toEqual({ needsMe: [1, 2, 3], mine: [], others: [] });
  const gone = rowGroups([[row(1, "needsMe", "2026-01-03"), row(3, "needsMe", "2026-01-01")]], false);
  const held = holdRow(gone, idOf(2), "open", kept.held);
  expect(numbers(held.groups)).toEqual({ needsMe: [1, 2, 3], mine: [], others: [] });
  expect(numbers(holdRow(gone, idOf(1), "open", held.held).groups)).toEqual({ needsMe: [1, 3], mine: [], others: [] });
  expect(numbers(holdRow(gone, idOf(2), "another filter", held.held).groups)).toEqual({ needsMe: [1, 3], mine: [], others: [] });
});
