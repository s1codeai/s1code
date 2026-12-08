import { Scroll, View, type JSX } from "nsh";
import { Dialog as BaseDialog } from "nsh/base";
import { watch } from "../lib/reactive";
import { IconButton } from "./IconButton";
import { isNarrow } from "./layout";
import { Sheet } from "./Sheet";
import { Txt } from "./Txt";
import { raised } from "./styles";

export type DialogSize = "default" | "wide";

export type DialogProps = {
  open: boolean;
  title: string;
  description?: string;
  header?: JSX.Element;
  closeLabel: string;
  testID?: string;
  size?: DialogSize;
  footer?: "bar" | "bare";
  children?: JSX.Element;
  actions: JSX.Element;
  leadingAction?: JSX.Element;
  wrapActions?: boolean;
  onOpen: () => void;
  onOpenChange: (open: boolean) => void;
};

const widths: Record<DialogSize, string> = {
  default: "w-[480px]",
  wide: "w-[560px]",
};

function Content(props: DialogProps) {
  const bar = () => props.footer !== "bare";
  return (
    <View class="relative min-h-0 shrink">
      <Scroll class="min-h-0 shrink" contentClass="pb-5">
        <View class="gap-1.5 px-5 pt-5 pb-3 pr-12">
          <Txt size="heading" weight="semibold" testID="dialog-title">{props.title}</Txt>
          <If when={props.description}>
            {(text) => <Txt tone="3" testID="dialog-description">{text()}</Txt>}
          </If>
        </View>
        <If when={props.header}>
          {(header) => <View class="px-5 pb-3">{header()}</View>}
        </If>
        <If when={props.children}>
          {(body) => <View class="gap-4 px-5 pt-1">{body()}</View>}
        </If>
      </Scroll>
      <View class="absolute right-3 top-3">
        <IconButton icon="close" size={28} label={props.closeLabel} onPress={() => props.onOpenChange(false)} testID="dialog-close" />
      </View>
      <View
        class="shrink-0 flex-row items-center gap-2 px-5"
        classList={{
          "border-t border-line-1 bg-surface-1 py-3.5": bar(),
          "pb-5": !bar(),
          "flex-wrap": props.wrapActions === true,
          "justify-between": props.leadingAction !== undefined,
          "justify-end": props.leadingAction === undefined,
        }}
      >
        <If when={props.leadingAction}>{(leading) => leading()}</If>
        <View class="min-w-0 flex-row flex-wrap items-center justify-end gap-2" classList={{ "flex-1": props.leadingAction !== undefined }}>
          {props.actions}
        </View>
      </View>
    </View>
  );
}

export function DialogField(props: { label: string; hint?: string; trailing?: JSX.Element; testID?: string; children: JSX.Element }) {
  return (
    <View class="min-w-0 gap-1.5" testID={props.testID}>
      <View class="min-h-5 flex-row items-center gap-2">
        <Txt size="small" weight="medium" grow>{props.label}</Txt>
        {props.trailing}
      </View>
      {props.children}
      <If when={props.hint}>{(hint) => <Txt size="small" tone="3">{hint()}</Txt>}</If>
    </View>
  );
}

export function DialogNotice(props: { tone: "error" | "progress" | "neutral"; title?: string; testID?: string; children: JSX.Element }) {
  return (
    <View
      testID={props.testID}
      class="min-w-0 gap-0.5 rounded-lg border px-3 py-2"
      classList={{
        "border-destructive/30 bg-destructive/10": props.tone === "error",
        "border-line-1 bg-surface-1": props.tone !== "error",
      }}
    >
      <If when={props.title}>
        {(title) => <Txt size="small" weight="medium" tone={props.tone === "error" ? "destructive" : "2"}>{title()}</Txt>}
      </If>
      {props.children}
    </View>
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
          accessibilityDescription={props.description}
          onOpen={onOpen}
          onOpenChange={(event) => props.onOpenChange(event.open)}
          class={`m-auto ${widths[props.size ?? "default"]} max-w-[92%] max-h-[85%] overflow-hidden rounded-(--radius-dock) ${raised} shadow-2xl`}
          backdropClass="bg-background/60"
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
