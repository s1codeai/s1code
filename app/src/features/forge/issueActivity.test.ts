import { expect, test } from "nsh/test";
import type { IssueEventView } from "../../store/types";
import { issueRows } from "./IssueActivity";

const event = (id: string, kind: IssueEventView["kind"], actor: string, at: number, detail?: string): IssueEventView =>
  ({ id, kind, actor, detail, createdAt: new Date(at * 60_000).toISOString() });

test("issue activity runs newest first and joins one person's consecutive label changes", () => {
  const rows = issueRows(
    [{ id: "c", author: "lena", body: "Seen", createdAt: new Date(5 * 60_000).toISOString(), reactions: [] }],
    [event("1", "labeled", "lena", 1, "bug"), event("2", "labeled", "lena", 2, "ui"), event("3", "labeled", "sam", 3, "p1"),
      event("4", "closed", "lena", 6), event("5", "reopened", "lena", 7)],
  );
  expect(rows.map((row) => row.kind === "event" ? row.items.map(({ id }) => id) : row.id))
    .toEqual([["5"], ["4"], "comment-c", ["3"], ["1", "2"]]);
});
