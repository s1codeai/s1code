import { describe, expect, test } from "nsh/test";
import type { ItemView, QuestionView } from "../../store/types";
import { answered, answerSummary, answerValues, carryIntoDraft, collectAnswers, dropFlow, flowText, isSelected, pendingQuestion, questionTopic, setFlow, toggleOption, typeAnswer } from "./questions";

const single: QuestionView = {
  id: "Which db?",
  header: "Storage",
  question: "Which db?",
  options: [{ label: "SQLite", description: "Local" }, { label: "Postgres", description: "Server" }],
  multiSelect: false,
};
const multi: QuestionView = { ...single, id: "Which cases?", question: "Which cases?", multiSelect: true };
const blank = { selected: [], custom: "" };

function question(status: string, answers: ItemView["answers"] = [], questions: QuestionView[] = [single]): ItemView {
  return { kind: "question", status, questions, answers } as unknown as ItemView;
}

describe("question answers", () => {
  test("a typed answer replaces the chosen options", () => {
    expect(answerValues({ selected: ["SQLite"], custom: "  " })).toEqual(["SQLite"]);
    expect(answerValues({ selected: ["A"], custom: " B " })).toEqual(["B"]);
    expect(typeAnswer({ selected: ["SQLite"], custom: "" }, "Redis")).toEqual({ selected: [], custom: "Redis" });
    expect(typeAnswer({ selected: ["SQLite"], custom: "x" }, "")).toEqual({ selected: ["SQLite"], custom: "" });
    expect(isSelected({ selected: ["SQLite"], custom: "Redis" }, "SQLite")).toBe(false);
  });

  test("single choices replace each other and multiple choices toggle", () => {
    const picked = toggleOption(single, { selected: [], custom: "typed" }, "SQLite");
    expect(picked).toEqual({ selected: ["SQLite"], custom: "" });
    expect(toggleOption(single, picked, "Postgres").selected).toEqual(["Postgres"]);
    expect(toggleOption(single, picked, "Missing")).toBe(picked);
    const both = toggleOption(multi, toggleOption(multi, blank, "SQLite"), "Postgres");
    expect(both.selected).toEqual(["SQLite", "Postgres"]);
    expect(toggleOption(multi, both, "SQLite").selected).toEqual(["Postgres"]);
  });

  test("every question needs an answer before the request submits", () => {
    const flow = { index: 1, drafts: { "Which db?": { selected: ["SQLite"], custom: "" } } };
    expect(answered([single, multi], flow)).toBe(false);
    const done = { ...flow, drafts: { ...flow.drafts, "Which cases?": { selected: [], custom: "All" } } };
    expect(answered([single, multi], done)).toBe(true);
    expect(collectAnswers([single, multi], done)).toEqual([
      { questionId: "Which db?", values: ["SQLite"] },
      { questionId: "Which cases?", values: ["All"] },
    ]);
  });

  test("a displaced answer goes back to the chat draft", () => {
    expect(carryIntoDraft("", " typed ")).toBe("typed");
    expect(carryIntoDraft("draft  ", "typed")).toBe("draft\n\ntyped");
    expect(carryIntoDraft("draft", " ")).toBe("draft");
  });

  test("typed answers of a withdrawn request are collected in order without picked options", () => {
    setFlow("gone", { index: 1, drafts: { a: { selected: [], custom: " First " }, b: { selected: ["SQLite"], custom: "" }, c: { selected: [], custom: "Last" } } });
    expect(flowText("gone")).toBe("First\n\nLast");
    dropFlow("gone");
    expect(flowText("gone")).toBe("");
  });

  test("generic headers are not topics", () => {
    expect(questionTopic("Question 2")).toBe("");
    expect(questionTopic(" Storage ")).toBe("Storage");
  });

  test("finds the first unanswered question", () => {
    expect(pendingQuestion([question("completed"), undefined])).toBeUndefined();
    expect(pendingQuestion([question("completed"), question("pending")])?.status).toBe("pending");
  });

  test("summarises answered questions", () => {
    expect(answerSummary(question("completed", [{ questionId: "Which db?", values: ["SQLite"] }]))).toBe("Which db?\n→ SQLite");
    expect(answerSummary(question("completed", [], [single]))).toBe("");
    expect(answerSummary(question("completed", [{ questionId: "Which cases?", values: [] }], [multi]))).toBe("Which cases?\n→ None selected");
  });
});
