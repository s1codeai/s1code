import { describe, expect, test } from "nsh/test";
import type { ItemView } from "../../store/client";
import { answerSummary, answerValues, pendingQuestion } from "./questions";

function question(status: string, answers: ItemView["answers"] = []): ItemView {
  return {
    kind: "question",
    status,
    questions: [{ id: "Which db?", header: "Storage", question: "Which db?", options: [{ label: "SQLite", description: "Local" }], multiSelect: false }],
    answers,
  } as unknown as ItemView;
}

describe("question answers", () => {
  test("combines chosen options with a typed answer", () => {
    expect(answerValues({ selected: ["SQLite"], custom: "  " })).toEqual(["SQLite"]);
    expect(answerValues({ selected: ["A"], custom: " B " })).toEqual(["A", "B"]);
  });

  test("finds the first unanswered question", () => {
    expect(pendingQuestion([question("completed"), undefined])).toBeUndefined();
    expect(pendingQuestion([question("completed"), question("pending")])?.status).toBe("pending");
  });

  test("summarises answered questions", () => {
    expect(answerSummary(question("completed", [{ questionId: "Which db?", values: ["SQLite"] }]))).toBe("Which db?\n→ SQLite");
  });
});
