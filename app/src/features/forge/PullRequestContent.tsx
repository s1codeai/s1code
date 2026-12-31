import { computed, openUrl, View } from "nsh";
import { t } from "nsh/i18n";
import { formatAge, formatDuration } from "../../i18n/format";
import type { PullRequestCheckStatus, PullRequestPanelView } from "../../store/types";
import { failingCheck } from "./handoff";
import { Button } from "../../ui/Button";
import { IconButton } from "../../ui/IconButton";
import { ListItem } from "../../ui/ListItem";
import { Icon } from "../../ui/Icon";
import { Swap } from "../../ui/motion";
import { Tip } from "../../ui/Tip";
import { Txt } from "../../ui/Txt";
import { VirtualRows } from "../../ui/VirtualRows";

export function ageOf(value?: string | null, style: "long" | "ago" = "long") {
  const at = value ? Date.parse(value) : NaN;
  return Number.isFinite(at) ? formatAge(at, Date.now(), style) : "";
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

export function CheckMark(props: { status: PullRequestCheckStatus; size: 14 | 16 }) {
  return <Swap value={props.status}>
    <Icon name={checkAppearance[props.status].icon} size={props.size} tone={checkAppearance[props.status].tone} />
  </Swap>;
}

export function CheckRow(props: { check: Check; onFix?: (check: Check) => void; duration?: number }) {
  const state = () => props.check.placeholder ? t("pr.placeholderCheck") : checkLabel[props.check.status]();
  const detail = () => [state(), props.check.description, requirementLabel(props.check.required)].filter(Boolean).join(", ");
  const fix = () => failingCheck(props.check) && props.onFix;
  const actionable = computed(() => Boolean(fix() || props.check.url));
  const rest = () => {
    if (props.duration !== undefined) return formatDuration(props.duration);
    return props.check.status === "failure" || props.check.status === "success" ? "" : state();
  };
  return <ListItem label={props.check.name} focusable={actionable()}
    leading={<CheckMark status={props.check.status} size={16} />}
    tooltip={<Tip label={props.check.name} detail={detail()} />} actionsOverlay
    trailingLabel={<View class="items-end" classList={{ "min-w-16": !!fix() }}>
      <Txt size="small" tone="3" tabular>{rest()}</Txt>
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
    <VirtualRows each={sortedChecks(props.panel.checks)} keyExtractor={checkKey} estimatedItemSize={26} contentClass="gap-1">
      {(check) => <CompactCheck check={check()} onFix={props.onFixCheck} />}
    </VirtualRows>
  </>;
}

function CompactCheck(props: { check: Check; onFix?: (check: Check) => void }) {
  const appearance = () => checkAppearance[props.check.status];
  const state = () => props.check.placeholder ? t("pr.placeholderCheck") : checkLabel[props.check.status]();
  const detail = () => [state(), props.check.description, requirementLabel(props.check.required)].filter(Boolean).join(", ");
  return <View class="min-h-6 min-w-0 flex-row items-center gap-1.5" tooltip={<Tip label={props.check.name} detail={detail()} />}>
    <Icon name={appearance().icon} size={14} tone={appearance().tone} />
    <Txt size="small" grow shrink lines={1}>{props.check.name}</Txt>
    <Txt size="small" tone={appearance().tone}>{state()}</Txt>
    <If when={failingCheck(props.check) && props.onFix}>
      <Button size="small" icon="tool" testID="pr-fix-check" label={t("forge.fixCheck")} onPress={() => props.onFix?.(props.check)} />
    </If>
    <If when={props.check.url}>{(url) => <Button size="small" label={t("forge.checkDetails")} onPress={() => openWeb(url())} />}</If>
  </View>;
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
