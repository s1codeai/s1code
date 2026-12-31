import { View, type JSX } from "nsh";
import { watch } from "../../lib/reactive";
import { Chevron, disclosure, Reveal } from "../../ui/motion";
import { SettingRow } from "../../ui/Setting";
import { Txt } from "../../ui/Txt";

export function SettingDisclosure(props: {
  title: string;
  detail?: string;
  leading?: JSX.Element;
  status?: JSX.Element;
  showDetailWhenOpen?: boolean;
  testID?: string;
  targeted?: boolean;
  keepMounted?: boolean;
  dense?: boolean;
  children: JSX.Element;
}) {
  const state = disclosure(false);
  watch(() => props.targeted === true, (targeted) => {
    if (targeted) state.set(true);
  });
  return (
    <View>
      <SettingRow
        testID={props.testID}
        title={props.title}
        leading={props.leading}
        dense={props.dense !== false}
        detail={props.detail && (!state.open() || props.showDetailWhenOpen) ? <Txt size="small" tone="4" lines={1}>{props.detail}</Txt> : undefined}
        expanded={state.open()}
        onPress={state.toggle}
      >
        {props.status}
        <Chevron open={state.open()} size={16} tone="4" />
      </SettingRow>
      <If when={props.keepMounted} else={<Reveal open={state.open()} content={<View>{props.children}</View>} />}>
        <View classList={{ hidden: !state.open() }}>{props.children}</View>
      </If>
    </View>
  );
}
