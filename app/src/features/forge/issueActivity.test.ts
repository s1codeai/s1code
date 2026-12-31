import { expect, test } from "nsh/test";
import type { IssueEventView } from "../../store/types";
import { earlier, issueRows } from "./IssueActivity";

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

test("older comments stay after a refresh, without a gap, a copy or a deleted one", () => {
  const comment = (id: string, at: number) => ({ id, author: "lena", body: id, createdAt: new Date(at * 60_000).toISOString(), reactions: [] });
  const read = [comment("1", 1), comment("2", 2), comment("3", 3), comment("4", 4), comment("deleted", 5)];
  expect(earlier(read, [comment("4", 4), comment("6", 6), comment("7", 7)]).map(({ id }) => id)).toEqual(["1", "2", "3"]);
});
