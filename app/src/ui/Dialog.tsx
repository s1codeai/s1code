import { Scroll, View, type JSX } from "nsh";
import { Dialog as BaseDialog } from "nsh/base";
import { IconButton } from "./IconButton";
import { isNarrow } from "./layout";
import { Sheet } from "./Sheet";
import { Txt } from "./Txt";

export type DialogProps = {
  open: boolean;
  title: string;
  closeLabel: string;
  wide?: boolean;
  testID?: string;
  children: JSX.Element;
  actions?: JSX.Element;
  onOpen?: () => void;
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
      <If when={props.actions}>
        {(actions) => (
          <View class="shrink-0 flex-row items-center justify-end gap-2 border-t border-line-1 px-3 py-2">
            {actions()}
          </View>
        )}
      </If>
    </>
  );
}

export function Dialog(props: DialogProps) {
  return (
    <If
      when={isNarrow()}
      else={
        <BaseDialog
          testID={props.testID}
          open={props.open}
          animation="fade"
          role={props.actions ? "alertdialog" : "dialog"}
          accessibilityLabel={props.title}
          onOpen={props.onOpen}
          onOpenChange={(event) => props.onOpenChange(event.open)}
          class={
            props.wide
              ? "m-auto w-[540px] max-w-[92%] max-h-[85%] overflow-hidden rounded-(--radius-files) border border-line-1 bg-raised shadow-sm"
              : "m-auto w-[400px] max-w-[92%] max-h-[85%] overflow-hidden rounded-(--radius-files) border border-line-1 bg-raised shadow-sm"
          }
          backdropClass="bg-scrim"
        >
          <Content {...props} />
        </BaseDialog>
      }
    >
      <Sheet open={props.open} label={props.title} testID={props.testID} onOpen={props.onOpen} onOpenChange={props.onOpenChange}>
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
