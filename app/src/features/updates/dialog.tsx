import { computed, openUrl, View } from "nsh";
import { t } from "nsh/i18n";
import { tn } from "../../i18n/format";
import type { UpdateMachineView, UpdatesView } from "../../store/types";
import { Icon } from "../../ui/Icon";
import { Button } from "../../ui/Button";
import { Markdown } from "../../ui/Markdown";
import { Txt } from "../../ui/Txt";
import { openWebLink } from "../thread/open";
import { planItems } from "./presentation";
import { releaseMarkdown } from "./releaseNotes";

export function ReleaseNotes(props: { notes: string }) {
  return (
    <View class="min-w-0" testID="updates-release-notes" accessibilityLabel={t("updates.releaseNotes")}>
      <Markdown text={props.notes} transformText={releaseMarkdown} size="small" onLinkPress={openWebLink} />
    </View>
  );
}

export function ManualAppUpdate(props: { view: UpdatesView }) {
  return (
    <If when={props.view.appTarget && !props.view.appCanInstall ? props.view.appTarget : undefined}>
      {(version) => (
        <>
          <Txt size="small" tone="3">{t("updates.appManual", { version: version() })}</Txt>
          <If when={props.view.appUrl}>
            {(url) => <View class="items-start"><Button testID="updates-download-manual" variant="outline"
              icon="external" label={t("updates.openDownload")} onPress={() => void openUrl(url())} /></View>}
          </If>
        </>
      )}
    </If>
  );
}

export function UpdatePlan(props: { rows: UpdateMachineView[] }) {
  const items = computed(() => planItems(props.rows));
  return (
    <If when={items().length}>
      <View class="gap-2.5 border-t border-line-1 pt-3">
        <Each of={items()} key={(item) => item.id}>
          {(item, index) => {
            const row = () => item().machine;
            const machine = () => item().icon === "laptop";
            const first = () => items()[index() - 1]?.machine.envId !== row().envId;
            return (
              <View class="min-w-0 gap-1" testID={first() ? `update-plan-${row().envId}` : undefined}>
                <View class="min-w-0 flex-row items-center gap-2">
                  <Icon name={item().icon} size={14} tone="3" />
                  <Txt size="small" weight="medium" grow lines={2}>{item().name}</Txt>
                  <Txt size="small" tone="3" shrink tabular>{item().versions}</Txt>
                </View>
                <If when={machine() && row().action === "restartBundled"}>
                  <Txt size="small" tone="3">{t("updates.restartBundled", { target: row().target ?? "—" })}</Txt>
                </If>
                <If when={machine() && row().running > 0}>
                  <Txt testID={`update-plan-running-${row().envId}`} size="small" tone="warning">{tn("updates.running", row().running)}</Txt>
                </If>
              </View>
            );
          }}
        </Each>
      </View>
    </If>
  );
}
