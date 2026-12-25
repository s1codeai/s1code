import { cleanup, computed, Image, signal, untracked, View } from "nsh";
import { Button as BaseButton } from "nsh/base";
import { watch } from "../lib/reactive";
import { pending } from "../lib/timers";
import { corner } from "./control";
import { FailureMark, failureSlot, pressing } from "./failure";
import { icons } from "./icons";
import { motionEnabled, Spinner } from "./motion";
import { focusRing } from "./styles";
import { Txt } from "./Txt";

const TRAVEL = 3;

export function ReturnKey(props: {
  label: string;
  busy?: boolean;
  down?: boolean;
  instant?: boolean;
  testID?: string;
  pressRef?: (press: (() => void) | undefined) => void;
  onPress: () => void;
}) {
  const shown = signal(0);
  const timer = pending();
  const slot = failureSlot();
  const press = () => pressing(slot, props.onPress);
  props.pressRef?.(press);
  cleanup(() => props.pressRef?.(undefined));
  const label = computed(() => props.label);
  watch(label, (text) => {
    const total = [...text].length;
    timer.cancel();
    slot.clear();
    if (untracked(() => props.instant === true) || !untracked(motionEnabled)) {
      shown.set(total);
      return;
    }
    shown.set(0);
    const step = Math.min(36, 420 / Math.max(1, total));
    const type = () => {
      shown.update((count) => count + 1);
      if (untracked(shown) < total) timer.after(step, type);
    };
    timer.after(160, type);
  });
  const chars = () => [...props.label];
  const typed = () => chars().slice(0, shown()).join("");
  const sunk = () => props.busy === true || props.down === true;
  return (
    <BaseButton
      testID={props.testID}
      accessibilityLabel={props.label}
      accessibilityDescription={slot.text()}
      busy={props.busy}
      disabled={props.busy}
      onPress={press}
      class={`group -ml-1.5 h-[46px] shrink-0 flex-row items-center gap-[13px] pl-1.5 pr-2.5 ${corner.card} ${focusRing}`}
    >
      <View class="relative h-[35px] w-[46px] shrink-0">
        <View class={`absolute inset-x-0 bottom-0 top-[3px] bg-key-lip ${corner.box}`} classList={{ "opacity-0": props.busy === true }} />
        <View
          class={`absolute inset-x-0 top-0 h-8 items-center justify-center transition-transform duration-75 ease-out ${corner.box}`}
          classList={{
            "bg-key group-hover:opacity-90 group-active:translate-y-[3px]": props.busy !== true,
            "bg-surface-3": props.busy === true,
          }}
          style={sunk() ? { translate: [0, TRAVEL] } : undefined}
        >
          <If when={props.busy} else={<Image src={icons["return-key"]} class="size-4 tint-on-ink" />}>
            <Spinner />
          </If>
        </View>
      </View>
      <View class="relative shrink-0">
        <View class="opacity-0"><Txt size="heading" weight="semibold" lines={1}>{props.label}</Txt></View>
        <View class="absolute inset-0 flex-row items-center">
          <Txt size="heading" weight="semibold" tone={props.busy ? "3" : "1"} lines={1}>{typed()}</Txt>
        </View>
      </View>
      <FailureMark slot={slot} />
    </BaseButton>
  );
}
