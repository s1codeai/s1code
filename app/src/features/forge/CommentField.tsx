import { signal, View } from "nsh";
import { t } from "nsh/i18n";
import { Avatar } from "../../ui/Avatar";
import { Button } from "../../ui/Button";
import { ControlRow } from "../../ui/ControlRow";
import { IconButton } from "../../ui/IconButton";
import { Input } from "../../ui/Input";
import { glide } from "../../ui/motion";
import { fieldFocus, commentFrame } from "../../ui/styles";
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
    <View ref={flow} testID={`${props.testID}-box`} class={`${commentFrame} ${fieldFocus}`}
      tooltip={props.offline ? <Tip label={t("refresh.offline")} /> : undefined}>
      <View class="min-w-0 flex-row items-start gap-2">
        <View class="h-7 justify-center pl-0.5"><Avatar size={24} name={props.viewer ?? ""} src={props.avatarUrl} /></View>
        <View class="min-w-0 flex-1 flex-row py-1" classList={{ "min-h-16": roomy(), "min-h-7": !roomy() }}>
          <Input small variant="line" value={props.value} placeholder={t("review.leaveComment")} disabled={props.offline} testID={`${props.testID}-input`}
            onFocusChange={focused.set} onShortcutSubmit={() => send()} onChange={props.onEdit} />
        </View>
        <If when={!roomy()}>
          <IconButton variant="soft" icon="arrow-up" label={t("review.comment")} disabled />
        </If>
      </View>
      <If when={roomy()}>
        <ControlRow height={28} spacing="buttons" class="justify-end">
          <If when={props.value.trim() ? props.changesTo : undefined}>
            {(state) => <Button label={stateLabel[state()]()} labels={Object.values(stateLabel).map((text) => text())} disabled={!props.ready} testID={`${props.testID}-state`} onPress={() => send(state())} />}
          </If>
          <IconButton variant={props.ready ? "solid" : "soft"} icon="arrow-up" label={t("review.comment")}
            tip={{ shortcut: "mod+enter" }} disabled={!props.ready} testID={`${props.testID}-send`} onPress={() => send()} />
        </ControlRow>
      </If>
    </View>
  );
}
