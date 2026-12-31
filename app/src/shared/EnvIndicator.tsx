import { View } from "nsh";
import { t } from "nsh/i18n";
import { environmentOf, isInterrupted, LOCAL } from "../store/session";
import { Icon } from "../ui/Icon";
import { Tip } from "../ui/Tip";
import { Txt } from "../ui/Txt";
import { connectionDetail } from "./connection";
import { environmentName } from "./names";

export const environmentTrouble = (envId: string) => isInterrupted(envId) ? connectionDetail(environmentOf(envId)) : undefined;

export const troubleTip = (envId: string) => {
  const trouble = environmentTrouble(envId);
  return trouble ? <Tip label={environmentName(environmentOf(envId), envId)} detail={trouble} /> : undefined;
};

export const environmentLabel = (envId: string) => t("top.environment", { name: environmentName(environmentOf(envId), envId) });

export function EnvIndicator(props: { envId: string; testID?: string; labeled?: boolean; tip?: boolean; size?: 14 | 16 }) {
  const local = () => props.envId === LOCAL;
  const name = () => environmentName(environmentOf(props.envId), props.envId);
  const trouble = () => environmentTrouble(props.envId);
  return (
    <View
      testID={props.testID}
      role="image"
      accessibilityLabel={environmentLabel(props.envId)}
      accessibilityDescription={trouble()}
      tooltip={props.tip ? troubleTip(props.envId) : undefined}
      class="min-w-0 shrink-0 flex-row items-center justify-center gap-1"
    >
      <Icon name={local() ? "laptop" : "cloud"} size={props.size ?? 14} tone={trouble() ? "warning" : "3"} />
      <If when={props.labeled && !local()}>
        <View class="max-w-40">
          <Txt size="small" tone="3" lines={1} shrink>{name()}</Txt>
        </View>
      </If>
    </View>
  );
}
