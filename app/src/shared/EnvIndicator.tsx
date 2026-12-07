import { View } from "nsh";
import { t } from "nsh/i18n";
import { environmentOf, LOCAL } from "../store/session";
import { environmentName } from "./names";
import { Icon } from "../ui/Icon";

export function EnvIndicator(props: { envId: string; testID?: string }) {
  const local = () => props.envId === LOCAL;
  const connection = () => environmentOf(props.envId)?.connection;
  return (
    <View
      testID={props.testID}
      role="image"
      accessibilityLabel={t("top.environment", { name: environmentName(environmentOf(props.envId)) })}
      class="shrink-0 items-center justify-center"
    >
      <Icon name={local() ? "laptop" : "cloud"} size={14} tone={connection() === "online" ? "3" : "warning"} />
    </View>
  );
}
