import { computed, View } from "nsh";
import { t } from "nsh/i18n";
import { tn } from "../../i18n/format";
import { updates } from "../../store/updates";
import { Tag } from "../../ui/Chip";
import { Icon } from "../../ui/Icon";
import { HintPanel } from "../../ui/Tip";
import { Txt } from "../../ui/Txt";
import { machineNotice } from "./notice";
import { appUpdateLabel, appVersions, planItems, updateChannel, updateMachineName } from "./presentation";
import { checkingUpdates, noticeTargets, visibleUpdateRun } from "./progress";
import { releaseHighlights } from "./releaseNotes";

const HIGHLIGHTS = 3;

export function canPreviewUpdates() {
  const run = visibleUpdateRun();
  return run ? run.phase === "ready" : !checkingUpdates() && noticeTargets().length > 0;
}

export function UpdateHeading() {
  const app = () => updates().appTarget;
  const title = () => updates().appKind === "package" || updates().appShell ? appUpdateLabel(updates()) : t("settings.about.product");
  return (
    <View class="min-w-0 flex-row items-center gap-2" testID="updates-heading">
      <Txt weight="semibold" lines={1} shrink={!!app()} grow={!app()}>{app() ? title() : t("updates.details")}</Txt>
      <If when={app()}><Txt size="small" tone="3" tabular lines={1} grow>{appVersions(updates())}</Txt></If>
      <If when={app() || visibleUpdateRun()}>
        <Tag label={visibleUpdateRun()?.phase === "ready" ? t("updates.progress.ready") : updateChannel(updates().channel)} />
      </If>
    </View>
  );
}

export function UpdateHighlights() {
  const lines = computed(() => releaseHighlights(updates().appNotes ?? "").slice(0, HIGHLIGHTS));
  return (
    <If when={lines().length}>
      <View class="gap-1" testID="updates-highlights">
        <Each of={lines()} key={(_, index) => index}>{(line) => (
          <View class="min-w-0 flex-row items-center gap-2">
            <View class="size-3.5 shrink-0 items-center justify-center"><View class="size-1 rounded-full bg-fg-4" /></View>
            <Txt size="small" tone="2" grow lines={1}>{line()}</Txt>
          </View>
        )}</Each>
      </View>
    </If>
  );
}

const PREVIEW_ROWS = 4;

export function UpdatePreview() {
  const targets = computed(() => planItems(updates().machines));
  const rows = () => targets().slice(0, PREVIEW_ROWS);
  const remaining = () => targets().length - rows().length;
  const interrupted = () => visibleUpdateRun()?.interrupted ?? updates().interrupted;
  const manual = () => targets().length || updates().appTarget ? undefined : updates().machines.find((row) => machineNotice(row) && row.skip);
  return (
    <HintPanel size="large" placement="top" align="center">
      <View class="min-w-0 gap-2.5 p-1" testID="updates-preview">
        <UpdateHeading />
        <UpdateHighlights />
        <If when={rows().length}>
          <View class="gap-1 border-t border-line-1 pt-2.5">
            <Each of={rows()} key={(row) => row.machine.envId}>{(row) => (
              <View class="min-w-0 flex-row items-center gap-2">
                <Icon name="laptop" size={14} tone="3" />
                <Txt size="small" grow lines={1}>{row().name}</Txt>
                <Txt size="small" tone="3" shrink lines={1} tabular>{row().versions}</Txt>
              </View>
            )}</Each>
            <If when={remaining() > 0}><Txt size="small" tone="3">{tn("updates.moreTargets", remaining())}</Txt></If>
          </View>
        </If>
        <If when={manual()}>
          {(row) => <Txt size="small" tone="2" lines={2}>{updateMachineName(row().envId, row().label)}</Txt>}
        </If>
        <If when={interrupted() > 0}>
          <Txt size="small" tone="warning" lines={2}>{tn("updates.interrupted", interrupted())}</Txt>
        </If>
      </View>
    </HintPanel>
  );
}
