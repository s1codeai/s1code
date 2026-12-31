import { t } from "nsh/i18n";
import type { ItemLayout } from "../../store/types";

type Verb = { live: () => string; done: () => string };

const verbs = {
  open: { live: () => t("s1tool.open.live"), done: () => t("s1tool.open.done") },
  get: { live: () => t("s1tool.get.live"), done: () => t("s1tool.get.done") },
  delegate: { live: () => t("s1tool.delegate.live"), done: () => t("s1tool.delegate.done") },
  cancel: { live: () => t("s1tool.cancel.live"), done: () => t("s1tool.cancel.done") },
  list: { live: () => t("s1tool.list.live"), done: () => t("s1tool.list.done") },
  read: { live: () => t("s1tool.read.live"), done: () => t("s1tool.read.done") },
  send: { live: () => t("s1tool.send.live"), done: () => t("s1tool.send.done") },
  wait: { live: () => t("s1tool.wait.live"), done: () => t("s1tool.wait.done") },
  interrupt: { live: () => t("s1tool.interrupt.live"), done: () => t("s1tool.interrupt.done") },
  start: { live: () => t("s1tool.start.live"), done: () => t("s1tool.start.done") },
  create: { live: () => t("s1tool.create.live"), done: () => t("s1tool.create.done") },
  check: { live: () => t("s1tool.check.live"), done: () => t("s1tool.check.done") },
  update: { live: () => t("s1tool.update.live"), done: () => t("s1tool.update.done") },
  organize: { live: () => t("s1tool.organize.live"), done: () => t("s1tool.organize.done") },
  search: { live: () => t("s1tool.search.live"), done: () => t("s1tool.search.done") },
  configure: { live: () => t("s1tool.configure.live"), done: () => t("s1tool.configure.done") },
  transfer: { live: () => t("s1tool.transfer.live"), done: () => t("s1tool.transfer.done") },
  submit: { live: () => t("s1tool.submit.live"), done: () => t("s1tool.submit.done") },
  handoff: { live: () => t("s1tool.handoff.live"), done: () => t("s1tool.handoff.done") },
  prepare: { live: () => t("s1tool.prepare.live"), done: () => t("s1tool.prepare.done") },
  discard: { live: () => t("s1tool.discard.live"), done: () => t("s1tool.discard.done") },
  stop: { live: () => t("s1tool.stop.live"), done: () => t("s1tool.stop.done") },
  link: { live: () => t("s1tool.link.live"), done: () => t("s1tool.link.done") },
  unlink: { live: () => t("s1tool.unlink.live"), done: () => t("s1tool.unlink.done") },
  use: { live: () => t("s1tool.use.live"), done: () => t("s1tool.use.done") },
  ask: { live: () => t("s1tool.ask.live"), done: () => t("s1tool.ask.done") },
  show: { live: () => t("s1tool.show.live"), done: () => t("s1tool.show.done") },
  delete: { live: () => t("s1tool.delete.live"), done: () => t("s1tool.delete.done") },
  watch: { live: () => t("s1tool.watch.live"), done: () => t("s1tool.watch.done") },
  unwatch: { live: () => t("s1tool.unwatch.live"), done: () => t("s1tool.unwatch.done") },
  reply: { live: () => t("s1tool.reply.live"), done: () => t("s1tool.reply.done") },
  review: { live: () => t("s1tool.review.live"), done: () => t("s1tool.review.done") },
  comment: { live: () => t("s1tool.comment.live"), done: () => t("s1tool.comment.done") },
  requestMerge: { live: () => t("s1tool.requestMerge.live"), done: () => t("s1tool.requestMerge.done") },
  rerun: { live: () => t("s1tool.rerun.live"), done: () => t("s1tool.rerun.done") },
  post: { live: () => t("s1tool.post.live"), done: () => t("s1tool.post.done") },
} satisfies Record<string, Verb>;

const objects = {
  capabilities: () => t("s1tool.object.capabilities"),
  childTask: () => t("s1tool.object.childTask"),
  taskStatus: () => t("s1tool.object.taskStatus"),
  task: () => t("s1tool.object.task"),
  chats: () => t("s1tool.object.chats"),
  chat: () => t("s1tool.object.chat"),
  pending: () => t("s1tool.object.pending"),
  backgroundWaits: () => t("s1tool.object.backgroundWaits"),
  queue: () => t("s1tool.object.queue"),
  output: () => t("s1tool.object.output"),
  worktreeStatus: () => t("s1tool.object.worktreeStatus"),
  worktrees: () => t("s1tool.object.worktrees"),
  worktreeHandoff: () => t("s1tool.object.worktreeHandoff"),
  workspaces: () => t("s1tool.object.workspaces"),
  workspace: () => t("s1tool.object.workspace"),
  upload: () => t("s1tool.object.upload"),
  attachment: () => t("s1tool.object.attachment"),
  chatAttachments: () => t("s1tool.object.chatAttachments"),
  workflow: () => t("s1tool.object.workflow"),
  environments: () => t("s1tool.object.environments"),
  environment: () => t("s1tool.object.environment"),
  tool: () => t("s1tool.object.tool"),
  userMessage: () => t("s1tool.object.userMessage"),
  secret: () => t("s1tool.object.secret"),
  page: () => t("s1tool.object.page"),
  browser: () => t("s1tool.object.browser"),
  tab: () => t("s1tool.object.tab"),
  pullRequest: () => t("s1tool.object.pullRequest"),
  pullRequests: () => t("s1tool.object.pullRequests"),
  reviewGuide: () => t("s1tool.object.reviewGuide"),
  checkLog: () => t("s1tool.object.checkLog"),
  failedCheck: () => t("s1tool.object.failedCheck"),
  issue: () => t("s1tool.object.issue"),
  issues: () => t("s1tool.object.issues"),
  environmentSettings: () => t("s1tool.object.environmentSettings"),
  projectUpdate: () => t("s1tool.object.projectUpdate"),
  projectMemory: () => t("s1tool.object.projectMemory"),
  projectFiles: () => t("s1tool.object.projectFiles"),
  projectBrief: () => t("s1tool.object.projectBrief"),
  projectSchedule: () => t("s1tool.object.projectSchedule"),
  projectWatches: () => t("s1tool.object.projectWatches"),
  skill: () => t("s1tool.object.skill"),
  backgroundTask: () => t("s1tool.object.backgroundTask"),
  backgroundTasks: () => t("s1tool.object.backgroundTasks"),
  backgroundOutput: () => t("s1tool.object.backgroundOutput"),
  plan: () => t("s1tool.object.plan"),
  worktree: () => t("s1tool.object.worktree"),
  schedule: () => t("s1tool.object.schedule"),
  schedules: () => t("s1tool.object.schedules"),
  subagent: () => t("s1tool.object.subagent"),
  agents: () => t("s1tool.object.agents"),
  notification: () => t("s1tool.object.notification"),
  backgroundWatch: () => t("s1tool.object.backgroundWatch"),
  resource: () => t("s1tool.object.resource"),
  resources: () => t("s1tool.object.resources"),
  taskList: () => t("s1tool.object.taskList"),
  image: () => t("s1tool.object.image"),
} satisfies Record<string, () => string>;

type Presentation = { verb: keyof typeof verbs; object: keyof typeof objects };

const tools: Record<string, Presentation> = {
  orchestrator_capabilities: { verb: "get", object: "capabilities" },
  delegate_task: { verb: "delegate", object: "childTask" },
  task_status: { verb: "get", object: "taskStatus" },
  task_cancel: { verb: "cancel", object: "task" },
  s1_thread_list: { verb: "list", object: "chats" },
  s1_thread_read: { verb: "read", object: "chat" },
  s1_thread_send: { verb: "send", object: "chat" },
  s1_thread_wait: { verb: "wait", object: "chat" },
  s1_thread_interrupt: { verb: "interrupt", object: "chat" },
  s1_thread_launch: { verb: "start", object: "chat" },
  create_threads: { verb: "create", object: "chats" },
  s1_pending_request: { verb: "check", object: "pending" },
  s1_background_wait: { verb: "update", object: "backgroundWaits" },
  s1_thread_update: { verb: "update", object: "chat" },
  s1_thread_organize: { verb: "organize", object: "chats" },
  s1_thread_search: { verb: "search", object: "chats" },
  s1_thread_configure: { verb: "configure", object: "chat" },
  s1_thread_transfer: { verb: "transfer", object: "chat" },
  s1_queue: { verb: "update", object: "queue" },
  s1_submit_output: { verb: "submit", object: "output" },
  s1_worktree_status: { verb: "get", object: "worktreeStatus" },
  s1_worktree_list: { verb: "list", object: "worktrees" },
  s1_worktree_handoff: { verb: "handoff", object: "worktreeHandoff" },
  s1_project_list: { verb: "list", object: "workspaces" },
  s1_project_read: { verb: "read", object: "workspace" },
  s1_attachment_prepare_upload: { verb: "prepare", object: "upload" },
  s1_attachment_discard: { verb: "discard", object: "attachment" },
  s1_thread_send_attachments: { verb: "send", object: "chatAttachments" },
  s1_workflow_stop: { verb: "stop", object: "workflow" },
  s1_environment_links: { verb: "list", object: "environments" },
  s1_environment_link: { verb: "link", object: "environment" },
  s1_environment_unlink: { verb: "unlink", object: "environment" },
  s1_thread_handoff: { verb: "handoff", object: "chat" },
  send_to_user: { verb: "send", object: "userMessage" },
  request_secret: { verb: "ask", object: "secret" },
  html_render: { verb: "show", object: "page" },
  preview_open: { verb: "open", object: "tab" },
  preview_status: { verb: "check", object: "browser" },
  preview_navigate: { verb: "open", object: "page" },
  preview_act: { verb: "use", object: "browser" },
  preview_snapshot: { verb: "read", object: "page" },
  preview_wait_for: { verb: "wait", object: "page" },
  s1_project_clone: { verb: "create", object: "workspace" },
  s1_project_create: { verb: "create", object: "workspace" },
  s1_project_update: { verb: "update", object: "workspace" },
  s1_project_delete: { verb: "delete", object: "workspace" },
  s1_environment_read: { verb: "read", object: "environment" },
  s1_environment_preferences_update: { verb: "update", object: "environmentSettings" },
  link_pull_request: { verb: "link", object: "pullRequest" },
  link_pull_requests: { verb: "link", object: "pullRequests" },
  unlink_pull_request: { verb: "unlink", object: "pullRequest" },
  unlink_pull_requests: { verb: "unlink", object: "pullRequests" },
  list_thread_pull_requests: { verb: "list", object: "pullRequests" },
  watch_pull_request: { verb: "watch", object: "pullRequest" },
  unwatch_pull_request: { verb: "unwatch", object: "pullRequest" },
  pull_request_read: { verb: "read", object: "pullRequest" },
  pull_request_list: { verb: "list", object: "pullRequests" },
  pull_request_create: { verb: "create", object: "pullRequest" },
  pull_request_update: { verb: "update", object: "pullRequest" },
  pull_request_respond: { verb: "reply", object: "pullRequest" },
  pull_request_review: { verb: "review", object: "pullRequest" },
  pull_request_merge: { verb: "requestMerge", object: "pullRequest" },
  ci_logs: { verb: "read", object: "checkLog" },
  ci_rerun: { verb: "rerun", object: "failedCheck" },
  list_issues: { verb: "list", object: "issues" },
  read_issue: { verb: "read", object: "issue" },
  create_issue: { verb: "create", object: "issue" },
  comment_on_issue: { verb: "comment", object: "issue" },
  set_issue_state: { verb: "update", object: "issue" },
  link_issue: { verb: "link", object: "issue" },
  unlink_issue: { verb: "unlink", object: "issue" },
  list_thread_issues: { verb: "list", object: "issues" },
  write_pull_request_guides: { verb: "create", object: "reviewGuide" },
  read_pull_request_guide: { verb: "read", object: "reviewGuide" },
  project_post: { verb: "post", object: "projectUpdate" },
  project_memory: { verb: "update", object: "projectMemory" },
  project_files: { verb: "update", object: "projectFiles" },
  project_brief: { verb: "update", object: "projectBrief" },
  project_schedule: { verb: "update", object: "projectSchedule" },
  project_watch: { verb: "update", object: "projectWatches" },
};

const agentTools: Record<string, Presentation> = {
  skill: { verb: "use", object: "skill" },
  taskstop: { verb: "stop", object: "backgroundTask" },
  killshell: { verb: "stop", object: "backgroundTask" },
  killbash: { verb: "stop", object: "backgroundTask" },
  jobkill: { verb: "stop", object: "backgroundTask" },
  killcommandorsubagent: { verb: "stop", object: "backgroundTask" },
  taskoutput: { verb: "read", object: "backgroundOutput" },
  bashoutput: { verb: "read", object: "backgroundOutput" },
  joboutput: { verb: "read", object: "backgroundOutput" },
  getcommandorsubagentoutput: { verb: "read", object: "backgroundOutput" },
  commandstatus: { verb: "read", object: "backgroundOutput" },
  joblist: { verb: "list", object: "backgroundTasks" },
  enterplanmode: { verb: "start", object: "plan" },
  enterworktree: { verb: "create", object: "worktree" },
  schedulewakeup: { verb: "create", object: "schedule" },
  croncreate: { verb: "create", object: "schedule" },
  schedulercreate: { verb: "create", object: "schedule" },
  crondelete: { verb: "delete", object: "schedule" },
  schedulerdelete: { verb: "delete", object: "schedule" },
  cronlist: { verb: "list", object: "schedules" },
  schedulerlist: { verb: "list", object: "schedules" },
  sendmessage: { verb: "send", object: "subagent" },
  listagents: { verb: "list", object: "agents" },
  pushnotification: { verb: "post", object: "notification" },
  monitor: { verb: "start", object: "backgroundWatch" },
  listresources: { verb: "list", object: "resources" },
  listmcpresources: { verb: "list", object: "resources" },
  listmcpresourcestool: { verb: "list", object: "resources" },
  readresource: { verb: "read", object: "resource" },
  readmcpresource: { verb: "read", object: "resource" },
  readmcpresourcetool: { verb: "read", object: "resource" },
  taskcreate: { verb: "update", object: "taskList" },
  taskupdate: { verb: "update", object: "taskList" },
  todowrite: { verb: "update", object: "taskList" },
  tasklist: { verb: "read", object: "taskList" },
  taskget: { verb: "read", object: "taskList" },
  structuredoutput: { verb: "submit", object: "output" },
  workflow: { verb: "start", object: "workflow" },
  imagegeneration: { verb: "create", object: "image" },
  imagegen: { verb: "create", object: "image" },
  generateimage: { verb: "create", object: "image" },
};

const standalone = new Set(["send_to_user", "request_secret", "s1_environment_link", "s1_thread_handoff", "html_render"]);

const SERVERS = new Set(["s1code", "s1code-direct", "s1code_direct", "s1"]);
const PREFIXED = /^mcp_{1,2}(?:s1code(?:[-_]direct)?|s1)_{1,2}([a-z0-9_]+)$/;

export function s1ToolName(tool: string, server: string | undefined): string | undefined {
  const prefixed = PREFIXED.exec(tool)?.[1];
  if (prefixed) return prefixed;
  if (server && SERVERS.has(server)) return tool;
  if (/^s1_[a-z0-9_]+$/.test(tool)) return tool;
  return undefined;
}

function sentence(presentation: Presentation, live: boolean): string {
  const verb = verbs[presentation.verb];
  return t("s1tool.sentence", { verb: live ? verb.live() : verb.done(), object: objects[presentation.object]() });
}

export function agentToolText(name: string, live: boolean): string | undefined {
  const presentation = agentTools[name.toLowerCase().replace(/[^a-z0-9]/g, "")];
  return presentation && sentence(presentation, live);
}

export const describesS1Tool = (name: string) => name in tools;

export function s1ToolText(name: string, live: boolean, shown = false): string {
  const presentation = name === "preview_open" && shown ? { verb: "show" as const, object: "page" as const } : tools[name] ?? { verb: "use", object: "tool" };
  return sentence(presentation, live);
}

export function shownElsewhere(item: ItemLayout): boolean {
  if (item.kind !== "generic" || item.status === "failed") return false;
  const name = s1ToolName(item.tool, item.server ?? (item.target || undefined));
  return name !== undefined && standalone.has(name);
}
