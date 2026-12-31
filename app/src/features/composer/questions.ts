import { signal } from "nsh";
import { t } from "nsh/i18n";
import type { AnswerView, ItemLayout, ItemView, QuestionView } from "../../store/types";

export type Draft = { selected: string[]; custom: string };
export type Flow = { index: number; drafts: Record<string, Draft> };

const emptyDraft: Draft = { selected: [], custom: "" };
const emptyFlow: Flow = { index: 0, drafts: {} };
const flows = signal<Record<string, Flow>>({});

export const flowKey = (envId: string, threadId: string, requestId: string) => [envId, threadId, requestId].join("\n");

export function flowOf(key: string): Flow {
  return flows()[key] ?? emptyFlow;
}

export function setFlow(key: string, flow: Flow) {
  flows.set({ ...flows(), [key]: flow });
}

export function dropFlow(key: string) {
  const next = { ...flows() };
  delete next[key];
  flows.set(next);
}

export function flowText(key: string): string {
  return Object.values(flowOf(key).drafts).map((draft) => draft.custom.trim()).filter(Boolean).join("\n\n");
}

export function draftFor(flow: Flow, question: QuestionView | undefined): Draft {
  return (question && flow.drafts[question.id]) || emptyDraft;
}

export function answerValues(draft: Draft): string[] {
  const custom = draft.custom.trim();
  return custom.length > 0 ? [custom] : draft.selected;
}

export function isSelected(draft: Draft, label: string): boolean {
  return draft.custom.trim().length === 0 && draft.selected.includes(label);
}

export function toggleOption(question: QuestionView, draft: Draft, label: string): Draft {
  if (!question.options.some((option) => option.label === label)) return draft;
  if (!question.multiSelect) return { selected: [label], custom: "" };
  const selected = draft.selected.includes(label) ? draft.selected.filter((value) => value !== label) : [...draft.selected, label];
  return { selected, custom: "" };
}

export function typeAnswer(draft: Draft, custom: string): Draft {
  return { selected: custom.trim().length > 0 ? [] : draft.selected, custom };
}

export function answered(questions: QuestionView[], flow: Flow): boolean {
  return questions.every((question) => answerValues(draftFor(flow, question)).length > 0);
}

export function collectAnswers(questions: QuestionView[], flow: Flow): AnswerView[] {
  return questions.map((question) => ({ questionId: question.id, values: answerValues(draftFor(flow, question)) }));
}

export function carryIntoDraft(prompt: string, displaced: string): string {
  const text = displaced.trim();
  if (text.length === 0) return prompt;
  return prompt.trim().length === 0 ? text : `${prompt.trimEnd()}\n\n${text}`;
}

export function questionTopic(header: string): string {
  const topic = header.trim();
  return /^question(\s+\d+)?$/i.test(topic) ? "" : topic;
}

export function pendingQuestion(items: (ItemLayout | undefined)[]): ItemLayout | undefined {
  return items.find((value) => value?.kind === "question" && (value.status === "pending" || value.status === "running"));
}

function answerText(question: QuestionView, values: string[]): string {
  return question.multiSelect && values.length === 0 ? t("question.noneSelected") : values.join(", ");
}

type Answered = Pick<ItemView, "questions" | "answers">;

export function answersOf(item: Answered): { question: string; text: string }[] {
  return item.answers.map((answer) => {
    const question = item.questions.find((candidate) => candidate.id === answer.questionId);
    return { question: question?.question ?? answer.questionId, text: question ? answerText(question, answer.values) : answer.values.join(", ") };
  });
}

export const answerSummary = (item: Answered): string => answersOf(item).map(({ question, text }) => `${question}\n→ ${text}`).join("\n\n");
