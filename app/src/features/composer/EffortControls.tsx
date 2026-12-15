import { Canvas, signal, token, View } from "nsh";
import { t } from "nsh/i18n";
import { tierLabel } from "../../shared/models";
import type { ModelView } from "../../store/types";
import { Icon } from "../../ui/Icon";
import { materialAccent } from "../../ui/Material";
import { animatedValue, loopedValue, Pop, Swap } from "../../ui/motion";
import { Pressable } from "../../ui/Pressable";
import { Tip } from "../../ui/Tip";
import { Txt } from "../../ui/Txt";

export const fastTiers = (model: ModelView | undefined) => model?.serviceTiers.filter((tier) => tier.id !== "default") ?? [];

export const fastTier = (model: ModelView | undefined, id: string | undefined) => {
  const tier = fastTiers(model).find((entry) => entry.id === id);
  return tier && tierLabel(tier.id, tier.name);
};

export function SpeedButton(props: { model?: ModelView; kind?: string; tier: string; disabled: boolean; onChoose: (tier: string) => void }) {
  const tiers = () => fastTiers(props.model);
  const index = () => tiers().findIndex((tier) => tier.id === props.tier) + 1;
  const value = () => fastTier(props.model, props.tier) ?? t("picker.standard");
  const color = () => index() > 0 ? materialAccent(props.kind) : undefined;
  return (
    <Pressable
      testID="picker-speed"
      shape="emote"
      label={[t("picker.speed"), value()].join(", ")}
      selected={index() > 0}
      disabled={props.disabled || !tiers().length}
      tooltip={<Tip label={t("picker.speed")} detail={tiers().length ? value() : t("picker.noFast")} placement="top" />}
      onPress={() => props.onChoose(tiers()[index()]?.id ?? "default")}
    >
      <Swap value={index()}>
        <View class="flex-row items-center">
          <Icon name="zap" size={16} tone="3" hoverTone="1" color={color()} />
          <If when={index() > 1}><View class="-ml-2.5"><Icon name="zap" size={16} color={color()} /></View></If>
        </View>
      </Swap>
    </Pressable>
  );
}

export function ResetButton(props: { disabled: boolean; onPress: () => void }) {
  const turns = signal(0);
  const turn = animatedValue(() => turns(), undefined, "smooth");
  return (
    <Pressable
      testID="picker-reset"
      shape="emote"
      label={t("picker.reset")}
      disabled={props.disabled}
      tooltip={<Tip label={t("picker.reset")} placement="top" />}
      onPress={() => {
        turns.set(turns() + 1);
        props.onPress();
      }}
    >
      <View style={{ transform: [{ rotate: turn.interpolate({ inputRange: [0, 1], outputRange: ["0deg", "-360deg"], extrapolate: "extend" }) }] }}>
        <Icon name="reset" size={16} tone="3" hoverTone="1" />
      </View>
    </Pressable>
  );
}

function RunningLoop() {
  const dash = loopedValue(() => true, -16, 1000);
  return (
    <Canvas class="size-[18px]" draw={(cx, size) => {
      const unit = size.width / 16;
      const radius = 2.64 * unit;
      const near = 6.133 * unit;
      const far = 9.867 * unit;
      const middle = 8 * unit;
      const reach = 3.734 * unit;
      const quarter = Math.PI / 4;
      cx.strokeStyle = token("material-ink");
      cx.lineWidth = 1.25 * unit;
      cx.lineCap = "round";
      cx.setLineDash([5 * unit, 3 * unit]);
      cx.lineDashOffset = dash.mul(unit);
      cx.beginPath();
      cx.moveTo(near, near);
      cx.lineTo(far, far);
      cx.arc(middle + reach, middle, radius, 3 * quarter, -3 * quarter, true);
      cx.lineTo(near, far);
      cx.arc(middle - reach, middle, radius, quarter, 7 * quarter);
      cx.stroke();
    }} />
  );
}

export function PersistentButton(props: { on: boolean; kind?: string; disabled: boolean; description: string; onPress: () => void }) {
  return (
    <Pop class="ml-2 size-7 shrink-0">
      <View class="pointer-events-none absolute -inset-1 rounded-full transition-opacity duration-200" classList={{ "opacity-0": !props.on, "opacity-30": props.on }}
        style={{ backgroundColor: materialAccent(props.kind) }} />
      <Pressable
        testID="picker-persistent"
        shape="knob"
        label={t("effort.persistent")}
        selected={props.on}
        disabled={props.disabled}
        tooltip={<Tip label={t("effort.persistent")} detail={props.description || t("picker.persistentHint")} placement="top" />}
        onPress={props.onPress}
      >
        <If when={props.on} else={<Icon name="persistent" size={18} tone="3" hoverTone="1" />}><RunningLoop /></If>
      </Pressable>
    </Pop>
  );
}

export function LevelTitle(props: { text: string; kind?: string; energy: number; quiet: boolean; description: string }) {
  const heat = animatedValue(() => props.quiet ? 0 : Math.min(1, Math.max(0, (props.energy - 0.12) * 1.35)));
  const color = () => heat.interpolate({ inputRange: [0, 1], outputRange: [token("fg-3"), materialAccent(props.kind)] });
  return (
    <View class="absolute inset-x-[60px] inset-y-0 items-center justify-center">
      <Swap value={props.text} kind="rise">
        <View testID="picker-level" tooltip={<Tip label={props.text} detail={props.description} suppressed={!props.description} maxWidth={420} placement="top" />}>
          <Txt size={props.quiet ? "ui" : "level"} weight={props.quiet ? "normal" : "semibold"} color={color()} lines={1}>{props.text}</Txt>
        </View>
      </Swap>
    </View>
  );
}
