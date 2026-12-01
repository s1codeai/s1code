export type ThreadTarget = { envId: string; threadId: string };

const LOCAL = "local";

export function threadTarget(url: string): ThreadTarget | null {
  const [scheme, rest] = url.split("://", 2);
  if (rest === undefined) return null;
  const parts = rest.split("/").map((part) => {
    try {
      return decodeURIComponent(part);
    } catch {
      return part;
    }
  });
  if (scheme === "s1-thread") {
    if (parts[0] === "v1" && parts.length === 2 && parts[1]) return { envId: LOCAL, threadId: parts[1] };
    if (parts[0] === "v2" && parts.length === 3 && parts[1] && parts[2]) return { envId: parts[1], threadId: parts[2] };
    return null;
  }
  if (scheme === "s1-context" && parts[0] === "v1" && parts[1] === "thread" && parts.length === 3 && parts[2]) {
    return { envId: LOCAL, threadId: parts[2] };
  }
  return null;
}
