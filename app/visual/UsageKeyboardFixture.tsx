import { mount, signal, View } from "nsh";
import { Window } from "nsh/desktop";
import { t } from "nsh/i18n";
import { UsageCard } from "../src/features/usage/UsageCard";
import { InteractiveHoverCard } from "../src/ui/InteractiveHoverCard";
import { Txt } from "../src/ui/Txt";

export default function UsageKeyboardFixture() {
  const selected = signal(false);
  const focused = signal(false);
  return (
    <View class="h-full w-full items-center justify-center">
      <InteractiveHoverCard testID="keyboard-usage" label={t("usage.context")} trigger={<Txt>{t("usage.context")}</Txt>}>
        {(close, first) => (
          <View onFocusIn={() => focused.set(true)} onFocusOut={() => focused.set(false)}>
            <UsageCard
              contextRef={first}
              used={25}
              max={100}
              speed={null}
              now={0}
              onContext={() => { close(); selected.set(true); }}
              onLimits={close}
              onSpeed={close}
            />
          </View>
        )}
      </InteractiveHoverCard>
      <If when={focused()}><View testID="keyboard-usage-focused" class="size-px" /></If>
      <If when={selected()}><View testID="keyboard-usage-activated" class="size-px" /></If>
    </View>
  );
}

mount(() => <Window id="main"><UsageKeyboardFixture /></Window>);
