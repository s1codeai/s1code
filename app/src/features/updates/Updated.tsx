import { View } from "nsh";
import { t } from "nsh/i18n";
import { Chip, Tag } from "../../ui/Chip";
import { Dialog } from "../../ui/Dialog";
import { Icon } from "../../ui/Icon";
import { IconButton } from "../../ui/IconButton";
import { Pop } from "../../ui/motion";
import { classes, floating } from "../../ui/styles";
import { Txt } from "../../ui/Txt";
import { ReleaseNotes } from "./dialog";
import { dismissUpdated, openWhatsNew, updatedNotice, whatsNew } from "./results";

function Label(props: { text: string }) {
  return <Txt size="small" weight="medium" tone="success" lines={1} shrink>{props.text}</Txt>;
}

export function UpdatedStrip(props: { raised?: boolean }) {
  return (
    <If when={updatedNotice()}>
      {(notice) => (
        <Pop testID="updates-updated"
          class={classes("h-7 min-w-0 shrink flex-row items-center gap-1.5 rounded-full pl-2 pr-[3px]", floating, props.raised && "shadow-md")}>
          <Icon name="check-circle" size={14} tone="success" />
          <If when={notice().notes} else={<Label text={notice().label()} />}>
            <View class="hidden min-w-0 shrink @[258px]:flex"><Label text={notice().label()} /></View>
            <View class="hidden min-w-0 shrink @[198px]:flex @[258px]:hidden"><Label text={t("updates.progress.done")} /></View>
            <Chip testID="updates-whats-new" label={t("updates.whatsNew")} accessibilityLabel={t("updates.whatsNew")} onPress={openWhatsNew} />
          </If>
          <IconButton testID="updates-updated-dismiss" variant="soft" size={20} iconSize={14} icon="close"
            label={t("updates.dismiss")} tip={{ placement: "top" }} onPress={dismissUpdated} />
        </Pop>
      )}
    </If>
  );
}

export function WhatsNewHost() {
  return (
    <If when={whatsNew()}>
      {(entry) => (
        <Dialog open testID="whats-new-dialog" title={t("updates.whatsNew")} dismissLabel={t("common.done")}
          meta={<If when={entry().version}>{(version) => <Tag label={version()} testID="whats-new-version" />}</If>}
          onOpenChange={(open) => { if (!open) whatsNew.set(null); }}>
          <ReleaseNotes notes={entry().notes} />
        </Dialog>
      )}
    </If>
  );
}
