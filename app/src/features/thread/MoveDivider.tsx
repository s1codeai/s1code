import { View } from "nsh";
import { t } from "nsh/i18n";
import { environmentName } from "../../shared/names";
import { openSideChat } from "../../shared/panes";
import { environmentOf, hostKey, isOnline } from "../../store/session";
import type { MoveOriginView } from "../../store/types";
import { Button } from "../../ui/Button";
import { Icon } from "../../ui/Icon";
import { Txt } from "../../ui/Txt";

export function MoveDivider(props: { from: MoveOriginView; destination?: string; testID?: string }) {
  const key = () => hostKey(props.from.envId);
  const host = () => environmentOf(key());
  const name = () => host() ? environmentName(host()) : props.from.label;
  const target = () => props.destination ? environmentOf(props.destination) : undefined;
  const open = () => openSideChat(props.from.threadId, key());
  return (
    <View testID={props.testID ?? "move-divider"} class="min-w-0 flex-row items-center gap-2">
      <View class="h-px flex-1 bg-line-1" />
      <View class="min-w-0 shrink flex-row flex-wrap items-center justify-center gap-x-2 gap-y-1">
        <Icon name="laptop" size={14} tone="3" />
        <Txt size="small" tone="3" lines={1} shrink>{t("move.from", { name: name() })}</Txt>
        <If when={target()}>{(env) => (
          <>
            <Icon name="arrow-right" size={14} tone="3" />
            <Txt size="small" weight="medium" tone="2" lines={1} shrink>{environmentName(env())}</Txt>
          </>
        )}</If>
        <If when={props.destination && props.destination !== key() && isOnline(key())}>
          <Button testID="move-original" variant="ghost" label={t("move.original")} onPress={open} />
        </If>
      </View>
      <View class="h-px flex-1 bg-line-1" />
    </View>
  );
}
