import { openUrl, View, type JSX } from "nsh";
import { t } from "nsh/i18n";
import { formatAge } from "../../i18n/format";
import type { PanelCheckView, PullRequestCheckStatus, PullRequestPanelView } from "../../store/types";
import { failingCheck } from "./handoff";
import { Button } from "../../ui/Button";
import { IconButton } from "../../ui/IconButton";
import { Markdown } from "../../ui/Markdown";
import { Swap } from "../../ui/motion";
import { Txt } from "../../ui/Txt";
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

export function PullRequestRows(props: { panel: PullRequestPanelView; section: "commits" | "checks" | "reviews"; onFix?: (check: PanelCheckView) => void }) {
  const content: Record<typeof props.section, () => JSX.Element> = {
    commits: () => <If when={props.panel.commits.length} else={<PanelEmpty text={t("diff.scope.noCommits")} />}>
      <Each of={props.panel.commits} key={(commit) => commit.sha}>
        {(commit) => (
          <View class="min-w-0 gap-0.5 border-b border-line-1 py-2">
            <Txt weight="medium">{commit().title}</Txt>
            <Txt tone="3" size="small">{[commit().sha.slice(0, 7), commit().author].filter(Boolean).join(" · ")}</Txt>
          </View>
        )}
      </Each>
    </If>,
    checks: () => <>
      <If when={props.panel.checksComplete !== true}><Txt tone="warning" size="small">{t("pr.checksIncomplete")}</Txt></If>
      <If when={props.panel.checksComplete && !props.panel.checks.length}><PanelEmpty text={t("pr.noChecks")} /></If>
      <Each of={props.panel.checks.slice().sort((a, b) => Number(failingCheck(b)) - Number(failingCheck(a)))} key={(check) => check.runId ?? JSON.stringify([check.name, check.url])}>
        {(check) => (
          <View class="min-w-0 flex-row items-center gap-2 border-b border-line-1 py-2">
            <View class="min-w-0 flex-1 gap-0.5">
              <Txt weight="medium">{check().name}</Txt>
              <Swap value={check().status} kind="fade" class="self-start">
                <Txt size="small" tone={check().status === "failure" ? "destructive" : "3"}>
                  {[check().placeholder ? t("pr.placeholderCheck") : checkLabel[check().status](),
                    requirementLabel(check().required)].filter(Boolean).join(" · ")}
                </Txt>
              </Swap>
              <If when={check().description}>{(description) => <Txt size="small" tone="3">{description()}</Txt>}</If>
            </View>
            <If when={props.onFix && failingCheck(check())}>
              <Button size="small" icon="tool" label={t("review.fixJob")} testID="pr-fix-check" onPress={() => props.onFix?.(check())} />
            </If>
            <If when={check().url}>{(url) => <IconButton icon="external" label={t("pr.openOnGitHub")} onPress={() => openWeb(url())} />}</If>
          </View>
        )}
      </Each>
    </>,
    reviews: () => <If when={props.panel.reviews.length} else={<PanelEmpty text={t("pr.noReviews")} />}>
      <Each of={props.panel.reviews} key={(review) => review.id}>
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
      </Each>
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
