import { keymap, reduceMotion, Scroll, signal, View, windowSize, type JSX, type ViewRef } from "nsh";
import { Dialog as BaseDialog } from "nsh/base";
import { watch } from "../lib/reactive";
import { Button } from "./Button";
import { isNarrow } from "./layout";
import { Sheet } from "./Sheet";
import { Txt } from "./Txt";
import { corner } from "./control";
import { FreshRow } from "./ControlRow";
import { DialogSubmit, floating } from "./styles";
import { HoldOpen, ownInput } from "../lib/input";
import { scrollbarTheme } from "./scrollbar";
import { DialogNotices } from "./TopNotice";

export type DialogSize = "small" | "default" | "wide" | "canvas" | "pages" | "stage";

export type DialogProps = {
  open: boolean;
  title: string;
  titleLines?: 1 | 2;
  dismissLabel: string;
  dismissTestID?: string;
  dismissRef?: (button: ViewRef) => void;
  busy?: boolean;
  sticky?: boolean;
  testID?: string;
  size?: DialogSize;
  meta?: JSX.Element;
  children?: JSX.Element;
  status?: JSX.Element;
  actions?: JSX.Element;
  onSubmit?: () => void;
  onAlternate?: () => void;
  onOpen?: () => void;
  onOpenChange: (open: boolean) => void;
};

const sizes: Record<DialogSize, { box: string; bare?: boolean; whole?: boolean }> = {
  small: { box: "w-[380px] max-h-[70%] max-w-[92%]" },
  default: { box: "w-[480px] max-h-[70%] max-w-[92%]" },
  wide: { box: "w-[560px] max-h-[70%] max-w-[92%]" },
  canvas: { box: "w-[1080px] max-h-[70%] max-w-[92%]" },
  pages: { box: "h-[560px] w-[740px] max-h-[86%] max-w-[92%]", bare: true },
  stage: { box: "h-[92%] w-[1280px] max-w-[94%]", bare: true, whole: true },
};

const sizeOf = (props: Pick<DialogProps, "size">) => sizes[props.size ?? "default"];

const insets = {
  paddingLeft: "env(safe-area-inset-left)",
  paddingRight: "env(safe-area-inset-right)",
  paddingBottom: "env(safe-area-inset-bottom)",
} as const;

const asSheet = (props: Pick<DialogProps, "size">) => isNarrow() && !sizeOf(props).whole;
const frameOf = (props: Pick<DialogProps, "size">) =>
  isNarrow() ? "h-full w-full bg-background" : `m-auto ${sizeOf(props).box} ${sizeOf(props).whole ? corner.bubble : corner.dock} ${floating} shadow-xl`;

function Content(props: DialogProps) {
  return <If when={sizeOf(props).bare} else={<Letter {...props} />}><FreshRow>
    <View class="h-full min-h-0 w-full flex-row" style={asSheet(props) ? { height: Math.round(windowSize().height * 0.74) } : undefined} {...ownInput}>{props.children}</View>
  </FreshRow></If>;
}

function Letter(props: DialogProps) {
  return (
    <DialogSubmit.Provider value={props.onSubmit && (() => props.onSubmit?.())}><FreshRow><View class="min-h-0 shrink" {...ownInput}>
      <View class="min-h-6 shrink-0 flex-row items-center gap-3 px-4 pt-3.5">
        <Txt size="title" weight="semibold" grow lines={props.titleLines ?? 1} testID="dialog-title">{props.title}</Txt>
        {props.meta}
      </View>
      <If when={props.children}>
        {(body) => <Scroll scrollbar={scrollbarTheme} smoothWheel class="min-h-0 shrink" contentClass="gap-3 px-4 pt-3 pb-0.5">{body()}</Scroll>}
      </If>
      <View class="shrink-0 flex-row flex-wrap items-center justify-end gap-2 px-4 pb-3.5 pt-3.5">
        <If when={props.status}>
          {(status) => <View class="min-h-7 min-w-[140px] flex-1 flex-row items-center gap-1.5 pr-1">{status()}</View>}
        </If>
        <Button label={props.dismissLabel} disabled={props.busy} buttonRef={(button) => props.dismissRef?.(button)}
          testID={props.dismissTestID ?? "dialog-close"} onPress={() => props.onOpenChange(false)} />
        {props.actions}
      </View>
    </View></FreshRow></DialogSubmit.Provider>
  );
}

export function DialogField(props: { label: string; hint?: string; testID?: string; children: JSX.Element }) {
  return (
    <View class="min-w-0 gap-x-3 gap-y-1" classList={{ "flex-row items-start": !isNarrow() }} testID={props.testID}>
      <If when={props.label || !isNarrow()}>
        <View class="shrink-0 justify-center" classList={{ "h-7 w-[92px]": !isNarrow() }}>
          <Txt tone="3" lines={1}>{props.label}</Txt>
        </View>
      </If>
      <View class="min-w-0 gap-1" classList={{ "flex-1": !isNarrow() }}>
        <View class="min-h-7 min-w-0 flex-row items-center gap-2">{props.children}</View>
        <If when={props.hint}>{(hint) => <Txt size="small" tone="3">{hint()}</Txt>}</If>
      </View>
    </View>
  );
}

export function DialogNotice(props: { tone: "error" | "neutral"; title?: string; testID?: string; children?: JSX.Element }) {
  return (
    <View
      testID={props.testID}
      class={`min-w-0 gap-0.5 px-2.5 py-2 ${corner.row}`}
      classList={{
        "bg-destructive/10": props.tone === "error",
        "bg-surface-2": props.tone === "neutral",
      }}
    >
      <If when={props.title}>
        {(title) => <Txt size="small" weight="medium" tone={props.tone === "error" ? "destructive" : "2"}>{title()}</Txt>}
      </If>
      {props.children}
    </View>
  );
}

const shownDialogs = signal(0);

export const dialogShown = () => shownDialogs() > 0;

export function Dialog(props: DialogProps) {
  let opened = false;
  const change = (open: boolean) => {
    if (open || !props.busy) props.onOpenChange(open);
  };
  const edits = signal(0);
  const hold = () => {
    edits.update((count) => count + 1);
    return () => edits.update((count) => count - 1);
  };
  const sticky = () => props.busy === true || props.sticky === true || edits() > 0;
  watch(() => props.open, (open) => {
    if (!open) {
      opened = false;
      return;
    }
    shownDialogs.update((count) => count + 1);
    const unbind = keymap.bind({
      "mod+enter": () => props.onSubmit?.(),
      "mod+shift+enter": () => props.onAlternate?.(),
      escape: () => change(false),
    }, { when: "always" });
    return () => {
      unbind();
      shownDialogs.update((count) => count - 1);
    };
  });
  const onOpen = () => {
    if (opened) return;
    opened = true;
    props.onOpen?.();
  };
  return (
    <HoldOpen.Provider value={hold}>
    <If
      when={asSheet(props)}
      else={
        <BaseDialog
          testID={props.testID}
          open={props.open}
          animation={reduceMotion() ? "none" : "fade"}
          role="alertdialog"
          accessibilityLabel={props.title}
          closeOnEscape={props.busy !== true}
          closeOnBackdropPress={!sticky()}
          onOpen={onOpen}
          onOpenChange={(event) => change(event.open)}
          class={`overflow-hidden ${frameOf(props)}`}
          style={isNarrow() ? { ...insets, paddingTop: "env(safe-area-inset-top)" } : undefined}
          backdropClass="bg-scrim"
        >
          <Content {...props} onOpenChange={change} />
          <If when={props.open}><DialogNotices /></If>
        </BaseDialog>
      }
    >
      <Sheet open={props.open} label={props.title} sticky={sticky()} testID={props.testID} onOpen={onOpen} onOpenChange={change}>
        <View
          class="min-h-0 shrink"
          style={insets}
        >
          <Content {...props} onOpenChange={change} />
        </View>
      </Sheet>
    </If>
    </HoldOpen.Provider>
  );
}
