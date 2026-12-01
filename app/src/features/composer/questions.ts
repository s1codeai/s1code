import type { ItemView } from "../../store/client";

export type Draft = { selected: string[]; custom: string };

export function answerValues(draft: Draft): string[] {
  const custom = draft.custom.trim();
  return custom.length > 0 ? [...draft.selected, custom] : draft.selected;
}

export function pendingQuestion(items: (ItemView | undefined)[]): ItemView | undefined {
  return items.find((value) => value?.kind === "question" && (value.status === "pending" || value.status === "running"));
}

export function answerSummary(item: ItemView): string {
  return item.questions
    .map((question) => {
      const values = item.answers.find((answer) => answer.questionId === question.id)?.values ?? [];
      return values.length > 0 ? `${question.question}\n→ ${values.join(", ")}` : question.question;
    })
    .join("\n\n");
}
