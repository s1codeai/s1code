import { mount, signal, View } from "nsh";
import { Window } from "nsh/desktop";
import { t } from "nsh/i18n";
import { InteractiveHoverCard } from "../src/ui/InteractiveHoverCard";
import { Pressable } from "../src/ui/Pressable";
import { Txt } from "../src/ui/Txt";

export default function HoverCardKeyboardFixture() {
  const selected = signal(false);
  const focused = signal(false);
  return (
    <View class="h-full w-full items-center justify-center">
      <InteractiveHoverCard testID="keyboard-card" label={t("usage.context")} size="small" trigger={<Txt>{t("usage.context")}</Txt>}>
        {(close, first) => (
          <View class="p-1" onFocusIn={() => focused.set(true)} onFocusOut={() => focused.set(false)}>
            <Pressable shape="row" label={t("usage.context")} testID="keyboard-card-action" buttonRef={first}
              onPress={() => { close(); selected.set(true); }}>
              <View class="px-1.5 py-1"><Txt size="small">{t("usage.context")}</Txt></View>
            </Pressable>
          </View>
        )}
      </InteractiveHoverCard>
      <If when={focused()}><View testID="keyboard-card-focused" class="size-px" /></If>
      <If when={selected()}><View testID="keyboard-card-activated" class="size-px" /></If>
    </View>
  );
}

mount(() => <Window id="main"><HoverCardKeyboardFixture /></Window>);
