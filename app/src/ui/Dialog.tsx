import { View, type JSX } from "nsh";
import { Dialog as BaseDialog } from "nsh/base";
import { IconButton } from "./IconButton";
import { isNarrow } from "./layout";
import { Sheet } from "./Sheet";
import { Txt } from "./Txt";

export type DialogProps = {
  open: boolean;
  title: string;
  closeLabel: string;
  aside?: string;
  wide?: boolean;
  testID?: string;
  children?: JSX.Element;
  onOpenChange: (open: boolean) => void;
};

function Header(props: { title: string; aside?: string; closeLabel: string; onClose: () => void }) {
  return (
    <View class="flex-row items-center gap-2 pb-2.5 pl-1.5">
      <Txt size="title" weight="semibold">
        {props.title}
      </Txt>
      <If when={props.aside}>{(aside) => <Txt tone="3" grow lines={1}>{aside()}</Txt>}</If>
      <View class="flex-1" />
      <IconButton icon="close" label={props.closeLabel} onPress={props.onClose} testID="dialog-close" />
    </View>
  );
}

export function Dialog(props: DialogProps) {
  const header = () => (
    <Header title={props.title} aside={props.aside} closeLabel={props.closeLabel} onClose={() => props.onOpenChange(false)} />
  );
  return (
    <If
      when={isNarrow()}
      else={
        <BaseDialog
          testID={props.testID}
          open={props.open}
          animation="fade"
          accessibilityLabel={props.title}
          onOpenChange={(event) => props.onOpenChange(event.open)}
          class={
            props.wide
              ? "m-auto w-[540px] max-w-[92%] max-h-[85%] rounded-(--radius-menu) border border-line-1 bg-raised p-3 shadow-xl"
              : "m-auto w-[440px] max-w-[92%] max-h-[85%] rounded-(--radius-menu) border border-line-1 bg-raised p-4 shadow-xl"
          }
          backdropClass="bg-scrim"
        >
          {header()}
          {props.children}
        </BaseDialog>
      }
    >
      <Sheet open={props.open} label={props.title} testID={props.testID} onOpenChange={props.onOpenChange}>
        <View class="px-3">
          {header()}
          {props.children}
        </View>
      </Sheet>
    </If>
  );
}
