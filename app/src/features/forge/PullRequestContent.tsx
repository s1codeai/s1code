import { openUrl, View, type JSX } from "nsh";
import { t } from "nsh/i18n";
import { formatAge } from "../../i18n/format";
import type { PullRequestCheckStatus, PullRequestPanelView } from "../../store/types";
import { failingCheck } from "./handoff";
import { Button } from "../../ui/Button";
import { Icon } from "../../ui/Icon";
import { Markdown } from "../../ui/Markdown";
import { Tip } from "../../ui/Tip";
import { Txt } from "../../ui/Txt";
import { VirtualRows } from "../../ui/VirtualRows";
import { openWebLink } from "../thread/open";

export function ageOf(value?: string | null) {
  const at = value ? Date.parse(value) : NaN;
  return Number.isFinite(at) ? formatAge(at, Date.now()) : "";
}

function openWeb(url: string) {
  if (/^https?:\/\//i.test(url)) void openUrl(url);
}

function PanelEmpty(props: { text: string }) {
  return <Txt tone="3" size="small">{props.text}</Txt>;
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

type Check = PullRequestPanelView["checks"][number];

const checkAppearance = {
  pending: { icon: "pending", tone: "warning", order: 2 },
  actionRequired: { icon: "alert-circle", tone: "warning", order: 1 },
  success: { icon: "check-circle", tone: "success", order: 3 },
  failure: { icon: "alert-circle", tone: "destructive", order: 0 },
  skipped: { icon: "stop", tone: "3", order: 5 },
  neutral: { icon: "info", tone: "3", order: 6 },
  cancelled: { icon: "stop", tone: "warning", order: 4 },
} as const;

export function checksSummary(checks: Check[]) {
  if (!checks.length) return t("pr.noChecks");
  const failed = checks.filter(failingCheck).length;
  const pending = checks.filter(({ status }) => status === "pending").length;
  const passed = checks.filter(({ status }) => status === "success").length;
  const skipped = checks.filter(({ status }) => status === "skipped").length;
  const total = checks.length;
  if (failed) return withSkipped(t("forge.checksFailedCount", { count: failed, total }), skipped);
  if (pending) return withSkipped(t("forge.checksPendingCount", { count: pending, total }), skipped);
  return withSkipped(t("forge.checksPassedCount", { count: passed, total }), skipped);
}

function withSkipped(summary: string, skipped: number) {
  return skipped ? t("forge.checksWithSkipped", { summary, count: skipped }) : summary;
}

function CheckRow(props: { check: Check; onFix?: (check: Check) => void }) {
  const appearance = () => checkAppearance[props.check.status];
  const state = () => props.check.placeholder ? t("pr.placeholderCheck") : checkLabel[props.check.status]();
  const detail = () => [props.check.description, requirementLabel(props.check.required)].filter(Boolean).join(" · ");
  return <View class="min-h-6 min-w-0 flex-row items-center gap-1.5" tooltip={detail() ? <Tip label={props.check.name} detail={detail()} /> : undefined}>
    <Icon name={appearance().icon} size={14} tone={appearance().tone} />
    <Txt size="small" grow shrink lines={1}>{props.check.name}</Txt>
    <Txt size="small" tone={appearance().tone}>{state()}</Txt>
    <If when={failingCheck(props.check) && props.onFix}>
      <Button size="small" icon="tool" testID="pr-fix-check" label={t("forge.fixCheck")} onPress={() => props.onFix?.(props.check)} />
    </If>
    <If when={props.check.url}>{(url) => <Button size="small" label={t("forge.checkDetails")} onPress={() => openWeb(url())} />}</If>
  </View>;
}

export function PullRequestRows(props: { panel: PullRequestPanelView; section: "commits" | "checks" | "reviews"; onFixCheck?: (check: Check) => void }) {
  const content: Record<typeof props.section, () => JSX.Element> = {
    commits: () => <If when={props.panel.commits.length} else={<PanelEmpty text={t("diff.scope.noCommits")} />}>
      <VirtualRows each={props.panel.commits} keyExtractor={(commit) => commit.sha} estimatedItemSize={56} contentClass="gap-2">
        {(commit) => (
          <View class="min-w-0 gap-0.5 border-b border-line-1 py-2">
            <Txt weight="medium">{commit().title}</Txt>
            <Txt tone="3" size="small">{[commit().sha.slice(0, 7), commit().author].filter(Boolean).join(" · ")}</Txt>
          </View>
        )}
      </VirtualRows>
    </If>,
    checks: () => <>
      <If when={props.panel.checksComplete !== true}><Txt tone="warning" size="small">{t("pr.checksIncomplete")}</Txt></If>
      <If when={props.panel.checksComplete && !props.panel.checks.length}><PanelEmpty text={t("pr.noChecks")} /></If>
      <VirtualRows each={[...props.panel.checks].sort((a, b) => Number(failingCheck(b)) - Number(failingCheck(a)) || checkAppearance[a.status].order - checkAppearance[b.status].order)}
        keyExtractor={(check) => check.runId ?? JSON.stringify([check.name, check.url])} estimatedItemSize={26} contentClass="gap-1">
        {(check) => <CheckRow check={check()} onFix={props.onFixCheck} />}
      </VirtualRows>
    </>,
    reviews: () => <If when={props.panel.reviews.length} else={<PanelEmpty text={t("pr.noReviews")} />}>
      <VirtualRows each={props.panel.reviews} keyExtractor={(review) => review.id} estimatedItemSize={88} contentClass="gap-2">
        {(review) => (
          <View class="min-w-0 gap-1.5 border-b border-line-1 py-2">
            <View class="min-w-0 flex-row flex-wrap items-center gap-2">
              <Txt size="small" weight="medium">{review().author ?? t("pr.unknownAuthor")}</Txt>
              <If when={review().path}>
                {(path) => <Txt tone="3" size="small">{review().line ? `${path()}:${review().line}` : path()}</Txt>}
              </If>
              <If when={review().createdAt}>
                <Txt tone="3" size="small">{ageOf(review().createdAt)}</Txt>
              </If>
              <If when={review().state}>
                {(state) => <Txt tone="3" size="small">{reviewStatus(state())}</Txt>}
              </If>
            </View>
            <If when={review().body}>{(body) => <Markdown text={body()} size="small" onLinkPress={openWebLink} />}</If>
          </View>
        )}
      </VirtualRows>
    </If>,
  };
  return content[props.section]();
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
