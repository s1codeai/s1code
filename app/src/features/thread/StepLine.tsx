import { View } from "nsh";
import { t } from "nsh/i18n";
import { Icon } from "../../ui/Icon";
import { Pressable } from "../../ui/Pressable";
import { Txt } from "../../ui/Txt";
import type { StepText } from "./describe";

export type StepLineProps = {
  text: StepText;
  open?: boolean;
  head?: boolean;
  testID?: string;
  onToggle?: () => void;
};

function Line(props: StepLineProps) {
  const open = () => props.open === true;
  return (
    <View class="min-h-6 max-w-full flex-row items-center gap-[7px]">
      <Txt size="body" tone={open() ? "1" : props.text.live ? "2" : "3"} pulse={props.text.live} hoverTone={open() ? undefined : "2"}>
        {props.text.verb}
      </Txt>
      <If when={props.text.who}>
        {(who) => (
          <Txt size="body" tone="2">
            {who()}
          </Txt>
        )}
      </If>
      <If when={props.text.object}>
        {(object) => (
          <Txt size="body" tone={open() ? "3" : "4"} hoverTone="3" lines={1} shrink>
            {object()}
          </Txt>
        )}
      </If>
      <If when={props.text.added != null}>
        <View class="shrink-0 flex-row gap-[5px]">
          <Txt size="body" tone="success" tabular>
            {t("diff.added", { count: props.text.added ?? 0 })}
          </Txt>
          <If when={(props.text.removed ?? 0) > 0}>
            <Txt size="body" tone="destructive" tabular>
              {t("diff.removed", { count: props.text.removed ?? 0 })}
            </Txt>
          </If>
        </View>
      </If>
      <If when={props.text.trailer}>
        {(trailer) => (
          <Txt size="body" tone={props.text.trailerTone ?? "4"} hoverTone={props.text.trailerTone === "4" ? "3" : undefined} tabular>
            {trailer()}
          </Txt>
        )}
      </If>
      <If when={props.onToggle}>
        <View
          class="shrink-0 transition-opacity duration-100"
          classList={{ "opacity-0 group-hover:opacity-100 group-focus-visible:opacity-100": !open() && props.head !== true }}
        >
          <Icon name={open() ? "chevron-down" : "chevron-right"} size={14} tone="4" />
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
          label={props.text.object ? `${props.text.verb} ${props.text.object}` : props.text.verb}
          expanded={props.open}
          onPress={() => toggle()()}
        >
          <Line {...props} />
        </Pressable>
      )}
    </If>
  );
}
