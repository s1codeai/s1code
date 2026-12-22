import { mount, signal, View } from "nsh";
import { Window } from "nsh/desktop";
import { t } from "nsh/i18n";
import { tn } from "./src/i18n/format";
import { sustained } from "./src/lib/reactive";
import { pending } from "./src/lib/timers";
import { Button } from "./src/ui/Button";
import { disclosure, Reveal, Swap } from "./src/ui/motion";
import { Notice, NoticeSlot } from "./src/ui/Notice";
import { chipGap, NoticeChips, type NoticeChip } from "./src/ui/NoticeChips";
import { Txt } from "./src/ui/Txt";

const notice = signal<string | undefined>(undefined);
const count = signal(0);
const details = disclosure(false);
const waiting = signal(false);
const began = signal(0);
const chipShown = signal(false);
const chipPresses = signal(0);
const rooms = [445, 330, 240];
const room = signal<number | undefined>(undefined);

function ChipHarness() {
  const tick = signal(0);
  const ticker = pending();
  ticker.every(1000, () => tick.set(tick() + 1));
  const chips = (): NoticeChip[] => {
    tick();
    return [{ id: "harness", state: "reply", label: t("background.waitingOnYou"), testID: "harness-chip", onPress: () => chipPresses.set(chipPresses() + 1) }];
  };
  return (
    <View class="w-full gap-2">
      <NoticeChips chips={chips()} />
      <View testID="chip-presses"><Txt>{String(chipPresses())}</Txt></View>
    </View>
  );
}

const tasks = signal(3);
const background = (): NoticeChip => ({ id: "background", state: "busy", label: tn("background.count", tasks()), short: String(tasks()), testID: "crowd-background" });
const crowd = (): NoticeChip[] => [
  ...(tasks() > 0 ? [background()] : []),
  { id: "question", state: "reply", label: t("question.reply"), note: "2", testID: "crowd-reply", onPress: () => chipPresses.set(chipPresses() + 1) },
  { id: "worktree", state: "warning", icon: "worktree", label: t("thread.restoreWorktree"), testID: "crowd-worktree" },
];

function Waiting(props: { since: number }) {
  const shown = sustained(() => true, 800, () => props.since);
  return <If when={shown()}><Txt testID="waiting">{t("delivery.sending")}</Txt></If>;
}

function toggleWaiting() {
  if (!began()) began.set(Date.now());
  waiting.set(!waiting());
}

mount(() => (
  <Window id="motion" title={t("app.title")}>
    <View class="w-full gap-2 p-4">
      <Button label={t("branchPicker.restore", { branch: "main" })} testID="toggle-notice" onPress={() => notice.set(notice() ? undefined : t("branchPicker.changed", { branch: "main" }))} />
      <Button label={t("sidebar.more")} testID="toggle-details" onPress={details.toggle} />
      <Button label={t("common.done")} testID="bump" onPress={() => count.set(count() + 1)} />
      <Button label={t("delivery.retry")} testID="toggle-waiting" onPress={toggleWaiting} />
      <Button label={t("background.waitingOnYou")} testID="toggle-chip" onPress={() => chipShown.set(!chipShown())} />
      <If when={chipShown()}><ChipHarness /></If>
      <Each of={rooms} key={(width) => width}>
        {(width) => <Button label={String(width())} testID={`room-${width()}`} onPress={() => room.set(width())} />}
      </Each>
      <Button label={t("background.stop")} testID="toggle-tasks" onPress={() => tasks.set(tasks() > 0 ? 0 : 3)} />
      <View testID="crowd-presses"><Txt>{String(chipPresses())}</Txt></View>
      <If when={room()}>{(width) => <View style={{ maxWidth: width() + chipGap }}><NoticeChips chips={crowd()} room={width()} testID="crowd" /></View>}</If>
      <If when={waiting()}><Waiting since={began()} /></If>
      <NoticeSlot when={notice()}>{(text) => <Notice icon="branch" title={text()} testID="notice" />}</NoticeSlot>
      <Reveal open={details.open()} animate content={<Txt testID="details">{t("detail.noOutput")}</Txt>} />
      <Swap value={count()}>
        <Txt testID="count">{String(count())}</Txt>
      </Swap>
    </View>
  </Window>
));
