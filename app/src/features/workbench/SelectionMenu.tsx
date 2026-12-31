import { untracked } from "nsh";
import type { MenuItem as NativeMenuItem } from "nsh/desktop";
import { t } from "nsh/i18n";
import { copyFrom, copyText, type Readable } from "../../shared/feedback";
import { currentThread } from "../../store/selection";
import { MenuItem } from "../../ui/Menu";
import { addToChat, addToSideChat, isSideChat, launcherBlocked } from "./actions";
import { recordText, type SelectionRecord } from "./selection";

type Adding = { chat?: () => void; side?: () => void };

const sideBlocked = () => launcherBlocked("side") !== null;
const offersSide = () => !isSideChat(currentThread()) && !sideBlocked();

export function nativeAddItems({ chat, side }: Adding): NativeMenuItem[] {
  return [
    ...(chat ? [{ label: t("files.addToChat"), onSelect: chat }] : []),
    ...(side && offersSide() ? [{ label: t("context.addToSideChat"), onSelect: side }] : []),
  ];
}

export function AddItems(props: Adding & { testID: string }) {
  const { chat, side } = untracked(() => ({ chat: props.chat, side: offersSide() ? props.side : undefined }));
  return (
    <>
      <If when={chat}>
        {(run) => <MenuItem icon="mention" label={t("files.addToChat")} testID={`${props.testID}-add-to-chat`} onSelect={() => run()()} />}
      </If>
      <If when={side}>
        {(run) => <MenuItem icon="chat" label={t("context.addToSideChat")} testID={`${props.testID}-add-to-side-chat`} disabled={sideBlocked()} onSelect={() => run()()} />}
      </If>
    </>
  );
}

export function TextItems(props: Adding & { selected: () => string; whole?: () => Promise<Readable>; testID: string }) {
  const copy = () => {
    const text = props.selected();
    if (!text && props.whole) copyFrom(props.whole, "contents");
    else copyText(text, "text");
  };
  return (
    <>
      <MenuItem icon="copy" label={t("thread.copy")} testID={`${props.testID}-copy`} onSelect={copy} />
      <AddItems chat={props.chat} side={props.side} testID={props.testID} />
    </>
  );
}

export function recordActions(record: () => SelectionRecord | null): Adding {
  const take = (run: (value: SelectionRecord) => void) => () => {
    const value = record();
    if (value) run(value);
  };
  return { chat: take(addToChat), side: take(addToSideChat) };
}

export function SelectionMenu(props: { record: () => SelectionRecord | null; testID: string; adding?: Adding }) {
  const picked = untracked(() => props.record());
  return (
    <If when={picked}>
      {(record) => <TextItems {...(props.adding ?? recordActions(record))} selected={() => recordText(record())} testID={props.testID} />}
    </If>
  );
}
