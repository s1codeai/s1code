import { computed, resource, signal, View } from "nsh";
import { t } from "nsh/i18n";
import { task, watch } from "../../lib/reactive";
import { snapshotResource } from "../../lib/snapshot";
import { failureText } from "../../shared/failures";
import { threadTitle } from "../../shared/names";
import { decideMove, moveOptions, peerLinks, recentMoveOptions } from "../../store/environments";
import { environmentOf, hasPermission, hostKey, projectOf, threadKey, threadOf, workspacesIn } from "../../store/session";
import type { MoveTarget, ThreadView } from "../../store/types";
import { Button } from "../../ui/Button";
import { Dialog } from "../../ui/Dialog";
import { Icon } from "../../ui/Icon";
import { RadioRows } from "../../ui/Radio";
import { Select } from "../../ui/Select";
import { SettingCard, SettingRow } from "../../ui/Setting";
import { busyStatus, errorStatus, StatusLine } from "../../ui/Status";
import { Txt } from "../../ui/Txt";
import { SkeletonRows } from "../../ui/Skeleton";
import { accessLabels, LinkDialog } from "../environments/LinkedMachines";
import { addProjectTarget } from "../newthread/actions";
import { githubCheckout } from "../newthread/projectQuery";
import { chosenTarget, moveError, moveProblem, moveRequest, permitted, type MoveRequest } from "./move";

function ChooseMachine(props: { request: MoveRequest; thread: ThreadView }) {
  const picked = signal<string | undefined>(props.request.preferred);
  const project = signal<string | undefined>(undefined);
  const adding = signal(false);
  const waiting = signal<{ env: string; project: string } | null>(null);
  const error = signal<string | null>(null);
  const notice = signal<string | null>(null);
  const source = () => props.thread.envId;
  const host = () => environmentOf(source());
  const result = snapshotResource(() => JSON.stringify([threadKey(props.request), props.request.card ?? null]),
    () => recentMoveOptions(props.request, props.request.card), () => moveOptions(props.request, props.request.card));
  const available = () => result()?.targets ?? [];
  const destination = computed(() => chosenTarget(available(), picked(), !!props.request.card));
  const label = (option: MoveTarget) => option.reason ? moveProblem[option.reason]() : accessLabels[option.access]();
  const disabled = (option: MoveTarget) => !!option.reason && option.reason !== "project";
  const projects = () => destination()?.projects ?? [];
  const selected = () => projects().find(item => item.id === (project() ?? destination()?.selected));
  const missing = () => destination()?.reason === "project";
  const canAdd = () => {
    const env = destination()?.envId;
    return !!env && missing() && hasPermission(hostKey(env), "operate");
  };
  const adopting = () => {
    const target = destination();
    if (!target || target.reason || target.access === "fullAccess" || props.thread.busy) return false;
    const key = hostKey(target.envId);
    return environmentOf(key)?.threadHandoff && permitted(key);
  };
  const canStart = () => {
    const target = destination();
    return target && !disabled(target) && permitted(source()) && !result.loading() && !waiting() &&
      (canAdd() || (!missing() && (result()?.scratch || !!selected())));
  };
  const choose = (env: string) => {
    error.set(null);
    project.set(undefined);
    picked.set(env);
  };
  const links = resource(() => adding() && source(), (env) => peerLinks(env));
  const close = () => moveRequest.set(null);
  const move = task(async (envId: string, projectId?: string) => {
    const request = props.request;
    error.set(null);
    const response = await decideMove(request, { action: "start", environmentId: envId, projectId, itemId: request.card });
    if (moveRequest() !== request) return;
    const issue = moveError(response);
    if (issue) error.set(issue);
    else close();
  });
  const added = computed(() => {
    const info = waiting();
    return info && workspacesIn(hostKey(info.env)).find(item => item.projectId === info.project);
  });
  watch(added, (created) => {
    const info = waiting();
    if (!info || !created || created.cloneStatus?.phase === "running") return;
    waiting.set(null);
    if (created.cloneStatus?.phase === "failed" || created.cloneStatus?.phase === "cancelled") {
      error.set(t("move.projectFailed"));
      return;
    }
    void move(info.env, info.project);
  });
  const submit = () => {
    const target = destination();
    if (!target || !canStart() || move.busy()) return;
    if (!canAdd()) return void move(target.envId, selected()?.id);
    const repository = githubCheckout(projectOf(props.thread)?.repositoryIdentity?.canonicalKey);
    addProjectTarget.set({
      envId: hostKey(target.envId), destinations: [hostKey(target.envId)], source: repository ? "clone" : "folder", repository,
      onReady: (id) => waiting.set({ env: target.envId, project: id }),
    });
  };
  const problem = () => error() ?? moveError(result()) ?? (!permitted(source()) ? t("move.noAccess") : null)
    ?? (adding() && links()?.error ? failureText(links()?.error) : null);
  const busy = () => move.busy() || links.loading();
  const title = () => {
    if (canAdd()) return t("move.add");
    const target = destination();
    return target ? t("move.to", { name: target.label }) : t("move.confirm");
  };
  const status = () => {
    return waiting() ? busyStatus(t("move.adding")) : errorStatus(problem());
  };
  const linking = () => adding() && !links.loading() && links()?.supported && !links()?.error ? host() : undefined;
  return (
    <If when={linking()} else={
      <Dialog open={!addProjectTarget()} title={t("move.title")} testID="move-dialog" busy={busy()}
        dismissLabel={t("common.cancel")} dismissTestID="move-dialog-close" onOpenChange={open => { if (!open) close(); }}
        onSubmit={submit} actions={<Button variant="solid" label={title()} cut testID="move-submit"
          disabled={!canStart() || busy()} busy={move.busy()} onPress={submit} />}>
        <View class="gap-1.5">
          <View class="min-w-0 flex-row items-center gap-2">
            <Icon name="chat" size={16} tone="3" />
            <Txt weight="medium" lines={1} shrink>{threadTitle(props.thread)}</Txt>
          </View>
          <Txt tone="2" size="small">{result()?.scratch ? t("move.scratch") : t("move.hint")}</Txt>
          <If when={adopting()}><Txt tone="3" size="small">{t("move.takeOver")}</Txt></If>
          <If when={destination()?.access === "fullAccess" && !environmentOf(hostKey(destination()?.envId ?? ""))}>
            <Txt tone="3" size="small">{t("move.auto")}</Txt>
          </If>
        </View>
        <If when={!result()}>
          <SettingCard><SkeletonRows look="setting" count={2} label={t("move.loading")} testID="move-loading" /></SettingCard>
        </If>
        <If when={available().length > 0}>
          <SettingCard>
            <RadioRows testID="move-destination" label={t("peer.destination")} value={destination()?.envId ?? ""}
              disabled={busy() || !!waiting()} onChange={choose}
              options={available().map(option => ({ label: option.label, value: option.envId, disabled: disabled(option), description: label(option) }))} />
          </SettingCard>
        </If>
        <If when={!result()?.scratch && projects().length > 0}>
          <SettingCard>
            <SettingRow dense title={t("move.project")} description={selected()?.root}>
              <Select label={t("move.project")} testID="move-project" disabled={busy()} value={selected()?.id ?? ""}
                options={[
                  ...(!selected() ? [{ value: "", label: t("move.select"), disabled: true }] : []),
                  ...projects().map(item => ({ value: item.id, label: item.name, description: item.root })),
                ]} onChange={project.set} />
            </SettingRow>
          </SettingCard>
        </If>
        <If when={result() && !available().length && !problem()}>
          <Txt size="small" tone="2">{t("move.none")}</Txt>
        </If>
        <View class="flex-row flex-wrap items-center justify-between gap-2">
          <Button testID="move-link" variant="ghost" icon="plus" label={t("peer.add")} busy={links.loading()} disabled={move.busy() || !!waiting() || !permitted(source())}
            onPress={() => { error.set(null); adding.set(true); }} />
          <Button testID="move-refresh" variant="ghost" label={t("connect.refresh")} busy={result.loading()} disabled={busy() || !!waiting()}
            onPress={() => { error.set(null); adding.set(false); result.refetch(); }} />
        </View>
        <If when={props.request.instructions}>{(instructions) => (
          <View class="min-w-0 gap-1.5 border-t border-line-1 pt-2" testID="move-instructions">
            <Txt size="small" weight="medium">{t("move.instructions")}</Txt>
            <Txt size="small" tone="2">{instructions()}</Txt>
          </View>
        )}</If>
        <StatusLine status={status()} hint={notice() ?? undefined} multiline />
      </Dialog>
    }>
      {(env) => <LinkDialog forHandoff env={env()} links={links()?.links ?? []} close={() => adding.set(false)}
        linked={(text, id) => { adding.set(false); notice.set(text); choose(id); result.refetch(); }} />}
    </If>
  );
}

export function HandoffDialogHost() {
  const thread = () => {
    const ref = moveRequest();
    return ref && threadOf(ref.threadId, ref.envId);
  };
  return <If when={moveRequest()}>{(request) => <If when={thread()}>
    {(live) => <ChooseMachine request={request()} thread={live()} />}
  </If>}</If>;
}
