import { mount, signal, View } from "nsh";
import { Window } from "nsh/desktop";
import { t } from "nsh/i18n";
import { sustained } from "./src/lib/reactive";
import { Button } from "./src/ui/Button";
import { disclosure, Reveal, Swap } from "./src/ui/motion";
import { Notice, NoticeSlot } from "./src/ui/Notice";
import { Txt } from "./src/ui/Txt";

const notice = signal<string | undefined>(undefined);
const count = signal(0);
const details = disclosure(false);
const waiting = signal(false);
const began = signal(0);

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
      <Button label={t("branchPicker.restore")} testID="toggle-notice" onPress={() => notice.set(notice() ? undefined : t("branchPicker.changed", { branch: "main" }))} />
      <Button label={t("sidebar.more")} testID="toggle-details" onPress={details.toggle} />
      <Button label={t("common.done")} testID="bump" onPress={() => count.set(count() + 1)} />
      <Button label={t("delivery.retry")} testID="toggle-waiting" onPress={toggleWaiting} />
      <If when={waiting()}><Waiting since={began()} /></If>
      <NoticeSlot when={notice()}>{(text) => <Notice icon="branch" title={text()} testID="notice" />}</NoticeSlot>
      <Reveal open={details.open()} animate={details.animate()} content={<Txt testID="details">{t("detail.noOutput")}</Txt>} />
      <Swap value={count()}>
        <Txt testID="count">{String(count())}</Txt>
      </Swap>
    </View>
  </Window>
));
