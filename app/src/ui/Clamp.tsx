import { signal, token, View, type JSX } from "nsh";
import { t } from "nsh/i18n";
import { watch } from "../lib/reactive";
import { Button } from "./Button";
import { Icon } from "./Icon";
import { glide, turn } from "./motion";

export function Clamp(props: { limit: number; slack?: number; identity: string; testID: string; children: JSX.Element }) {
  const natural = signal(0);
  const open = signal(false);
  watch(() => props.identity, () => open.set(false));
  const long = () => natural() > props.limit + (props.slack ?? 80);
  const clipped = () => long() && !open();
  const flow = glide(open, () => props.identity, 180);
  return (
    <View class="min-w-0 gap-1">
      <View ref={flow} class="min-w-0 overflow-hidden" style={{
        maxHeight: clipped() ? props.limit : undefined,
        maskImage: clipped() ? `linear-gradient(to bottom, ${token("ink")} 72%, transparent)` : undefined,
      }}>
        <View class="min-w-0 shrink-0" onLayout={({ bounds }) => natural.set(bounds.size.height)}>{props.children}</View>
      </View>
      <If when={long()}>
        <View class="-ml-2 items-start">
          <Button size="small" label={open() ? t("pr.showLess") : t("pr.readMore")} labels={[t("pr.showLess"), t("pr.readMore")]} testID={props.testID}
            trailing={<View class={turn} classList={{ "rotate-180": open() }}><Icon name="chevron-down" size={12} tone="3" /></View>} onPress={() => open.update((value) => !value)} />
        </View>
      </If>
    </View>
  );
}
