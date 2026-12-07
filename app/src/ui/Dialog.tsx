import { Scroll, View, type JSX } from "nsh";
import { Dialog as BaseDialog } from "nsh/base";
import { watch } from "../lib/reactive";
import { IconButton } from "./IconButton";
import { isNarrow } from "./layout";
import { Sheet } from "./Sheet";
import { Txt } from "./Txt";
import { raised } from "./styles";

export type DialogProps = {
  open: boolean;
  title: string;
  closeLabel: string;
  testID?: string;
  children: JSX.Element;
  actions: JSX.Element;
  wrapActions?: boolean;
  onOpen: () => void;
  onOpenChange: (open: boolean) => void;
};

function Content(props: DialogProps) {
  return (
    <>
      <Scroll class="min-h-0 shrink" contentClass="gap-2 px-3 pt-2 pb-3">
        <View class="min-h-7 flex-row items-center gap-2">
          <Txt tone="3" weight="medium" grow>{props.title}</Txt>
          <IconButton icon="close" size={24} label={props.closeLabel} onPress={() => props.onOpenChange(false)} testID="dialog-close" />
        </View>
        {props.children}
      </Scroll>
      <View class="shrink-0 flex-row items-center justify-end gap-2 border-t border-line-1 px-3 py-2"
        classList={{ "flex-wrap": props.wrapActions === true }}>
        {props.actions}
      </View>
    </>
  );
}

export function Dialog(props: DialogProps) {
  let opened = false;
  watch(() => props.open, (open) => {
    if (!open) opened = false;
  });
  const onOpen = () => {
    if (opened) return;
    opened = true;
    props.onOpen();
  };
  return (
    <If
      when={isNarrow()}
      else={
        <BaseDialog
          testID={props.testID}
          open={props.open}
          animation="fade"
          role="alertdialog"
          accessibilityLabel={props.title}
          onOpen={onOpen}
          onOpenChange={(event) => props.onOpenChange(event.open)}
          class={`m-auto w-[400px] max-w-[92%] max-h-[85%] overflow-hidden rounded-(--radius-files) ${raised} shadow-sm`}
          backdropClass="bg-scrim"
        >
          <Content {...props} />
        </BaseDialog>
      }
    >
      <Sheet open={props.open} label={props.title} testID={props.testID} onOpen={onOpen} onOpenChange={props.onOpenChange}>
        <View
          class="min-h-0 shrink"
          style={{
            paddingLeft: "env(safe-area-inset-left)",
            paddingRight: "env(safe-area-inset-right)",
            paddingBottom: "env(safe-area-inset-bottom)",
          }}
        >
          <Content {...props} />
        </View>
      </Sheet>
    </If>
  );
}
