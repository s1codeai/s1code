import { View } from "nsh";
import { t } from "nsh/i18n";
import { Chip, Tag } from "../../ui/Chip";
import { Dialog } from "../../ui/Dialog";
import { Icon } from "../../ui/Icon";
import { capsule } from "../../ui/control";
import { MicroButton } from "../../ui/IconButton";
import { Pop } from "../../ui/motion";
import { classes, floating } from "../../ui/styles";
import { Txt } from "../../ui/Txt";
import { Markdown } from "../../ui/Markdown";
import { openWebLink } from "../thread/open";
import { releaseMarkdown } from "./releaseNotes";
import { dismissUpdated, openWhatsNew, updatedNotice, whatsNew } from "./results";

function Label(props: { text: string }) {
  return <Txt size="small" weight="medium" tone="success" lines={1} shrink>{props.text}</Txt>;
}

export function UpdatedStrip(props: { raised?: boolean }) {
  return (
    <If when={updatedNotice()}>
      {(notice) => (
        <Pop testID="updates-updated"
          class={classes(capsule, "shrink gap-1.5", floating, props.raised && "shadow-md")}>
          <Icon name="check-circle" size={14} tone="success" />
          <If when={notice().notes} else={<Label text={notice().label()} />}>
            <View class="hidden min-w-0 shrink @[258px]:flex"><Label text={notice().label()} /></View>
            <View class="hidden min-w-0 shrink @[198px]:flex @[258px]:hidden"><Label text={t("updates.progress.done")} /></View>
            <Chip testID="updates-whats-new" label={t("updates.whatsNew")} accessibilityLabel={t("updates.whatsNew")} onPress={openWhatsNew} />
          </If>
          <MicroButton testID="updates-updated-dismiss" round icon="close"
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
          <View class="min-w-0" testID="updates-release-notes" accessibilityLabel={t("updates.releaseNotes")}>
            <Markdown text={entry().notes} transformText={releaseMarkdown} size="small" onLinkPress={openWebLink} />
          </View>
        </Dialog>
      )}
    </If>
  );
}
