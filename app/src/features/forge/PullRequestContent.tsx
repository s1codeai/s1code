import { openUrl, resource, Scroll, signal, View, type JSX } from "nsh";
import { t } from "nsh/i18n";
import { formatAge } from "../../i18n/format";
import { settingsIn } from "../../store/session";
import type { PullRequestCheckStatus, PullRequestPanelView } from "../../store/types";
import { Button } from "../../ui/Button";
import { IconButton } from "../../ui/IconButton";
import { Markdown } from "../../ui/Markdown";
import { Swap } from "../../ui/motion";
import { PatchView, type DiffViewRef } from "../../ui/PatchView";
import { Pressable } from "../../ui/Pressable";
import { Txt } from "../../ui/Txt";
import { jumpToGuide, type GuideJump } from "./guide/position";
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

export function PullRequestCode(props: { patch: string; envId: string; jump?: GuideJump }) {
  const split = signal(false);
  const whitespace = signal(false);
  const showFiles = signal(false);
  const view = signal<DiffViewRef | null>(null);
  const located = resource(() => {
    const reader = view();
    return reader && props.jump ? { reader, patch: props.patch, jump: props.jump } : null;
  }, ({ reader, patch, jump }) => jumpToGuide(reader, patch, jump));
  const files = resource(() => {
    const reader = view();
    return showFiles() && reader ? { reader, patch: props.patch } : null;
  }, ({ reader }) => reader.files());
  return (
    <If when={props.patch} else={<View class="px-4 py-3"><PanelEmpty text={t("pr.noChanges")} /></View>}>
      <If when={props.patch.startsWith("diff --git ")} else={
        <Scroll class="min-h-0 flex-1" contentClass="px-4 py-3">
          <Txt size="code">{props.patch}</Txt>
        </Scroll>
      }>
        <View class="min-h-0 min-w-0 flex-1">
          <View class="shrink-0 flex-row flex-wrap items-center gap-1 border-b border-line-1 px-3 py-1">
            <Button size="small" label={t("workbench.files")} icon="file-tree" selected={showFiles()}
              testID="pr-code-files" onPress={() => showFiles.update((value) => !value)} />
            <Button size="small" label={t("diff.split")} icon="diff-split" selected={split()}
              onPress={() => split.update((value) => !value)} />
            <Button size="small" label={t("diff.ignoreWhitespace")} selected={whitespace()}
              onPress={() => whitespace.update((value) => !value)} />
          </View>
          <If when={props.jump && !located.loading() ? props.jump : undefined}>
            {(jump) => <View class="shrink-0 px-4 py-1">
              <Txt size="small" lines={1} tone={located() && !located.error() ? "2" : "warning"} testID="pr-guide-location">
                {located() && !located.error() ? [jump().path, jump().range?.start].filter(Boolean).join(":") : t("guide.missing")}
              </Txt>
            </View>}
          </If>
          <If when={showFiles()}>
            <Scroll class="max-h-28 shrink-0 border-b border-line-1" contentClass="px-3 py-1">
              <If when={files.error()}>
                <View class="flex-row items-center gap-1">
                  <Txt size="small" tone="3">{t("pr.loadFailed")}</Txt>
                  <Button size="small" label={t("forge.retry")} onPress={() => files.refetch()} />
                </View>
              </If>
              <Each of={files() ?? []} key={(file) => file.path}>
                {(file) => <Pressable shape="row" label={file().path} onPress={() => view()?.scrollToFile(file().path)}>
                  <View class="px-2 py-1"><Txt size="small" tone="2" lines={1}>{file().path}</Txt></View>
                </Pressable>}
              </Each>
            </Scroll>
          </If>
          <PatchView patch={props.patch} layout={split() ? "split" : "unified"} colorScheme={settingsIn(props.envId).diff.colorScheme}
            softWrap={false} ignoreWhitespace={whitespace()} viewRef={view.set} testID="pr-changes" />
        </View>
      </If>
    </If>
  );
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

export function PullRequestRows(props: { panel: PullRequestPanelView; section: "commits" | "checks" | "reviews" }) {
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
      <Each of={props.panel.checks} key={(check) => check.runId ?? JSON.stringify([check.name, check.url])}>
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

function reviewStatus(state: string) {
  return reviewLabels[state]?.() ?? state;
}
