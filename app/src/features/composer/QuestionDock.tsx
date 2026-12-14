import { keymap, Scroll, signal, View } from "nsh";
import { t } from "nsh/i18n";
import { watch } from "../../lib/reactive";
import type { QuestionOptionView, QuestionView } from "../../store/types";
import { Button } from "../../ui/Button";
import { Glyph } from "../../ui/Glyph";
import { Icon } from "../../ui/Icon";
import { IconButton } from "../../ui/IconButton";
import { Kbd } from "../../ui/Kbd";
import { Pressable } from "../../ui/Pressable";
import { Txt } from "../../ui/Txt";
import { scopedTestId, ThreadScopeContext } from "../thread/scope";
import { Frame } from "./Frame";
import type { QuestionFlow } from "./questionFlow";
import { isSelected, questionTopic, type Draft } from "./questions";

const SHORTCUT_LIMIT = 9;

export type QuestionDockProps = {
  flow: QuestionFlow;
  agent: string;
  disabled: boolean;
};

function OptionMark(props: { multi: boolean; selected: boolean }) {
  return (
    <View class="h-[18px] w-4 shrink-0 items-center justify-center">
      <If when={props.multi} else={<If when={props.selected}><Icon name="check" size={14} tone="1" /></If>}>
        <View
          class="size-3.5 items-center justify-center rounded-[4px] border"
          classList={{ "border-ink bg-ink": props.selected, "border-line-2 bg-raised": !props.selected }}
        >
          <If when={props.selected}><Icon name="check" size={12} tone="on-ink" /></If>
        </View>
      </If>
    </View>
  );
}

function OptionRow(props: { question: QuestionView; option: QuestionOptionView; index: number; draft: Draft; disabled: boolean; onChoose: (label: string) => void }) {
  const selected = () => isSelected(props.draft, props.option.label);
  const description = () => props.option.description && props.option.description !== props.option.label ? props.option.description : undefined;
  return (
    <Pressable
      shape="row"
      label={props.option.label}
      selected={selected()}
      disabled={props.disabled}
      onPress={() => props.onChoose(props.option.label)}
      testID="question-option"
    >
      <View class="w-full flex-row items-start gap-2.5 px-2.5 py-2">
        <View class="h-[18px] min-w-5 shrink-0 items-center justify-center">
          <If when={props.index < SHORTCUT_LIMIT}><Kbd keys={String(props.index + 1)} /></If>
        </View>
        <View class="min-w-0 flex-1 gap-0.5">
          <Txt weight="medium" tone={selected() ? "1" : "2"} hoverTone="1">{props.option.label}</Txt>
          <If when={description()}>{(text) => <Txt size="small" tone="3">{text()}</Txt>}</If>
        </View>
        <OptionMark multi={props.question.multiSelect} selected={selected()} />
      </View>
    </Pressable>
  );
}

export function QuestionDock(props: QuestionDockProps) {
  const scope = ThreadScopeContext();
  const shown = signal(props.flow.active());
  const page = signal({ index: props.flow.index(), count: props.flow.questions().length });
  watch(() => props.flow.active(), (question) => {
    if (!question) return;
    shown.set(question);
    page.set({ index: props.flow.index(), count: props.flow.questions().length });
  });
  const collapsedId = signal<string>();
  const collapsed = () => collapsedId() !== undefined && collapsedId() === shown()?.id;
  const shortcuts = () => {
    const question = props.flow.active();
    return question && !props.disabled && !collapsed() && scope.role === "main" ? Math.min(question.options.length, SHORTCUT_LIMIT) : 0;
  };
  watch(shortcuts, (count) => {
    if (count === 0) return;
    const pick = (digit: number) => () => {
      const option = props.flow.active()?.options[digit - 1];
      if (option) props.flow.choose(option.label);
    };
    const digits = Array.from({ length: count }, (_, offset) => offset + 1);
    const bare = keymap.bind(Object.fromEntries(digits.map((digit) => [String(digit), pick(digit)])));
    const held = keymap.bind(Object.fromEntries(digits.map((digit) => [`alt+${digit}`, pick(digit)])), { when: "always" });
    return () => {
      bare();
      held();
    };
  });
  const summary = () => {
    const question = shown();
    if (!question) return "";
    if (collapsed()) return question.question;
    return questionTopic(question.header) || t("question.asking", { agent: props.agent });
  };
  return (
    <If when={shown()}>
      {(question) => (
        <Frame kind="dock-flush" testID={scopedTestId(scope, "question-dock")}>
          <View class="w-full overflow-hidden rounded-t-[15px]" classList={{ "rounded-b-[15px]": collapsed() }}>
            <Pressable
              shape="row"
              label={collapsed() ? t("question.expand") : t("question.collapse")}
              expanded={!collapsed()}
              highlightSelected={false}
              onPress={() => collapsedId.set(collapsed() ? undefined : question().id)}
              testID="question-toggle"
            >
              <View class="min-h-9 w-full flex-row items-center gap-2 pl-3 pr-2.5">
                <Glyph kind="focus" />
                <Txt weight="medium">{t("question.title")}</Txt>
                <Txt tone="3" lines={1} grow testID="question-summary">{summary()}</Txt>
                <If when={page().count > 1}>
                  <Txt size="small" tone="3" tabular testID="question-progress">{t("question.progress", { current: page().index + 1, total: page().count })}</Txt>
                </If>
                <Icon name={collapsed() ? "chevron-right" : "chevron-down"} size={14} tone="3" hoverTone="1" />
              </View>
            </Pressable>
          </View>
          <If when={!collapsed()}>
            <Scroll class="max-h-[320px]" contentClass="pb-3 pl-[34px] pr-3">
              <Txt testID="question-text">{question().question}</Txt>
              <If when={question().options.length > 0}>
                <View class="mt-2 rounded-(--radius-box) border border-line-1 bg-background p-1">
                  <Each of={question().options} key={(option) => option.label}>
                    {(option, index) => (
                      <OptionRow
                        question={question()}
                        option={option()}
                        index={index()}
                        draft={props.flow.draft()}
                        disabled={props.disabled}
                        onChoose={props.flow.choose}
                      />
                    )}
                  </Each>
                </View>
              </If>
            </Scroll>
          </If>
        </Frame>
      )}
    </If>
  );
}

export function QuestionActions(props: { flow: QuestionFlow; disabled: boolean; stop?: { testID: string; onPress: () => void } }) {
  return (
    <View class="flex-row items-center gap-1.5">
      <If when={props.flow.index() > 0}>
        <Button variant="outline" label={t("question.previous")} disabled={props.disabled} onPress={props.flow.back} testID="question-back" />
      </If>
      <Button
        variant="solid"
        label={props.flow.primaryLabel()}
        disabled={props.disabled || !props.flow.ready()}
        onPress={props.flow.advance}
        testID="question-submit"
      />
      <If when={props.stop}>
        {(stop) => <IconButton icon="stop" variant="solid" size={24} iconSize={14} label={t("composer.stop")} tip={{ placement: "top" }} onPress={stop().onPress} testID={stop().testID} />}
      </If>
    </View>
  );
}
