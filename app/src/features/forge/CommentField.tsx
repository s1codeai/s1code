import { signal, View } from "nsh";
import { t } from "nsh/i18n";
import { Avatar } from "../../ui/Avatar";
import { Button } from "../../ui/Button";
import { IconButton } from "../../ui/IconButton";
import { Input } from "../../ui/Input";
import { glide } from "../../ui/motion";
import { fieldFocus } from "../../ui/styles";
import { Tip } from "../../ui/Tip";

type ItemState = "open" | "closed";
const stateLabel: Record<ItemState, () => string> = {
  closed: () => t("review.closeWithComment"), open: () => t("review.reopenWithComment"),
};

export function CommentField(props: {
  testID: string; scope: string; value: string; viewer?: string; avatarUrl?: string | null; offline: boolean; ready: boolean; changesTo?: ItemState;
  onEdit: (value: string) => void; send: (state?: ItemState) => void;
}) {
  const focused = signal(false);
  const roomy = () => focused() || props.value.length > 0;
  const flow = glide(roomy, () => props.scope, 160);
  const send = (state?: ItemState) => { if (props.ready) props.send(state); };
  return (
    <View ref={flow} testID={`${props.testID}-box`} class={`gap-1.5 rounded-(--radius-card) border border-line-2 bg-raised py-2 pl-2.5 pr-2 ${fieldFocus}`}
      tooltip={props.offline ? <Tip label={t("refresh.offline")} /> : undefined}>
      <View class="min-w-0 flex-row items-start gap-2.5">
        <View class="h-6 justify-center"><Avatar size={20} name={props.viewer ?? ""} src={props.avatarUrl} /></View>
        <View class="min-w-0 flex-1 flex-row pt-0.5" classList={{ "min-h-[62px]": roomy(), "min-h-[22px]": !roomy() }}>
          <Input small variant="line" value={props.value} placeholder={t("review.leaveComment")} disabled={props.offline} testID={`${props.testID}-input`}
            onFocusChange={focused.set} onShortcutSubmit={() => send()} onChange={props.onEdit} />
        </View>
        <If when={!roomy()}>
          <IconButton variant="soft" size={24} iconSize={14} icon="arrow-up" label={t("review.comment")} disabled />
        </If>
      </View>
      <If when={roomy()}>
        <View class="flex-row items-center justify-end gap-1.5">
          <If when={props.value.trim() ? props.changesTo : undefined}>
            {(state) => <Button size="small" label={stateLabel[state()]()} disabled={!props.ready} testID={`${props.testID}-state`} onPress={() => send(state())} />}
          </If>
          <IconButton variant={props.ready ? "solid" : "soft"} size={24} iconSize={14} icon="arrow-up" label={t("review.comment")}
            tip={{ shortcut: "mod+enter" }} disabled={!props.ready} testID={`${props.testID}-send`} onPress={() => send()} />
        </View>
      </If>
    </View>
  );
}
