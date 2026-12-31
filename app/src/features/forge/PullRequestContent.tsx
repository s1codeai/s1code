import { computed, openUrl, View } from "nsh";
import { t } from "nsh/i18n";
import { formatAge, formatDuration } from "../../i18n/format";
import type { PullRequestCheckStatus, PullRequestPanelView } from "../../store/types";
import { sidebarNow } from "../sidebar/view";
import { failingCheck } from "./handoff";
import { Button } from "../../ui/Button";
import { IconButton } from "../../ui/IconButton";
import { isNarrow } from "../../ui/layout";
import { Elapsed } from "../../ui/Elapsed";
import { ListItem } from "../../ui/ListItem";
import { Icon } from "../../ui/Icon";
import { Spinner, Swap } from "../../ui/motion";
import { Tip } from "../../ui/Tip";
import { Txt } from "../../ui/Txt";
import { VirtualRows } from "../../ui/VirtualRows";

export function ageOf(value?: string | null, style: "long" | "ago" = "long") {
  const at = value ? Date.parse(value) : NaN;
  return Number.isFinite(at) ? formatAge(at, sidebarNow(), style) : "";
}

function openWeb(url: string) {
  if (/^https?:\/\//i.test(url)) void openUrl(url);
}

const checkLabel: Record<PullRequestCheckStatus, () => string> = {
  pending: () => t("pr.pending"),
  actionRequired: () => t("pr.actionRequired"),
  success: () => t("pr.passing"),
  failure: () => t("pr.failing"),
  skipped: () => t("pr.skipped"),
  neutral: () => t("pr.neutral"),
  cancelled: () => t("pr.cancelled"),
};

function requirementLabel(required: boolean | null | undefined) {
  if (required == null) return null;
  return required ? t("pr.requiredCheck") : t("pr.optionalCheck");
}

export type Check = PullRequestPanelView["checks"][number];

export const sortedChecks = (checks: Check[]) => [...checks].sort((a, b) =>
  Number(failingCheck(b)) - Number(failingCheck(a)) || checkAppearance[a.status].order - checkAppearance[b.status].order);

export const checkKey = (check: Check) => check.runId ?? JSON.stringify([check.name, check.url]);

export function checksState(checks: Check[]): PullRequestCheckStatus {
  if (checks.some((check) => check.status === "failure" && !check.placeholder)) return "failure";
  if (checks.some((check) => check.status === "actionRequired" && !check.placeholder)) return "actionRequired";
  if (checks.some((check) => check.status === "cancelled" && !check.placeholder)) return "cancelled";
  if (checks.some((check) => check.status === "pending")) return "pending";
  return checks.some((check) => check.status === "success") ? "success" : "neutral";
}

export const checkAppearance = {
  pending: { icon: "pending", tone: "warning", order: 2 },
  actionRequired: { icon: "alert-circle", tone: "warning", order: 1 },
  success: { icon: "check-circle", tone: "success", order: 3 },
  failure: { icon: "alert-circle", tone: "destructive", order: 0 },
  skipped: { icon: "stop", tone: "3", order: 5 },
  neutral: { icon: "info", tone: "3", order: 6 },
  cancelled: { icon: "stop", tone: "warning", order: 4 },
} as const;

export const skippedChecks = (checks: Check[]) => checks.filter(({ status }) => status === "skipped").length;

export function checksHeadline(checks: Check[]) {
  if (!checks.length) return t("pr.noChecks");
  const failed = checks.filter(failingCheck).length;
  const pending = checks.filter(({ status }) => status === "pending").length;
  const passed = checks.filter(({ status }) => status === "success").length;
  const total = checks.length;
  if (failed) return t("forge.checksFailedCount", { count: failed, total });
  if (pending) return t("forge.checksPendingCount", { count: pending, total });
  return t("forge.checksPassedCount", { count: passed, total });
}

export function checksSummary(checks: Check[]) {
  const skipped = skippedChecks(checks);
  return skipped ? t("forge.checksWithSkipped", { summary: checksHeadline(checks), count: skipped }) : checksHeadline(checks);
}

export function CheckMark(props: { status: PullRequestCheckStatus; size: 14 | 16; expected?: boolean }) {
  const appearance = () => checkAppearance[props.status];
  const running = () => props.status === "pending" && !props.expected;
  return <Swap value={`${props.status}:${running()}`}>
    <If when={running()} else={<Icon name={appearance().icon} size={props.size} tone={appearance().tone} />}>
      <Spinner size={props.size} tone="warning" testID="pr-check-running" />
    </If>
  </Swap>;
}

const timedStatuses: readonly PullRequestCheckStatus[] = ["success", "failure", "cancelled"];

export function checkTime(check: Check): { since?: number; took?: number } {
  const start = Date.parse(check.startedAt ?? "");
  if (check.status === "pending") return Number.isFinite(start) ? { since: start } : {};
  const took = Date.parse(check.completedAt ?? "") - start;
  return timedStatuses.includes(check.status) && took > 0 ? { took } : {};
}

function CheckNote(props: { check: Check }) {
  const time = () => checkTime(props.check);
  const text = () => {
    const { took } = time();
    if (took !== undefined) return formatDuration(took);
    return props.check.status === "failure" || props.check.status === "success" ? "" : checkState(props.check);
  };
  return <If when={time().since} else={<Txt size="small" tone="3" tabular>{text()}</Txt>}>
    {(since) => <Elapsed since={since()} testID="pr-check-elapsed" />}
  </If>;
}

const checkState = (check: Check) => check.placeholder ? t("pr.placeholderCheck") : checkLabel[check.status]();
const checkDetail = (check: Check) => [checkState(check), check.description, requirementLabel(check.required)].filter(Boolean).join(", ");

export function CheckRow(props: { check: Check; onFix?: (check: Check) => void }) {
  const fix = () => failingCheck(props.check) && props.onFix;
  const actionable = computed(() => Boolean(fix() || props.check.url));
  return <ListItem label={props.check.name} focusable={actionable()}
    leading={<CheckMark status={props.check.status} size={16} expected={props.check.placeholder === true} />}
    tooltip={<Tip label={props.check.name} detail={checkDetail(props.check)} />} actionsOverlay
    accessory={<If when={isNarrow()}><CheckNote check={props.check} /></If>}
    trailingLabel={<View class="items-end" classList={{ "min-w-16": !!fix() }}>
      <CheckNote check={props.check} />
    </View>}
    actions={actionable() ? <>
      <If when={fix()}>
        <Button variant="outline" testID="pr-fix-check" label={t("forge.fixCheck")} onPress={() => props.onFix?.(props.check)} />
      </If>
      <If when={props.check.url}>
        {(url) => <IconButton icon="external" label={t("pr.checkExternal")} onPress={() => openWeb(url())} />}
      </If>
    </> : undefined} />;
}

export function CheckRows(props: { panel: PullRequestPanelView; onFixCheck?: (check: Check) => void }) {
  return <>
    <If when={props.panel.checksComplete !== true}><Txt tone="warning" size="small">{t("pr.checksIncomplete")}</Txt></If>
    <If when={props.panel.checksComplete && !props.panel.checks.length}><Txt tone="3" size="small">{t("pr.noChecks")}</Txt></If>
    <View class="-mx-2">
      <VirtualRows each={sortedChecks(props.panel.checks)} keyExtractor={checkKey} estimatedItemSize={28}>
        {(check) => <CheckRow check={check()} onFix={props.onFixCheck} />}
      </VirtualRows>
    </View>
  </>;
}

const reviewLabels: Partial<Record<string, () => string>> = {
  APPROVED: () => t("pr.approved"),
  CHANGES_REQUESTED: () => t("pr.changesRequested"),
  DISMISSED: () => t("pr.dismissed"),
  PENDING: () => t("pr.pending"),
  COMMENTED: () => t("pr.commented"),
};

export function reviewStatus(state: string) {
  return reviewLabels[state]?.() ?? state;
}
