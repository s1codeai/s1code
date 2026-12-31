import { cleanup, Overlay, signal, untracked, View } from "nsh";
import { Button as BaseButton } from "nsh/base";
import { visibleTimer } from "../lib/windowFocus";
import { control } from "./control";
import { Icon } from "./Icon";
import { hoverWidth, isNarrow } from "./layout";
import { Float } from "./motion";
import { arrive, leave, noNotices, noticeLife, withdraw, type Notice, type NoticeKind, type NoticePart, type Notices } from "./noticeQueue";
import { floating, focusRing, pressScale, type Tone } from "./styles";
import { Txt } from "./Txt";

const notices = signal<Notices>(noNotices);
const hosts = signal<readonly symbol[]>([]);
const timer = visibleTimer();

const tones: Record<NoticeKind, Tone> = { copied: "success", success: "success", failed: "destructive", undo: "3", problem: "destructive" };
const roles: Record<NoticeKind, "status" | "alert"> = { copied: "status", success: "status", failed: "alert", undo: "status", problem: "status" };

function show(next: Notices) {
  notices.set(next);
  if (next.shown) timer.after(next.shown.left, expire);
  else timer.cancel();
}

function expire() {
  const { shown } = untracked(notices);
  show(leave(untracked(notices)));
  for (const part of shown?.parts ?? []) part.gone?.();
}

function act() {
  const { shown } = untracked(notices);
  show(leave(untracked(notices)));
  for (const part of [...(shown?.parts ?? [])].reverse()) part.act?.();
}

export function showNotice(notice: Omit<Notice, "left">) {
  const current = untracked(notices);
  const shown = current.shown && { ...current.shown, left: timer.left() };
  const { next, dropped } = arrive({ ...current, shown }, { ...notice, left: noticeLife[notice.kind] });
  if (next.shown === shown) notices.set({ ...next, shown: current.shown });
  else show(next);
  for (const part of dropped.flatMap((entry) => entry.parts)) part.gone?.();
}

export function withdrawNotice(part: NoticePart) {
  const current = untracked(notices);
  const next = withdraw(current, part);
  if (next.shown?.key === current.shown?.key) notices.set(next);
  else show(next);
}

function Chip(props: { notice: Notice }) {
  cleanup(() => timer.hold(false));
  return (
    <Float enter class="max-w-full min-w-0">
      <View
        testID="notice"
        role={roles[props.notice.kind]}
        accessibilityLabel={props.notice.text(props.notice.parts.length)}
        onMouseEnter={() => timer.hold(true)}
        onMouseLeave={() => timer.hold(false)}
        onFocusIn={() => timer.hold(true)}
        onFocusOut={() => timer.hold(false)}
        class={`max-w-full min-w-0 flex-row items-center gap-2 pl-2.5 shadow-md ${control[32].height} ${control[32].corner} ${floating}`}
        style={{ maxWidth: hoverWidth(440) }}
        classList={{ "pr-[3px]": props.notice.action !== undefined, "pr-3": props.notice.action === undefined }}
      >
        <Icon name={props.notice.icon} size={16} tone={tones[props.notice.kind]} />
        <Txt lines={1} shrink testID="notice-text">{props.notice.text(props.notice.parts.length)}</Txt>
        <If when={props.notice.action}>
          {(action) => (
            <BaseButton
              testID="notice-action"
              accessibilityLabel={action()()}
              hitSlop={isNarrow() ? 8 : 0}
              onPress={act}
              class={`shrink-0 items-center justify-center px-2 hover:bg-surface-2 ${control[24].height} ${control[24].corner} ${focusRing} ${pressScale}`}
            >
              <Txt weight="medium">{action()()}</Txt>
            </BaseButton>
          )}
        </If>
      </View>
    </Float>
  );
}

function mountHost() {
  const host = Symbol("notice-host");
  hosts.update((current) => [...current, host]);
  cleanup(() => hosts.update((current) => current.filter((entry) => entry !== host)));
  return () => (hosts().at(-1) === host ? notices().shown : null);
}

export function NoticeHost() {
  const shown = mountHost();
  return (
    <If when={shown()}>
      {(notice) => (
        <View class="absolute inset-x-4 z-30 items-center pointer-events-box-none" style={{ top: isNarrow() ? 52 : 48 }}>
          <Chip notice={notice()} />
        </View>
      )}
    </If>
  );
}

export function DialogNotices() {
  const shown = mountHost();
  return (
    <If when={shown()}>
      {(notice) => (
        <Overlay class="inset-x-4 top-3 items-center pointer-events-box-none">
          <Chip notice={notice()} />
        </Overlay>
      )}
    </If>
  );
}
