import { computed, signal } from "nsh";
import { chatTitleQuoted } from "../../shared/names";
import { isOnline, threadOf } from "../../store/session";
import { answerQuestion, dismissQuestion } from "../../store/threads";
import type { ActionResult, AnswerView, FeedQuestionView, ItemView, PostView, ThreadView } from "../../store/types";
import { pickPostOption, removePost, replyToPost, workstreamBook } from "../../store/workstreams";

export type Asked = Pick<ItemView, "requestId" | "questions" | "byMessage">;

export type ProjectAsk = {
  item: Asked;
  threadId: string;
  chat?: string;
  answer: (answers: AnswerView[]) => Promise<ActionResult>;
  dismiss: () => Promise<ActionResult>;
};

const DECISION = "decision";

function fromChat(project: ThreadView, question: FeedQuestionView): ProjectAsk {
  const { threadId, item } = question;
  const chat = threadOf(threadId, project.envId);
  return {
    item, threadId, chat: chat && chatTitleQuoted(chat),
    answer: (answers) => answerQuestion(project.envId, threadId, item.requestId, answers),
    dismiss: () => dismissQuestion(project.envId, threadId, item.requestId),
  };
}

function fromPost(project: ThreadView, post: PostView): ProjectAsk {
  const chat = post.threadId === project.threadId ? undefined : threadOf(post.threadId, project.envId);
  return {
    threadId: post.threadId,
    chat: chat && chatTitleQuoted(chat),
    item: {
      requestId: post.postId,
      byMessage: true,
      questions: [{
        id: DECISION, header: "", multiSelect: false,
        question: [post.title, post.body].filter(Boolean).join("\n"),
        options: post.options.map(({ label, detail }) => ({ label, description: detail ?? "" })),
      }],
    },
    answer: (answers) => {
      const value = answers[0]?.values[0] ?? "";
      const option = post.options.findIndex(({ label }) => label === value);
      return option < 0 ? replyToPost(project, post.postId, value) : pickPostOption(project, post.postId, option);
    },
    dismiss: () => removePost(project, post.postId),
  };
}

export function createProjectAsks(project: () => ThreadView | undefined) {
  const book = workstreamBook(project);
  const settled = signal<ReadonlySet<string>>(new Set());
  const current = computed((): ProjectAsk | undefined => {
    const owner = project();
    if (!owner || !isOnline(owner.envId)) return undefined;
    const asks = [
      ...book().questions.filter((question) => question.threadId !== owner.threadId).map((question) => ({ at: question.at, ask: fromChat(owner, question) })),
      ...book().asks.map((post) => ({ at: post.at, ask: fromPost(owner, post) })),
    ];
    return asks.sort((a, b) => a.at - b.at).find(({ ask }) => !settled().has(ask.item.requestId))?.ask;
  });
  const settle = async (ask: ProjectAsk, run: () => Promise<ActionResult>) => {
    const result = await run();
    if (result.ok) settled.update((all) => new Set([...all, ask.item.requestId]));
    return result;
  };
  return { current, settle };
}
