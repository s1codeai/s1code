import { expect, test } from "nsh/test";
import type { ProjectView } from "../../store/types";
import { checkoutKey, classifyProjectQuery, githubCheckout, workspaceLookup } from "./projectQuery";

test("adding the same checkout elsewhere uses the fork's own repository and no stored credentials", () => {
  const repo = { canonicalKey: "github.com/upstream/repo", originKey: "github.com/fork/repo", rootPath: "/src/repo" };
  expect(githubCheckout(checkoutKey(repo))).toBe("fork/repo");
  expect(githubCheckout(checkoutKey({ ...repo, originKey: null }))).toBe("upstream/repo");
  expect(githubCheckout("gitlab.com/group/repo")).toBeUndefined();
  expect(githubCheckout("github.com/../repo")).toBeUndefined();
  expect(githubCheckout(checkoutKey(null))).toBeUndefined();
});

test("folder and repository suggestions share a lookup and keep the first matching checkout", () => {
  let reads = 0;
  const projects = Array.from({ length: 1_000 }, (_, index) => ({
    get workspaceRoot() { reads++; return "/work/" + index; },
    repositoryIdentity: { rootPath: "", canonicalKey: "github.com/org/repo", originKey: "github.com/fork/" + index },
  } as ProjectView));
  const lookup = workspaceLookup(projects);
  const before = reads;
  for (let i = 0; i < 100; i++) expect(lookup.folder("/work/999") === projects[999]).toBe(true);
  expect(reads).toBe(before);
  expect(lookup.repository("Org/Repo") === projects[0]).toBe(true);
  expect(lookup.repository("fork/999") === projects[999]).toBe(true);
  expect(lookup.repository("org/missing")).toBeUndefined();
  expect(lookup.repository(null)).toBeUndefined();
});

test("GitHub links of any page resolve to their repository", () => {
  for (const link of [
    "https://github.com/acme/widgets",
    "github.com/acme/widgets/pull/128",
    "https://www.github.com/acme/widgets/issues/4?q=1",
    "https://github.com/acme/widgets/blob/main/README.md",
    "https://github.com/acme/widgets.git",
  ]) {
    expect(classifyProjectQuery(link)).toEqual({ kind: "repository", repository: "acme/widgets", url: "https://github.com/acme/widgets.git" });
  }
  expect(classifyProjectQuery("git@github.com:acme/widgets.git"))
    .toEqual({ kind: "repository", repository: "acme/widgets", url: "git@github.com:acme/widgets.git" });
});

test("owners, shorthand, paths, other remotes and names each get their own kind", () => {
  expect(classifyProjectQuery("")).toEqual({ kind: "browse", path: null });
  expect(classifyProjectQuery("  ~/code/  ")).toEqual({ kind: "browse", path: "~/code/" });
  expect(classifyProjectQuery("/srv/app")).toEqual({ kind: "browse", path: "/srv/app" });
  expect(classifyProjectQuery("./tools")).toEqual({ kind: "browse", path: "./tools" });
  expect(classifyProjectQuery("s1codeai/")).toEqual({ kind: "owner", query: "s1codeai/", repository: null });
  expect(classifyProjectQuery("https://github.com/s1codeai")).toEqual({ kind: "owner", query: "s1codeai/", repository: null });
  expect(classifyProjectQuery("s1codeai/relay")).toEqual({ kind: "owner", query: "s1codeai/relay", repository: "s1codeai/relay" });
  expect(classifyProjectQuery("https://gitlab.com/group/tool.git")).toEqual({ kind: "remote", url: "https://gitlab.com/group/tool.git", name: "tool" });
  expect(classifyProjectQuery("git@example.com:team/api.git")).toEqual({ kind: "remote", url: "git@example.com:team/api.git", name: "api" });
  expect(classifyProjectQuery("Project: parser")).toEqual({ kind: "name", name: "Project: parser" });
  expect(classifyProjectQuery("parser")).toEqual({ kind: "name", name: "parser" });
});
