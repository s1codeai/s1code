import { View, type JSX } from "nsh";
import { Sheet as BaseSheet } from "nsh/base";
import { ownInput } from "../lib/input";
import { corner } from "./control";
import { FreshRow } from "./ControlRow";
import { DialogNotices } from "./TopNotice";

export type SheetProps = {
  open: boolean;
  side?: "bottom" | "left";
  label: string;
  sticky?: boolean;
  testID?: string;
  children?: JSX.Element;
  onOpen?: () => void;
  onOpenChange: (open: boolean) => void;
};

export function Sheet(props: SheetProps) {
  const side = () => props.side ?? "bottom";
  return (
    <BaseSheet
      open={props.open}
      side={side()}
      accessibilityLabel={props.label}
      closeOnBackdropPress={props.sticky !== true}
      closeOnSwipe={side() === "bottom" && props.sticky !== true}
      grabber={side() === "bottom"}
      grabberClass="mx-auto mt-2 mb-1 h-1 w-[34px] rounded-full bg-line-2"
      onOpen={props.onOpen}
      onOpenChange={(event: { open: boolean }) => props.onOpenChange(event.open)}
      backdropClass="bg-scrim"
      popupStyle={side() === "left" ? {
        paddingTop: "env(safe-area-inset-top)",
        paddingBottom: "env(safe-area-inset-bottom)",
        paddingLeft: "env(safe-area-inset-left)",
      } : undefined}
      popupClass={
        side() === "bottom"
          ? `max-h-[80%] ${corner.sheet} border-t border-line-1 bg-raised pb-4 shadow-xl`
          : "h-full w-[84%] max-w-[300px] bg-sidebar shadow-xl"
      }
    >
      <View testID={props.testID} class="min-h-0 flex-col" classList={{ "flex-1 h-full": side() === "left", "shrink": side() === "bottom" }} {...ownInput}>
        <FreshRow>{props.children}</FreshRow>
      </View>
      <If when={props.open}><DialogNotices /></If>
    </BaseSheet>
  );
}
