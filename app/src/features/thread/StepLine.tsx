import { colorScheme, createMotion, effect, reduceMotion, signal, View } from "nsh";
import { t } from "nsh/i18n";
import { joinParts } from "../../i18n/format";
import { Icon } from "../../ui/Icon";
import { Pressable } from "../../ui/Pressable";
import { TraceActivity } from "../../ui/TraceActivity";
import { Txt } from "../../ui/Txt";
import type { StepText } from "./describe";

export type StepLineProps = {
  text: StepText;
  open?: boolean;
  nested?: boolean;
  testID?: string;
  onToggle?: () => void;
};

function Label(props: { text: StepText }) {
  return (
    <View class="min-w-0 shrink flex-row items-center gap-1.5">
      <Txt size="step" tone={props.text.live && colorScheme() === "dark" ? "2" : "3"} lines={1} shrink>
        {props.text.verb}
      </Txt>
      <If when={props.text.who}>
        {(who) => (
          <Txt size="step" tone="2">
            {who()}
          </Txt>
        )}
      </If>
      <If when={props.text.object}>
        {(object) => (
          <Txt size="step" tone={props.text.live ? "2" : "1"} lines={1} shrink>
            {object()}
          </Txt>
        )}
      </If>
    </View>
  );
}

function ChangingLabel(props: { text: StepText }) {
  const incoming = createMotion();
  const outgoing = createMotion();
  const previous = signal<StepText | undefined>(undefined);
  let last: StepText | undefined;
  effect(() => {
    const next = props.text;
    const old = last;
    last = next;
    if (!old?.live || reduceMotion() ||
        (old.verb === next.verb && old.object === next.object && old.who === next.who)) return;
    previous.set(old);
    const duration = next.live ? 120 : 220;
    void incoming.play({ duration, keyframes: { opacity: [0, 1], translateX: [next.live ? 0 : 16, 0] } });
    void outgoing.play({ duration: 120, keyframes: { opacity: [1, 0] } });
    const timer = setTimeout(() => previous.set(undefined), 120);
    return () => {
      clearTimeout(timer);
      previous.set(undefined);
      incoming.reset();
      outgoing.reset();
    };
  });
  return (
    <View class="relative min-w-0 shrink">
      <View style={incoming.style}><Label text={props.text} /></View>
      <If when={previous()}>
        {(old) => <View class="absolute inset-0" style={outgoing.style}><Label text={old()} /></View>}
      </If>
    </View>
  );
}

function Line(props: StepLineProps) {
  const open = () => props.open === true;
  return (
    <View class="max-w-full flex-row items-center gap-1.5" classList={{ "min-h-9": props.nested, "min-h-7": !props.nested }}>
      <TraceActivity live={props.text.live} waiting={props.text.waiting}>
        <ChangingLabel text={props.text} />
      </TraceActivity>
      <If when={props.text.added != null}>
        <View class="shrink-0 flex-row gap-[5px]">
          <Txt size="step" tone="success" tabular>
            {t("diff.added", { count: props.text.added ?? 0 })}
          </Txt>
          <If when={(props.text.removed ?? 0) > 0}>
            <Txt size="step" tone="destructive" tabular>
              {t("diff.removed", { count: props.text.removed ?? 0 })}
            </Txt>
          </If>
        </View>
      </If>
      <If when={props.text.trailer}>
        {(trailer) => (
          <Txt size="step" tone={props.text.trailerTone === "destructive" || props.text.trailerTone === "warning" ? props.text.trailerTone : "3"} tabular>
            {trailer()}
          </Txt>
        )}
      </If>
      <If when={props.onToggle}>
        <View
          class="shrink-0"
          classList={{ "rotate-90": open(), "transition-transform duration-100 ease-out": !reduceMotion() }}
        >
          <Icon name="chevron-right" size={12} tone="4" />
        </View>
      </If>
    </View>
  );
}

export function StepLine(props: StepLineProps) {
  const label = () => {
    const text = props.text;
    const action = text.object ? t("step.label", { verb: text.verb, object: text.object }) : text.verb;
    return text.trailer ? joinParts([action, text.trailer]) : action;
  };
  return (
    <If when={props.onToggle} else={<Line {...props} />}>
      {(toggle) => (
        <Pressable
          testID={props.testID}
          label={label()}
          expanded={props.open}
          onPress={() => toggle()()}
        >
          <Line {...props} />
        </Pressable>
      )}
    </If>
  );
}
