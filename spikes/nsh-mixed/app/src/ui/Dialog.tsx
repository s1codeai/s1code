import { Text, View, type JSX } from "nsh";
import { Dialog as BaseDialog } from "nsh/base";

export type DialogProps = {
  open: boolean;
  title: string;
  onOpenChange: (open: boolean) => void;
  children?: JSX.Element;
  footer?: JSX.Element;
  testID?: string;
};

export function Dialog(props: DialogProps) {
  return (
    <BaseDialog
      testID={props.testID}
      open={props.open}
      onOpenChange={(event) => props.onOpenChange(event.open)}
      animation="fade"
      accessibilityLabel={props.title}
      class="m-auto w-[420px] gap-3 rounded-(--radius-menu) border border-line-1 bg-raised p-5 shadow-xl"
      backdropClass="bg-ink/25"
    >
      <Text class="text-[15px] leading-[22px] font-semibold text-text-1">{props.title}</Text>
      {props.children}
      <View class="flex-row justify-end gap-2 pt-2">{props.footer}</View>
    </BaseDialog>
  );
}
