import { computed, createMotion, effect, reduceMotion, View } from "nsh";
import { ToolMark } from "../../ui/AppMark";
import { t } from "nsh/i18n";
import { joinParts } from "../../i18n/format";
import { Icon } from "../../ui/Icon";
import type { IconName } from "../../ui/icons";
import { Txt } from "../../ui/Txt";
import { Chevron, Shimmer } from "../../ui/motion";
import type { StepText } from "./describe";
import { focusRing } from "../../ui/styles";

export type StepLineProps = {
  text: StepText;
  active?: boolean;
  open?: boolean;
  revealObject?: boolean;
  icon?: IconName;
  testID?: string;
  onToggle?: () => void;
};

function Line(props: StepLineProps) {
  const open = () => props.open === true;
  const live = computed(() => props.text.live);
  const active = () => props.active && live();
  const verbTone = () => {
    if (live()) return "1";
    return props.text.waiting ? "warning" : "3";
  };
  const settle = createMotion();
  let wasLive = false;
  effect(() => {
    const settled = wasLive && !live();
    wasLive = live();
    if (settled && !reduceMotion()) void settle.play({ duration: 200, keyframes: { opacity: [0.4, 1] } });
  });
  return (
    <View
      testID={props.onToggle ? undefined : props.testID}
      class="max-w-full flex-row items-start gap-2 py-px"
      style={settle.style}
    >
      <If when={props.icon}>
        {(icon) => (
          <View class="h-[22px] w-6 shrink-0 items-center justify-center">
            <If when={props.text.mark === "s1"} else={
              <If when={active()} else={<Icon name={icon()} size={16} tone={props.text.waiting ? "warning" : "3"} />}>
                <Shimmer active value={props.text.verb}>
                  <View class="flex-row items-center gap-0.5" accessibilityElementsHidden>
                    <View class="size-[3px] rounded-full bg-fg-1" />
                    <View class="size-[3px] rounded-full bg-fg-1" />
                    <View class="size-[3px] rounded-full bg-fg-1" />
                  </View>
                </Shimmer>
              </If>
            }>
              <ToolMark />
            </If>
          </View>
        )}
      </If>
      <View class="min-w-0 shrink flex-row items-start gap-1.5">
        <Txt size="step" weight={active() ? "medium" : "normal"} tone={verbTone()} lines={1} shrink={!props.text.object}>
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
            <Txt size="step" tone="2" lines={open() && props.revealObject ? undefined : 1} shrink>
              {object()}
            </Txt>
          )}
        </If>
        <If when={(props.text.added ?? 0) > 0 || (props.text.removed ?? 0) > 0}>
          <View class="shrink-0 flex-row gap-[5px]">
            <If when={(props.text.added ?? 0) > 0}>
              <Txt size="step" tone="success" tabular>
                {t("diff.added", { count: props.text.added ?? 0 })}
              </Txt>
            </If>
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
          <View class="mt-[5px] shrink-0">
            <Chevron open={open()} size={12} tone="4" />
          </View>
        </If>
      </View>
    </View>
  );
}

export function StepLine(props: StepLineProps) {
  const label = () => {
    const text = props.text;
    const object = [text.who, text.object].filter(Boolean).join(" ");
    const action = object ? t("step.label", { verb: text.verb, object }) : text.verb;
    return text.trailer ? joinParts([action, text.trailer]) : action;
  };
  return (
    <If when={props.onToggle} else={<Line {...props} />}>
      {(toggle) => (
        <View
          role="button"
          focusable
          class={`group self-start max-w-full cursor-pointer rounded-sm ${focusRing}`}
          testID={props.testID}
          accessibilityLabel={label()}
          accessibilityState={{ expanded: props.open === true }}
          onPress={() => toggle()()}
        >
          <Line {...props} />
        </View>
      )}
    </If>
  );
}
