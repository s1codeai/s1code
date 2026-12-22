import { signal, View, type ViewRef } from "nsh";
import { Button as BaseButton } from "nsh/base";
import { control } from "./control";
import { Icon } from "./Icon";
import type { IconName } from "./icons";
import { FileIcon } from "./FileIcon";
import { isNarrow } from "./layout";
import { menuTriggerOpen } from "./Menu";
import { Tip } from "./Tip";
import { Txt } from "./Txt";
import { focusRing, pressScale } from "./styles";

export type PanelTabProps = {
  label: string;
  icon: IconName;
  file?: string;
  iconTone?: "2" | "3" | "success" | "destructive" | "warning" | "merged";
  closeLabel: string;
  selected: boolean;
  preview?: boolean;
  badge?: "attention" | "busy" | null;
  tooltip?: string;
  testID?: string;
  buttonRef?: (view: ViewRef) => void;
  onPress: () => void;
  onClose: () => void;
};

export function PanelTab(props: PanelTabProps) {
  const hovered = signal(false);
  const focused = signal(false);
  const closeHovered = signal(false);
  const showClose = () => hovered() || focused() || isNarrow();
  return (
    <View class="min-w-0 shrink-0" onFocusIn={() => focused.set(true)} onFocusOut={() => focused.set(false)}>
      <BaseButton
        testID={props.testID}
        ref={props.buttonRef}
        selected={props.selected}
        accessibilityLabel={props.label}
        tooltip={props.tooltip ? <Tip label={props.tooltip} suppressed={closeHovered() || menuTriggerOpen()} /> : undefined}
        onPress={props.onPress}
        onMouseEnter={() => hovered.set(true)}
        onMouseLeave={() => hovered.set(false)}
        class={`group min-w-0 max-w-[160px] shrink-0 flex-row items-center gap-1.5 pl-2 pr-2.5 ${control[28].height} ${control[28].corner} hover:bg-surface-2 selected:bg-surface-3 ${focusRing}`}
      >
        <View class="relative size-4 shrink-0 items-center justify-center">
          <If
            when={showClose()}
            else={
              <>
                <If when={props.file} else={
                  <Icon name={props.icon} size={16} tone={props.iconTone ?? (props.selected ? "1" : "3")}
                    testID={props.iconTone === "merged" && props.testID ? `${props.testID}-merged` : undefined}
                    hoverTone={props.iconTone ? undefined : "1"} />
                }>
                  {(file) => <FileIcon path={file()} size={16} />}
                </If>
                <If when={props.badge}>
                  {(badge) => (
                    <View
                      class="absolute -right-0.5 -top-0.5 size-1.5 rounded-full"
                      classList={{ "bg-focus": badge() === "attention", "bg-fg-3": badge() === "busy" }}
                    />
                  )}
                </If>
              </>
            }
          >
            <BaseButton
              testID={props.testID ? `${props.testID}-close` : undefined}
              accessibilityLabel={props.closeLabel}
              tooltip={props.closeLabel ? <Tip label={props.closeLabel} /> : undefined}
              onMouseEnter={() => closeHovered.set(true)}
              onMouseLeave={() => closeHovered.set(false)}
              onPress={props.onClose}
              class={`-m-0.5 items-center justify-center hover:bg-surface-3 ${control[20].square} ${control[20].corner} ${pressScale}`}
            >
              <Icon name="close" size={12} tone="2" />
            </BaseButton>
          </If>
        </View>
        <Txt size="small" tone={props.selected ? "1" : "3"} hoverTone="1" lines={1} shrink italic={props.preview === true}>
          {props.label}
        </Txt>
      </BaseButton>
    </View>
  );
}
