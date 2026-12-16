import { View } from "nsh";
import { ToolMark } from "../../ui/AppMark";
import { t } from "nsh/i18n";
import { joinParts } from "../../i18n/format";
import { Icon } from "../../ui/Icon";
import type { IconName } from "../../ui/icons";
import { Txt } from "../../ui/Txt";
import { Chevron, Shimmer } from "../../ui/motion";
import type { StepText } from "./describe";
import { focusRing, referenceHover, type Tone } from "../../ui/styles";

export type StepLineProps = {
  text: StepText;
  active?: boolean;
  disclosure?: boolean;
  open?: boolean;
  icon?: IconName;
  testID?: string;
  onToggle?: () => void;
};

const oneLine = (text: string) => text.replace(/\s+/g, " ").trim();

function verbTone(text: StepText, live: boolean): Tone {
  if (text.waiting) return "warning";
  return live ? "2" : "3";
}

function Label(props: { text: StepText; live: boolean }) {
  return (
    <View class="min-w-0 flex-row items-center gap-1.5" classList={{ "shrink-0": !!props.text.summary, shrink: !props.text.summary }}>
      <Txt size="step" tone={verbTone(props.text, props.live)} lines={1} shrink={!props.text.object}>
        {props.text.verb}
      </Txt>
      <If when={props.text.who}>
        {(who) => (
          <Txt size="step" tone="2" lines={1} shrink middle>
            {who()}
          </Txt>
        )}
      </If>
      <If when={props.text.object}>
        {(object) => (
          <Txt size="step" tone="2" lines={1} shrink middle={props.text.path}>
            {oneLine(object())}
          </Txt>
        )}
      </If>
    </View>
  );
}

function Line(props: StepLineProps) {
  const open = () => props.open === true;
  const live = () => props.active === true && props.text.live;
  const iconTone = () => (props.text.waiting ? "warning" : "3");
  return (
    <View testID={props.onToggle ? undefined : props.testID} class="max-w-full flex-row items-center gap-2 py-px">
      <If when={props.icon}>
        {(icon) => (
          <View class="h-[22px] w-6 shrink-0 items-center justify-center">
            <If when={props.text.mark === "s1"} else={
              <Icon name={icon()} size={16} tone={iconTone()} hoverTone={props.onToggle && !props.text.waiting ? "reference" : undefined} />
            }>
              <ToolMark />
            </If>
          </View>
        )}
      </If>
      <View class="min-w-0 shrink flex-row items-center gap-1.5">
        <If when={live()} else={<Label text={props.text} live={false} />}>
          <Shimmer active value={props.text.verb} class="min-w-0 shrink">
            <Label text={props.text} live />
          </Shimmer>
        </If>
        <If when={props.text.summary}>
          {(summary) => (
            <View class="hidden min-w-0 shrink @[520px]:flex">
              <Txt size="step" tone="3" lines={1} shrink>{t("list.dot")} {oneLine(summary())}</Txt>
            </View>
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
            <Txt size="step" tone={props.text.trailerTone === "destructive" || props.text.trailerTone === "warning" ? props.text.trailerTone : "4"} lines={1} tabular>
              {trailer()}
            </Txt>
          )}
        </If>
        <If when={props.text.duration}>
          {(duration) => (
            <View class="hidden shrink-0 @[450px]:flex">
              <Txt size="step" tone="4" lines={1} tabular>{duration()}</Txt>
            </View>
          )}
        </If>
        <If when={props.onToggle}>
          <View class="shrink-0" classList={{ "@[640px]:opacity-0 group-hover:opacity-100 group-focus:opacity-100": !open() && !props.disclosure }}>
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
    const object = oneLine([text.who, text.object].filter(Boolean).join(" "));
    const action = object ? t("step.label", { verb: text.verb, object }) : text.verb;
    return joinParts([action, text.trailer, text.duration, text.summary].filter((part): part is string => !!part));
  };
  return (
    <If when={props.onToggle} else={<Line {...props} />}>
      {(toggle) => (
        <View
          role="button"
          focusable
          class={`group self-start max-w-full cursor-pointer rounded-(--radius-glyph) ${referenceHover} ${focusRing}`}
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
