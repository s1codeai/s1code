import type { Page } from "@playwright/test";
import { seededThread, type Snapshot } from "./checkout";
import { call } from "./daemon";

export type Check = { name: string; status: string; started_at?: string; completed_at?: string; url?: string; required?: boolean; description?: string; placeholder?: boolean; run_id?: string };

export const pullUrl = "https://github.com/example/repo/pull/9";
export const pullTitle = "Validate the marker";
export const issueUrl = "https://github.com/example/repo/issues/3";
export const headSha = "a".repeat(40);

export async function linkedReview(page: Page, baseURL: string, start = Date.now()) {
  const env = await call<Snapshot & { projects: { name: string }[] }>(baseURL, "env.subscribe");
  const project = env.result?.projects.find(({ name }) => name === "repo");
  if (!project) throw new Error("missing workspace");
  const at = (ago: number) => new Date(start - ago * 1000).toISOString();
  const repository = { project_id: project.project_id, project_name: "repo", host: "github.com", name: "example/repo" };
  const snapshot = { title: pullTitle, state: "open", is_draft: false, base_branch: "main", head_branch: "feature/marker", mergeability: "mergeable",
    checks_state: "pending", updated_at: at(180), synced_at: at(0), comment_count: 0, additions: 42, deletions: 7, author: { login: "viewer" } };
  const activity = { comments: [] as object[], threads: [] as object[], commits: [] as object[], check_runs: [] as object[], reactions: [] };
  const state = {
    snapshot, activity, body: "Check the marker.", issueBody: "An issue to review.", checks: [] as Check[], permissions: {} as object, labels: [] as string[],
    reads: 0, activityReads: 0, push: () => {}, at,
  };
  const pull = { host: repository.host, repository: repository.name, number: 9, url: pullUrl };
  const issueKey = { tracker: "github", host: repository.host, scope: repository.name, key: "3" };
  const issue = { display_key: "#3", title: "Review the marker", state: { category: "open", name: "Open" }, author: "reporter", assignees: [], labels: [],
    updated_at: at(120), comment_count: 0 };
  await page.routeWebSocket("**/s1-dev/socket?*", (route) => {
    const server = route.connectToServer();
    let seq = 0;
    server.onMessage((data) => {
      const frame = JSON.parse(String(data));
      if (frame.result?.env_seq != null) seq = frame.result.env_seq;
      if (frame.stream === "env") frame.seq = seq = Math.max(seq + 1, frame.seq);
      const threads = frame.result?.threads ?? (frame.event?.type === "thread_upserted" ? [frame.event.thread] : []);
      for (const thread of threads) {
        if (thread.project_id !== project.project_id || thread.title !== seededThread) continue;
        thread.pull_requests = [{ ...pull, source: "manual", linked_at: at(600), snapshot }];
        state.push = () => {
          thread.updated_at += 1;
          route.send(JSON.stringify({ stream: "env", seq: ++seq, event: { type: "thread_upserted", thread } }));
        };
      }
      route.send(JSON.stringify(frame));
    });
    route.onMessage((data) => {
      const { id, op, params } = JSON.parse(String(data));
      const send = (result: object | null) => route.send(JSON.stringify({ id, ok: true, result }));
      const answers: Record<string, () => object | null> = {
        "sourceControl.list": () => {
          const item = params.filters.kind === "pull_requests"
            ? { kind: "pull_request", value: { identity: pull, snapshot, head_sha: headSha, requested_viewer: false, created_at: at(600), labels: state.labels } }
            : { kind: "issue", value: { number: 3, key: issueKey, url: issueUrl, summary: issue, created_at: at(600) } };
          return { project_count: 1, repositories: [repository], entries: [{ repository, item }], failures: [], next_cursors: {}, viewers: { "github.com": "viewer" } };
        },
        "sourceControl.pullRequest.activity": () => {
          state.activityReads++;
          return activity;
        },
        "sourceControl.pullRequest.filesViewed": () => ({ files: [], truncated: false }),
        "sourceControl.pullRequest.reviewGuide": () => ({ current_head_sha: headSha, can_generate: false }),
        "sourceControl.issue.get": () => ({ ...issue, states: [issue.state], can_set_state: false, created_at: at(600), body: state.issueBody,
          comments: [], comments_truncated: false, linked_pull_requests: [] }),
        "sourceControl.issue.timeline": () => ({ events: [], reactions: [], viewer: "viewer", can_edit: false, can_label: false, can_assign: false, can_comment: false }),
        "pull_request.panel_stack": () => null,
      };
      if (op === "sourceControl.pullRequest.get" || op === "pull_request.panel") {
        state.reads++;
        send({ snapshot, checks: state.checks, checks_complete: true, platform_allows_merge: true, version: "v1", merge_methods: ["squash"],
          can_mark_ready: false, commits: [], reviews: [], head_sha: headSha, body: state.body, patch: "", permissions: { viewer: "viewer", can_approve: false,
            can_edit: true, can_edit_maintainers: false, can_request_reviewers: false, can_label: false, can_resolve: true, can_delete_branch: false,
            can_enable_auto_merge: false, auto_merge_enabled: false, labels: state.labels, reviewers: [], ...state.permissions } });
      } else if (answers[op]) send(answers[op]());
      else server.send(data);
    });
  });
  return state;
}

export async function openReviewPage(page: Page, title = pullTitle) {
  await page.getByTestId("nav-review").click();
  await page.getByTestId("forge-open-row").and(page.getByRole("button", { name: title, exact: true })).click();
}
