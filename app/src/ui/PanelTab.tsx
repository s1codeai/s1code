import { signal, View, type ViewRef } from "nsh";
import { Button as BaseButton } from "nsh/base";
import { Icon } from "./Icon";
import type { IconName } from "./icons";
import { FileIcon } from "./FileIcon";
import { isNarrow } from "./layout";
import { menuTriggerOpen } from "./Menu";
import { Tip } from "./Tip";
import { Txt } from "./Txt";
import { focusRing } from "./styles";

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
        class={`group h-[26px] min-w-0 max-w-[160px] shrink-0 flex-row items-center gap-1.5 rounded-(--radius-row) pl-1.5 pr-2.5 transition-colors duration-100 hover:bg-surface-2 selected:bg-surface-3 ${focusRing}`}
      >
        <View class="relative size-4 shrink-0 items-center justify-center">
          <If
            when={showClose()}
            else={
              <>
                <If when={props.file} else={
                  <Icon name={props.icon} size={14} tone={props.iconTone ?? (props.selected ? "1" : "3")}
                    testID={props.iconTone === "merged" && props.testID ? `${props.testID}-merged` : undefined}
                    hoverTone={props.iconTone ? undefined : "1"} />
                }>
                  {(file) => <FileIcon path={file()} size={14} />}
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
              class="size-4 items-center justify-center rounded-(--radius-glyph) hover:bg-surface-3"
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
