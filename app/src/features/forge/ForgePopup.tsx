import type { JSX } from "nsh";
import { Button } from "../../ui/Button";
import { Popover } from "../../ui/Popover";
import { Sheet } from "../../ui/Sheet";
import type { IconName } from "../../ui/icons";
import { isNarrow, type PanelSize } from "../../ui/layout";

export function ForgePopup(props: {
  label: string;
  icon: IconName;
  testID: string;
  iconOnly?: boolean;
  size: PanelSize;
  children: JSX.Element;
  open: boolean;
  selected?: boolean;
  trailing?: JSX.Element;
  onOpenChange: (open: boolean) => void;
}) {
  const trigger = (press?: () => void) => <Button
    label={props.iconOnly ? "" : props.label} accessibilityLabel={props.label}
    icon={props.icon} trailing={props.trailing} variant={props.iconOnly ? "ghost" : "outline"}
    selected={props.selected ?? props.open} testID={props.testID} onPress={press} />;
  return <If when={isNarrow()} else={
    <Popover open={props.open} trigger={trigger()} align="end" size={props.size} onOpenChange={props.onOpenChange}>
      {props.children}
    </Popover>
  }>
    {trigger(() => props.onOpenChange(true))}
    <Sheet open={props.open} label={props.label} onOpenChange={props.onOpenChange}>
      {props.children}
    </Sheet>
  </If>;
}
