import { keymap, Scroll, signal, View } from "nsh";
import { t } from "nsh/i18n";
import { watch } from "../../lib/reactive";
import type { QuestionOptionView, QuestionView } from "../../store/types";
import { Button } from "../../ui/Button";
import { corner } from "../../ui/control";
import { ControlRow } from "../../ui/ControlRow";
import { Glyph } from "../../ui/Glyph";
import { Icon } from "../../ui/Icon";
import { Swap } from "../../ui/motion";
import { IconButton } from "../../ui/IconButton";
import { Pressable } from "../../ui/Pressable";
import { dockInset } from "../../ui/styles";
import { Txt } from "../../ui/Txt";
import { scopedTestId, ThreadScopeContext } from "../thread/scope";
import { Frame } from "./Frame";
import type { QuestionFlow } from "./questionFlow";
import { isSelected, questionTopic, type Draft } from "./questions";
import { scrollbarTheme } from "../../ui/scrollbar";

const SHORTCUT_LIMIT = 9;

export type QuestionDockProps = {
  flow: QuestionFlow;
  agent: string;
  disabled: boolean;
  onFold: () => void;
  dismiss?: { busy: boolean; onPress: () => void };
};

function OptionMark(props: { multi: boolean; selected: boolean }) {
  return (
    <View class="h-5 w-4 shrink-0 items-center justify-center">
      <If when={props.multi} else={<If when={props.selected}><Icon name="check" size={14} tone="1" /></If>}>
        <View
          class={`size-3.5 items-center justify-center border ${corner.glyph}`}
          classList={{ "border-ink bg-ink": props.selected, "border-line-2": !props.selected }}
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
      shape="choice"
      label={props.option.label}
      selected={selected()}
      highlightSelected={false}
      disabled={props.disabled}
      onPress={() => props.onChoose(props.option.label)}
      testID="question-option"
    >
      <View class="w-full flex-row items-start gap-2.5 px-2 py-1.5">
        <View class="h-5 w-3 shrink-0 items-end justify-center">
          <If when={props.index < SHORTCUT_LIMIT}>
            <Txt size="small" tone={selected() ? "1" : "4"} tabular>{String(props.index + 1)}</Txt>
          </If>
        </View>
        <View class="min-w-0 flex-1">
          <Txt size="title" tone={selected() ? "1" : "2"} hoverTone="1">{props.option.label}</Txt>
          <If when={description()}>{(text) => <Txt size="small" tone="3">{text()}</Txt>}</If>
        </View>
        <OptionMark multi={props.question.multiSelect} selected={selected()} />
      </View>
    </Pressable>
  );
}

function Progress(props: { index: number; count: number }) {
  return (
    <View
      testID="question-progress"
      class="flex-row items-center gap-1"
      accessibilityLabel={t("question.progress", { current: props.index + 1, total: props.count })}
    >
      <Each of={Array.from({ length: props.count }, (_, step) => step)}>
        {(step) => (
          <View
            class="h-0.5 w-3 rounded-full"
            classList={{ "bg-ink": step() <= props.index, "opacity-35": step() < props.index, "bg-line-2": step() > props.index }}
          />
        )}
      </Each>
    </View>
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
  const shortcuts = () => {
    const question = props.flow.active();
    return question && !props.disabled && scope.role === "main" ? Math.min(question.options.length, SHORTCUT_LIMIT) : 0;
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
  return (
    <If when={shown()}>
      {(question) => (
        <Frame kind="dock-flush" testID={scopedTestId(scope, "question-dock")}>
          <View class={dockInset.head}>
            <View class="min-w-0 flex-1">
              <Pressable
                shape="dockHead"
                label={t("question.collapse")}
                expanded
                onPress={props.onFold}
                testID="question-toggle"
              >
                  <Glyph kind="focus" />
                  <Txt weight="medium" lines={1}>{t("question.asking", { agent: props.agent })}</Txt>
                  <Txt tone="3" lines={1} grow testID="question-summary">{questionTopic(question().header)}</Txt>
                  <If when={page().count > 1}>
                    <Progress index={page().index} count={page().count} />
                  </If>
                  <Icon name="chevron-down" size={16} tone="3" hoverTone="1" />
              </Pressable>
            </View>
            <If when={props.dismiss}>
              {(dismiss) => (
                <ControlRow height={24} class="pr-0.5"><IconButton
                    icon="close"
                    label={t("question.dismiss")}
                    tip={{ placement: "top" }}
                    busy={dismiss().busy}
                    disabled={props.disabled}
                    onPress={dismiss().onPress}
                    testID="question-dismiss"
                  /></ControlRow>
              )}
            </If>
          </View>
          <Scroll scrollbar={scrollbarTheme} smoothWheel class="max-h-90" contentClass={dockInset.list}>
            <View class={dockInset.text}>
              <Txt size="nav" weight="medium" tone="1" testID="question-text">{question().question}</Txt>
              <If when={question().options.length > 0}>
                <Txt size="small" tone="4" testID="question-hint">{question().multiSelect ? t("question.pickMany") : t("question.pickOne")}</Txt>
              </If>
            </View>
            <If when={question().options.length > 0}>
              <View class="mt-2 gap-px">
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
        </Frame>
      )}
    </If>
  );
}

export function QuestionActions(props: {
  flow: QuestionFlow;
  disabled: boolean;
  busy: boolean;
  failed?: string;
  stop?: { testID: string; onPress: () => void };
}) {
  return (
    <View class="flex-row items-center gap-1.5">
      <If when={props.flow.index() > 0}>
        <Button round label={t("question.previous")} disabled={props.disabled} onPress={props.flow.back} testID="question-back" />
      </If>
      <Swap value={props.flow.primaryLabel()}>
        <Button
          round
          variant="solid"
          label={props.flow.primaryLabel()}
          busy={props.busy}
          failed={props.failed}
          disabled={props.disabled || !props.flow.ready()}
          onPress={props.flow.advance}
          testID="question-submit"
        />
      </Swap>
      <If when={props.stop}>
        {(stop) => <IconButton icon="stop" variant="solid" label={t("composer.stop")} tip={{ placement: "top" }} onPress={stop().onPress} testID={stop().testID} />}
      </If>
    </View>
  );
}
