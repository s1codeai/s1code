import { computed } from "nsh";
import { t } from "nsh/i18n";
import { watch } from "../../lib/reactive";
import { pending } from "../../lib/timers";
import type { AnswerView, ItemView } from "../../store/types";
import { answered, answerValues, collectAnswers, draftFor, flowOf, setFlow, toggleOption, typeAnswer, type Draft, type Flow } from "./questions";

const AUTO_ADVANCE_MS = 200;

export type QuestionFlowOptions = {
  item: () => ItemView | undefined;
  key: () => string | undefined;
  locked: () => boolean;
  busy: () => boolean;
  onSubmit: (key: string, answers: AnswerView[]) => void;
  onDisplace: (text: string) => void;
};

export type QuestionFlow = ReturnType<typeof createQuestionFlow>;

export function createQuestionFlow(options: QuestionFlowOptions) {
  const questions = () => options.item()?.questions ?? [];
  const flow = (): Flow => flowOf(options.key() ?? "");
  const index = () => Math.max(0, Math.min(flow().index, questions().length - 1));
  const active = () => questions()[index()];
  const draft = () => draftFor(flow(), active());
  const isLast = () => index() >= questions().length - 1;
  const canAdvance = () => answerValues(draft()).length > 0;
  const complete = () => questions().length > 0 && answered(questions(), flow());
  const update = (change: (current: Flow) => Flow) => {
    const key = options.key();
    if (key) setFlow(key, change(flowOf(key)));
  };
  const setDraft = (next: Draft) => {
    const question = active();
    if (question) update((current) => ({ ...current, drafts: { ...current.drafts, [question.id]: next } }));
  };
  const autoAdvance = pending();
  const position = computed(() => `${options.key() ?? ""}\n${active()?.id ?? ""}\n${options.locked()}`);
  watch(position, () => autoAdvance.cancel());
  const advance = () => {
    autoAdvance.cancel();
    const key = options.key();
    if (!key || options.locked()) return;
    if (isLast()) {
      if (complete()) options.onSubmit(key, collectAnswers(questions(), flow()));
      return;
    }
    if (canAdvance()) update((current) => ({ ...current, index: index() + 1 }));
  };
  const back = () => {
    autoAdvance.cancel();
    update((current) => ({ ...current, index: Math.max(index() - 1, 0) }));
  };
  const choose = (label: string) => {
    const question = active();
    if (!question || options.locked()) return;
    const current = draft();
    if (current.custom.trim().length > 0) options.onDisplace(current.custom);
    setDraft(toggleOption(question, current, label));
    if (!question.multiSelect) autoAdvance.after(AUTO_ADVANCE_MS, advance);
  };
  const type = (text: string) => setDraft(typeAnswer(draft(), text));
  const ready = () => !options.locked() && (isLast() ? complete() : canAdvance());
  const primaryLabel = () => {
    if (options.busy()) return t("question.submitting");
    if (!isLast()) return t("question.next");
    return index() > 0 ? t("question.submitAll") : t("question.submit");
  };
  const placeholder = () => (active()?.options.length ? t("question.other") : t("question.answer"));
  return { questions, index, active, draft, isLast, ready, choose, type, back, advance, primaryLabel, placeholder };
}
