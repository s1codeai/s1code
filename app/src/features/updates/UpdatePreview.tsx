import { computed, View } from "nsh";
import { t } from "nsh/i18n";
import { tn } from "../../i18n/format";
import { updates } from "../../store/updates";
import { AppMark } from "../../ui/AppMark";
import { Icon } from "../../ui/Icon";
import { hoverHeight } from "../../ui/layout";
import { HintPanel } from "../../ui/Tip";
import { LineMark, Txt } from "../../ui/Txt";
import { appUpdateLabel, appVersions, planItems, updateChannel, updateMachineName } from "./presentation";
import { machineNotice } from "./notice";
import { checkingUpdates, noticeTargets, visibleUpdateRun } from "./progress";
import { releaseHighlights } from "./releaseNotes";

export function canPreviewUpdates() {
  const run = visibleUpdateRun();
  return run ? run.phase === "ready" : !checkingUpdates() && noticeTargets().length > 0;
}

export function UpdateHeading() {
  const app = () => updates().appTarget;
  const version = () => appVersions(updates());
  const title = () => updates().appKind === "package" || updates().appShell ? appUpdateLabel(updates()) : t("settings.about.product");
  return (
    <View class="min-w-0 flex-row items-center gap-2.5">
      <If when={app()} else={<Icon name="arrow-down" size={16} tone="2" />}>
        <AppMark small />
      </If>
      <View class="min-w-0 flex-1 gap-0.5">
        <Txt size="title" weight="semibold" lines={1}>{app() ? title() : t("updates.details")}</Txt>
        <If when={app()}><Txt size="small" tone="3" tabular lines={2}>{version()}</Txt></If>
      </View>
      <If when={app() || visibleUpdateRun()}>
        <View class="shrink-0 rounded-full bg-surface-2 px-2 py-0.5">
          <Txt size="kbd" weight="medium" tone="2">
            {visibleUpdateRun()?.phase === "ready" ? t("updates.progress.ready") : updateChannel(updates().channel)}
          </Txt>
        </View>
      </If>
    </View>
  );
}

export function UpdatePreview(props: { sidebar?: boolean }) {
  const notes = computed(() => releaseHighlights(updates().appNotes ?? ""));
  const targets = computed(() => planItems(updates().machines));
  const manual = () => updates().machines.find((row) => machineNotice(row) && row.skip);

  const compact = () => hoverHeight() < 400;
  const highlights = () => notes().slice(0, compact() ? 2 : 4);
  const limit = () => compact() ? 1 : 2;
  const rows = () => targets().slice(0, notes().length ? limit() : 5);
  const omitted = () => notes().length - highlights().length;
  const remaining = () => targets().length - rows().length;
  const interrupted = () => visibleUpdateRun()?.interrupted ?? updates().interrupted;
  return (
    <HintPanel width={356} placement="top" align="center">
      <View class="min-w-0 gap-3 overflow-hidden p-1.5" style={{ maxHeight: hoverHeight() }} testID="updates-preview">
        <UpdateHeading />
        <If when={highlights().length}>
          <View class="gap-1.5" testID="updates-highlights">
            <Each of={highlights()} key={(_, index) => index}>{(line) => (
              <View class="min-w-0 flex-row gap-2">
                <LineMark><View class="size-1 rounded-full bg-fg-4" /></LineMark>
                <Txt tone="2" grow lines={compact() ? 1 : 2}>{line()}</Txt>
              </View>
            )}</Each>
            <If when={omitted() > 0}>
              <Txt size="small" tone="3">{tn("updates.moreChanges", omitted())}</Txt>
            </If>
          </View>
        </If>
        <If when={rows().length}>
          <View class="gap-1.5 border-t border-line-1 pt-2.5">
            <Each of={rows()} key={(row) => row.id}>{(row) => (
              <View class="min-w-0 flex-row items-center gap-2">
                <Icon name={row().icon} size={14} tone="3" />
                <Txt size="small" grow lines={1}>{row().name}</Txt>
                <Txt size="small" tone="3" shrink lines={1} tabular>{row().versions}</Txt>
              </View>
            )}</Each>
            <If when={remaining() > 0}><Txt size="small" tone="3">{tn("updates.moreTargets", remaining())}</Txt></If>
          </View>
        </If>
        <If when={!targets().length && !updates().appTarget ? manual() : undefined}>
          {(row) => <Txt size="small" tone="2" lines={2}>{updateMachineName(row().envId, row().label)}</Txt>}
        </If>
        <If when={interrupted() > 0}>
          <Txt size="small" tone="warning" lines={2}>{tn("updates.interrupted", interrupted())}</Txt>
        </If>
        <If when={props.sidebar}>
          <Txt size="small" tone="3">{t("updates.previewHint")}</Txt>
        </If>
      </View>
    </HintPanel>
  );
}
