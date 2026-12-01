import { View } from "nsh";
import { t } from "nsh/i18n";
import { environmentOf, type Connection, type EnvironmentKind } from "../../store/client";
import { Icon } from "../../ui/Icon";
import type { IconName } from "../../ui/icons";
import { isWide } from "../../ui/layout";
import { Pressable } from "../../ui/Pressable";
import { Tip } from "../../ui/Tip";
import { Txt } from "../../ui/Txt";
import { environmentName } from "../shell/names";
import { openSettings } from "../shell/state";

const kindIcons: Record<EnvironmentKind, IconName> = {
  local: "laptop",
};

const connectionNotes: Record<Connection, () => string | undefined> = {
  online: () => undefined,
  connecting: () => t("connection.connecting"),
  offline: () => t("connection.offline"),
};

export function EnvIndicator(props: { envId: string }) {
  const env = () => environmentOf(props.envId);
  const name = () => environmentName(env());
  const note = () => {
    const current = env();
    return current ? connectionNotes[current.connection]() : undefined;
  };
  const tone = () => (note() === undefined ? "3" : "warning");
  return (
    <Pressable
      testID="thread-env"
      label={t("top.environment", { name: name() })}
      shape="chip"
      tooltip={<Tip label={t("top.environment", { name: name() })} detail={note()} placement="bottom" />}
      onPress={() => openSettings("environment")}
    >
      <View class="flex-row items-center gap-1.5">
        <Icon name={kindIcons[env()?.kind ?? "local"]} size={14} tone={tone()} />
        <If when={isWide()}>
          <Txt size="small" tone={tone()} lines={1} testID="thread-env-name">
            {name()}
          </Txt>
        </If>
      </View>
    </Pressable>
  );
}
