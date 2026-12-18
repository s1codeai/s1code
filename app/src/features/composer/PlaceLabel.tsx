import { View, type JSX } from "nsh";
import { t } from "nsh/i18n";
import { environmentOf, LOCAL } from "../../store/session";
import { EnvIndicator } from "../../shared/EnvIndicator";
import { environmentName } from "../../shared/names";
import { Icon } from "../../ui/Icon";
import { contextTriggerFrame } from "../../ui/Menu";
import { CapsuleControls } from "../../ui/styles";
import { Txt } from "../../ui/Txt";

export function placeLabel(envId: string, name: string): string {
  return envId === LOCAL ? name : t("new.placeOn", { name, env: environmentName(environmentOf(envId), envId) });
}

export function PlaceContent(props: { envId: string; name: string; scratch: boolean }) {
  return (
    <>
      <If when={props.scratch} else={<EnvIndicator envId={props.envId} />}>
        <Icon name="chat" size={14} tone="3" />
      </If>
      <Txt size="small" tone="3" lines={1} shrink middle>{placeLabel(props.envId, props.name)}</Txt>
    </>
  );
}

export function PlaceLabel(props: { envId: string; name: string; scratch: boolean; testID?: string }) {
  const capsule = CapsuleControls();
  return (
    <View testID={props.testID} class={contextTriggerFrame(capsule)}>
      <PlaceContent envId={props.envId} name={props.name} scratch={props.scratch} />
    </View>
  );
}

export const StatusDivider = () => <View class="mx-0.5 h-3.5 w-px shrink-0 bg-line-2" />;

export const BranchSlot = (props: { children: JSX.Element }) => <View class="min-w-0 max-w-[60%] shrink-0 flex-row items-center">{props.children}</View>;
