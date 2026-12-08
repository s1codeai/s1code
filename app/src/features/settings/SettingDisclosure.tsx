import { effect, signal, View, type JSX } from "nsh";
import { Icon } from "../../ui/Icon";
import { ListItem } from "../../ui/ListItem";
import { Txt } from "../../ui/Txt";

export function SettingDisclosure(props: {
  title: string;
  detail?: string;
  leading?: JSX.Element;
  status?: JSX.Element;
  showDetailWhenOpen?: boolean;
  testID?: string;
  reveal?: boolean;
  keepMounted?: boolean;
  children: JSX.Element;
}) {
  const open = signal(false);
  effect(() => {
    if (props.reveal) open.set(true);
  });
  return (
    <View class="mx-3 border-t border-line-1">
      <View class="-mx-2 py-1">
        <ListItem
          testID={props.testID}
          label={props.title}
          leading={props.leading}
          description={props.detail && (!open() || props.showDetailWhenOpen) ? <Txt size="small" tone="4" lines={1}>{props.detail}</Txt> : undefined}
          trailing={<>
            {props.status}
            <Icon name={open() ? "chevron-down" : "chevron-right"} size={14} tone="3" />
          </>}
          selected={open()}
          onPress={() => open.update((value) => !value)}
        />
      </View>
      <If when={open() || props.keepMounted}>
        <View class="-mx-3" classList={{ hidden: !open() }}>{props.children}</View>
      </If>
    </View>
  );
}
