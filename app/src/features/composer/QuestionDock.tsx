import { signal, View } from "nsh";
import { Input as BaseInput } from "nsh/base";
import { t } from "nsh/i18n";
import { answerQuestion, currentThread, type ItemView } from "../../store/client";
import { Button, Chip } from "../../ui/Button";
import { Frame } from "../../ui/Frame";
import { Glyph } from "../../ui/Glyph";
import { showToast } from "../../ui/Toast";
import { Txt } from "../../ui/Txt";
import { failureText } from "../shell/failures";
import { answerValues, type Draft } from "./questions";

export type QuestionDockProps = {
  question: ItemView;
};

export function QuestionDock(props: QuestionDockProps) {
  const drafts = signal<Record<string, Draft>>({});
  const sending = signal(false);
  const draftOf = (id: string): Draft => drafts()[id] ?? { selected: [], custom: "" };
  const update = (id: string, next: Draft) => drafts.set({ ...drafts(), [id]: next });
  const toggle = (id: string, label: string, multi: boolean) => {
    const current = draftOf(id);
    if (multi) {
      const selected = current.selected.includes(label) ? current.selected.filter((value) => value !== label) : [...current.selected, label];
      update(id, { ...current, selected });
    } else {
      update(id, { selected: current.selected[0] === label ? [] : [label], custom: "" });
    }
  };
  const ready = () => props.question.questions.every((question) => answerValues(draftOf(question.id)).length > 0);
  const submit = () => {
    if (!ready() || sending()) return;
    sending.set(true);
    const answers = props.question.questions.map((question) => ({ questionId: question.id, values: answerValues(draftOf(question.id)) }));
    answerQuestion(props.question.requestId, answers)
      .then((result) => {
        if (!result.ok) showToast(() => failureText(result.code));
      })
      .catch(() => showToast(() => failureText(null)))
      .finally(() => sending.set(false));
  };
  return (
    <Frame kind="dock" testID="question-dock">
      <View class="min-w-0 flex-row items-center gap-[7px]">
        <Glyph kind="focus" />
        <Txt weight="medium" lines={1} shrink>
          {t("question.asking", { agent: currentThread()?.agentId ?? "" })}
        </Txt>
      </View>
      <Each of={props.question.questions} key={(question) => question.id}>
        {(question) => (
          <View class="mt-2 gap-1.5">
            <Txt tone="3" size="small">
              {question().header}
            </Txt>
            <Txt testID="question-text">{question().question}</Txt>
            <If when={question().options.length > 0}>
              <View class="flex-row flex-wrap gap-1.5">
                <Each of={question().options} key={(option) => option.label}>
                  {(option) => (
                    <Chip
                      selected={draftOf(question().id).selected.includes(option().label)}
                      accessibilityLabel={option().description}
                      onPress={() => toggle(question().id, option().label, question().multiSelect)}
                      testID="question-option"
                    >
                      <Txt>{option().label}</Txt>
                    </Chip>
                  )}
                </Each>
              </View>
            </If>
            <BaseInput
              testID="question-custom"
              value={draftOf(question().id).custom}
              placeholder={question().options.length > 0 ? t("question.other") : t("question.answer")}
              accessibilityLabel={question().question}
              autoCorrect={false}
              submitBehavior="submit"
              onChange={({ value }) => {
                const current = draftOf(question().id);
                update(question().id, { selected: question().multiSelect ? current.selected : [], custom: value });
              }}
              onSubmit={submit}
              class="h-7 min-w-0 rounded-(--radius-row) border border-line-2 bg-raised px-[9px] text-[13px] text-fg-1 placeholder:text-fg-4 caret-fg-1 selection:bg-focus/25 focus:border-fg-4"
            />
          </View>
        )}
      </Each>
      <View class="mt-2 flex-row items-center justify-end gap-1">
        <Button variant="solid" label={t("question.submit")} disabled={!ready() || sending()} onPress={submit} testID="question-submit" />
      </View>
    </Frame>
  );
}
