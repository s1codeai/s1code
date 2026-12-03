import { signal, View } from "nsh";
import { Input } from "../../ui/Input";
import { t } from "nsh/i18n";
import { type ItemView } from "../../store/client";
import { Button } from "../../ui/Button";
import { Frame } from "../../ui/Frame";
import { Glyph } from "../../ui/Glyph";
import { showToast } from "../../ui/Toast";
import { Txt } from "../../ui/Txt";
import { failureText } from "../shell/failures";
import { scopedTestId, ThreadScopeContext } from "../thread/scope";
import { answerValues, type Draft } from "./questions";

export type QuestionDockProps = {
  question: ItemView;
};

export function QuestionDock(props: QuestionDockProps) {
  const scope = ThreadScopeContext();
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
    scope
      .answerQuestion(props.question.requestId, answers)
      .then((result) => {
        if (!result.ok) showToast(() => failureText(result.code));
      })
      .catch(() => showToast(() => failureText(null)))
      .finally(() => sending.set(false));
  };
  return (
    <Frame kind="dock" testID={scopedTestId(scope, "question-dock")}>
      <View class="min-w-0 flex-row items-center gap-2">
        <Glyph kind="focus" />
        <Txt weight="medium" lines={1} shrink>
          {t("question.asking", { agent: scope.thread()?.agentId ?? "" })}
        </Txt>
      </View>
      <Each of={props.question.questions} key={(question) => question.id}>
        {(question) => (
          <View class="mt-3 gap-1">
            <Txt tone="3" size="small">
              {question().header}
            </Txt>
            <Txt testID="question-text">{question().question}</Txt>
            <If when={question().options.length > 0}>
              <View class="flex-row flex-wrap gap-1">
                <Each of={question().options} key={(option) => option.label}>
                  {(option) => (
                    <Button
                      label={option().label}
                      selected={draftOf(question().id).selected.includes(option().label)}
                      accessibilityLabel={option().description}
                      onPress={() => toggle(question().id, option().label, question().multiSelect)}
                      testID="question-option"
                    />
                  )}
                </Each>
              </View>
            </If>
            <Input
              testID="question-custom"
              value={draftOf(question().id).custom}
              placeholder={question().options.length > 0 ? t("question.other") : t("question.answer")}
              accessibilityLabel={question().question}
              onChange={(value) => {
                const current = draftOf(question().id);
                update(question().id, { selected: question().multiSelect ? current.selected : [], custom: value });
              }}
              onSubmit={submit}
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
