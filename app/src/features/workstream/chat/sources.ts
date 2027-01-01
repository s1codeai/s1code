const FENCE = /^ {0,3}(`{3,}|~{3,})/;

const plainTitle = (title: string) => title.replaceAll("[", "(").replaceAll("]", ")").replace(/[\s`]+/g, " ").trim();

export const chatLink = (chat: { envId: string; threadId: string }, title: string) =>
  `[${plainTitle(title)}](s1-thread://v2/${encodeURIComponent(chat.envId)}/${encodeURIComponent(chat.threadId)})`;

function endsInBlock(lines: string[]): boolean {
  let fence: string | undefined;
  for (const line of lines) {
    const mark = FENCE.exec(line)?.[1];
    if (mark && (!fence || (mark[0] === fence[0] && mark.length >= fence.length))) fence = fence ? undefined : mark;
  }
  const last = lines.at(-1) ?? "";
  return !!fence || FENCE.test(last) || /^\s*(\||\$\$|<|!\[|(-{3,}|\*{3,}|_{3,})\s*$)/.test(last) || /^( {4}|\t)/.test(last);
}

export function withSources(text: string, links: string[]): string {
  const body = text.trimEnd();
  if (!links.length || !body) return text;
  return `${body}${endsInBlock(body.split("\n")) ? "\n\n" : " "}${links.join(" ")}`;
}
