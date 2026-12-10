import { View } from "nsh";
import { t } from "nsh/i18n";
import { environmentOf, LOCAL } from "../store/session";
import { Icon } from "../ui/Icon";
import { Txt } from "../ui/Txt";
import { environmentName } from "./names";

export function EnvIndicator(props: { envId: string; testID?: string; labeled?: boolean; size?: 14 | 16 }) {
  const local = () => props.envId === LOCAL;
  const connection = () => environmentOf(props.envId)?.connection;
  const name = () => environmentName(environmentOf(props.envId), props.envId);
  return (
    <View
      testID={props.testID}
      role="image"
      accessibilityLabel={t("top.environment", { name: name() })}
      class="min-w-0 shrink-0 flex-row items-center justify-center gap-1"
    >
      <Icon name={local() ? "laptop" : "cloud"} size={props.size ?? 14} tone={connection() === "online" ? "3" : "warning"} />
      <If when={props.labeled && !local()}>
        <View class="max-w-[160px]">
          <Txt size="small" tone="3" lines={1} shrink>{name()}</Txt>
        </View>
      </If>
    </View>
  );
}
