import { signal, View, type Motion } from "nsh";
import { t } from "nsh/i18n";
import { setDrawerOpen } from "../../shared/dialogs";
import type { NewDraft } from "../../store/newDrafts";
import { LOCAL } from "../../store/session";
import { IconButton } from "../../ui/IconButton";
import { isNarrow } from "../../ui/layout";
import { ListItem } from "../../ui/ListItem";
import { ContextMenu, MenuItem } from "../../ui/Menu";
import { Tip } from "../../ui/Tip";
import { discardDraft, draftTitle, openDraft, selectedDraft } from "../newthread/drafts";
import { RemoteMark, RowStatus } from "./ThreadRow";
import { rowAge } from "./view";
import { rowsMayMove } from "./shiftGuard";

export function DraftRow(props: { draft: NewDraft; motion?: Motion; grouped?: boolean }) {
  const menuOpen = signal(false);
  const envId = () => props.draft.choice.envId;
  const discard = () => discardDraft(props.draft);
  const status = () => <RowStatus state="draft" age={rowAge(props.draft.startedAt)} />;
  const row = () => (
    <ListItem
      testID="draft-chat"
      label={draftTitle(props.draft)}
      dense
      selected={selectedDraft()?.choice.key === props.draft.choice.key}
      leading={<View class="size-4.5 shrink-0" />}
      actions={
        <IconButton
          icon="trash"
          label={t("draft.discard")}
          tooltip={menuOpen() ? undefined : <Tip label={t("draft.discard")} placement="top" />}
          onPress={discard}
          testID="draft-discard"
        />
      }
      actionsOverlay
      trailing={!props.grouped && envId() !== LOCAL ? <RemoteMark envIds={[envId()]} /> : undefined}
      accessory={isNarrow() ? status() : undefined}
      trailingLabel={isNarrow() ? undefined : status()}
      onPress={() => {
        setDrawerOpen(false);
        openDraft(props.draft);
      }}
    />
  );
  return (
    <View class="w-full bg-sidebar" style={props.motion?.style} onLayout={rowsMayMove}>
      <If when={!isNarrow()} else={row()}>
        <ContextMenu onOpenChange={(open) => menuOpen.set(open)} trigger={row()}>
          <MenuItem icon="trash" destructive label={t("draft.discard")} onSelect={discard} testID="draft-menu-discard" />
        </ContextMenu>
      </If>
    </View>
  );
}
