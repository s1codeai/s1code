import { inputModality, signal, token, untracked, View, type JSX, type ViewRef } from "nsh";
import { Button as BaseButton } from "nsh/base";
import { slow } from "../lib/reactive";
import { control } from "./control";
import { Icon } from "./Icon";
import type { IconName } from "./icons";
import { FileIcon } from "./FileIcon";
import { isNarrow } from "./layout";
import { Spinner } from "./motion";
import { AroundMenu } from "./RowHold";
import { scrollEdges } from "./scrollEdges";
import { Tip } from "./Tip";
import { Txt } from "./Txt";
import { focusRing, pressScale } from "./styles";

const labelFade = 16;

export type PanelTabProps = {
  label: string;
  icon: IconName;
  file?: string;
  mark?: JSX.Element;
  iconTone?: "2" | "3" | "success" | "destructive" | "warning" | "merged";
  closeLabel: string;
  selected: boolean;
  dragging?: boolean;
  preview?: boolean;
  badge?: "attention" | "busy" | null;
  loading?: boolean;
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
  const around = AroundMenu();
  const held = () => around?.() === true;
  const edges = scrollEdges("horizontal");
  const lit = () => props.selected || props.dragging === true;
  const loading = slow(() => props.loading === true);
  const showClose = () => !props.dragging && (hovered() || focused() || (isNarrow() && props.selected));
  const clipped = () => edges.limit() > 1;
  const cut = () => clipped() ? { maskImage: `linear-gradient(to right, ${token("ink")} ${Math.max(0, edges.size() - labelFade)}px, transparent)` } : undefined;
  const tip = () => props.tooltip ?? (clipped() ? props.label : undefined);
  return (
    <View class="min-w-0" onFocusIn={() => focused.set(untracked(inputModality) === "keyboard")} onFocusOut={() => focused.set(false)}>
      <BaseButton
        testID={props.testID}
        ref={props.buttonRef}
        selected={props.selected}
        accessibilityLabel={props.label}
        tooltip={tip() ? <Tip label={tip() ?? ""} suppressed={closeHovered() || props.dragging === true || held()} /> : undefined}
        onPress={props.onPress}
        onMouseEnter={() => hovered.set(true)}
        onMouseLeave={() => hovered.set(false)}
        class={`group w-full min-w-0 flex-row items-center gap-1.5 pl-2 pr-1 ${control[28].height} ${control[28].corner} selected:bg-surface-3 ${focusRing}`}
        classList={{ "hover:bg-surface-2": !props.selected, "bg-surface-2": (props.dragging === true || held()) && !props.selected }}
      >
        <View class="relative size-4 shrink-0 items-center justify-center">
          <If when={!loading()} else={<Spinner size={16} testID={props.testID ? `${props.testID}-loading` : undefined} />}>
            <If when={props.file || props.mark} else={
              <Icon name={props.icon} size={16} tone={props.iconTone ?? (lit() ? "1" : "3")}
                testID={props.iconTone === "merged" && props.testID ? `${props.testID}-merged` : undefined}
                hoverTone={props.iconTone ? undefined : "1"} />
            }>
              <If when={props.mark} else={<FileIcon path={props.file ?? ""} size={16} />}>{(mark) => mark()}</If>
            </If>
          </If>
          <If when={props.badge}>
            {(badge) => (
              <View
                class="absolute -right-0.5 -top-0.5 size-1.5 rounded-full"
                classList={{ "bg-focus": badge() === "attention", "bg-fg-3": badge() === "busy" }}
              />
            )}
          </If>
        </View>
        <View class="min-w-0 flex-1 flex-row overflow-hidden whitespace-nowrap" onLayout={edges.view} style={cut()}>
          <View class="shrink-0 flex-row" onLayout={edges.content}>
            <Txt size="small" tone={lit() ? "1" : "3"} hoverTone="1" italic={props.preview === true}>{props.label.replace(/[\r\n]+/g, " ")}</Txt>
          </View>
        </View>
        <If when={showClose()}>
          <BaseButton
            testID={props.testID ? `${props.testID}-close` : undefined}
            accessibilityLabel={props.closeLabel}
            tooltip={<Tip label={props.closeLabel} />}
            onMouseEnter={() => closeHovered.set(true)}
            onMouseLeave={() => closeHovered.set(false)}
            onPress={props.onClose}
            class={`shrink-0 items-center justify-center ${control[20].square} ${control[20].corner} ${focusRing} ${pressScale}`}
          >
            <Icon name="close" size={14} tone={closeHovered() ? "1" : "3"} />
          </BaseButton>
        </If>
      </BaseButton>
    </View>
  );
}
