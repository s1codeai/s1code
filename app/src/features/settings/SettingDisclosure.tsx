import { View, type JSX } from "nsh";
import { watch } from "../../lib/reactive";
import { ListItem } from "../../ui/ListItem";
import { Chevron, disclosure, Reveal } from "../../ui/motion";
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
  children: JSX.Element;
}) {
  const state = disclosure(false);
  watch(() => props.targeted === true, (targeted) => {
    if (targeted) state.set(true);
  });
  return (
    <View class="mx-3 border-t border-line-1">
      <View class="-mx-2 py-1">
        <ListItem
          testID={props.testID}
          label={props.title}
          leading={props.leading}
          description={props.detail && (!state.open() || props.showDetailWhenOpen) ? <Txt size="small" tone="4" lines={1}>{props.detail}</Txt> : undefined}
          trailing={<>
            {props.status}
            <Chevron open={state.open()} size={14} />
          </>}
          selected={state.open()}
          onPress={state.toggle}
        />
      </View>
      <If when={props.keepMounted} else={<Reveal open={state.open()} animate={state.animate()} content={<View class="-mx-3">{props.children}</View>} />}>
        <View class="-mx-3" classList={{ hidden: !state.open() }}>{props.children}</View>
      </If>
    </View>
  );
}
