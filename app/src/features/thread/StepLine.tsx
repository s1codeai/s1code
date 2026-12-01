import { View } from "nsh";
import { t } from "nsh/i18n";
import { Icon } from "../../ui/Icon";
import { Pressable } from "../../ui/Pressable";
import { Txt } from "../../ui/Txt";
import type { StepText } from "./describe";

export type StepLineProps = {
  text: StepText;
  open?: boolean;
  nested?: boolean;
  testID?: string;
  onToggle?: () => void;
};

function Line(props: StepLineProps) {
  const open = () => props.open === true;
  return (
    <View class="max-w-full flex-row items-center gap-1.5" classList={{ "min-h-9": props.nested, "min-h-7": !props.nested }}>
      <If when={props.text.live}>
        <View class="animate-spin">
          <Icon name="loader" size={12} tone="3" />
        </View>
      </If>
      <Txt size="step" tone={open() || props.text.live ? "2" : "3"} pulse={props.text.live}>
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
          <Txt size="step" tone="2" lines={1} shrink>
            {object()}
          </Txt>
        )}
      </If>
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
          <Txt size="step" tone={props.text.trailerTone ?? "4"} tabular>
            {trailer()}
          </Txt>
        )}
      </If>
      <If when={props.onToggle}>
        <View
          class="shrink-0 transition-transform duration-150 ease-out"
          classList={{ "rotate-90": open() }}
        >
          <Icon name="chevron-right" size={12} tone="4" />
        </View>
      </If>
    </View>
  );
}

export function StepLine(props: StepLineProps) {
  return (
    <If when={props.onToggle} else={<Line {...props} />}>
      {(toggle) => (
        <Pressable
          testID={props.testID}
          label={props.text.object ? t("step.label", { verb: props.text.verb, object: props.text.object }) : props.text.verb}
          expanded={props.open}
          onPress={() => toggle()()}
        >
          <Line {...props} />
        </Pressable>
      )}
    </If>
  );
}
