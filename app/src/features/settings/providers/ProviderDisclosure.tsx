import { effect, signal, View, type JSX } from "nsh";
import { Icon } from "../../../ui/Icon";
import { ListItem } from "../../../ui/ListItem";
import { Txt } from "../../../ui/Txt";

export function ProviderDisclosure(props: {
  title: string;
  detail?: string;
  testID?: string;
  reveal?: boolean;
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
          description={props.detail && !open() ? <Txt size="small" tone="4" lines={1}>{props.detail}</Txt> : undefined}
          trailing={<Icon name={open() ? "chevron-down" : "chevron-right"} size={14} tone="3" />}
          selected={open()}
          onPress={() => open.update((value) => !value)}
        />
      </View>
      <If when={open()}><View class="-mx-3">{props.children}</View></If>
    </View>
  );
}
