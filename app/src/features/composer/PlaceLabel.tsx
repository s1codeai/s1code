import { View, type JSX } from "nsh";
import { EnvIndicator } from "../../shared/EnvIndicator";
import { Icon } from "../../ui/Icon";
import { contextTriggerFrame } from "../../ui/Menu";
import { CapsuleControls } from "../../ui/styles";
import { Txt } from "../../ui/Txt";

export function PlaceContent(props: { envId: string; name: string; scratch: boolean }) {
  return (
    <>
      <If when={props.scratch} else={<EnvIndicator envId={props.envId} />}>
        <Icon name="chat" size={14} tone="3" />
      </If>
      <Txt size="small" tone="3" lines={1} shrink middle>{props.name}</Txt>
    </>
  );
}

export function PlaceLabel(props: { envId: string; name: string; scratch: boolean; testID?: string }) {
  const capsule = CapsuleControls();
  return (
    <View class={placeSlot}>
      <View testID={props.testID} class={contextTriggerFrame(capsule)}>
        <PlaceContent envId={props.envId} name={props.name} scratch={props.scratch} />
      </View>
    </View>
  );
}

export const placeSlot = "min-w-0 max-w-[40%] shrink-0 flex-row";

export const BranchSlot = (props: { children: JSX.Element }) => <View class="min-w-0 max-w-[60%] shrink flex-row items-center">{props.children}</View>;
