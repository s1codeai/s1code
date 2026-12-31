import { expect, test } from "nsh/test";
import { besideFile, compactPaths, imageSource } from "./paths";

test("compact paths keep only the suffix needed to distinguish different files", () => {
  const paths = ["src/chat/Message.tsx", "test/chat/Message.tsx", "src/files/Message.tsx", "Message.tsx", "src/index.ts"];
  const labels = compactPaths([...paths, ...paths]);
  expect(paths.map(path => labels.get(path))).toEqual(["src/chat/Message.tsx", "test/chat/Message.tsx", "files/Message.tsx", "Message.tsx", "index.ts"]);
});

test("markdown images load host paths through the environment and URLs directly", () => {
  expect(imageSource("https://example.com/a.png")).toEqual({ url: "https://example.com/a.png" });
  expect(imageSource("data:image/png;base64,AAAA")).toEqual({ url: "data:image/png;base64,AAAA" });
  expect(imageSource("//cdn.example.com/a.png")).toEqual({ url: "https://cdn.example.com/a.png" });
  expect(imageSource("/private/tmp/run/shot.png")).toEqual({ path: "/private/tmp/run/shot.png" });
  expect(imageSource("file:///Users/me/shot%201.png?v=2#top")).toEqual({ path: "/Users/me/shot 1.png" });
  expect(imageSource("file://localhost/tmp/a.png")).toEqual({ path: "/tmp/a.png" });
  expect(imageSource("file:///C:/shots/a.png")).toEqual({ path: "C:/shots/a.png" });
  expect(imageSource("C:\\shots\\a.png")).toEqual({ path: "C:\\shots\\a.png" });
  expect(imageSource("shots/a.png")).toEqual({ path: "shots/a.png" });
  expect(imageSource("img/a.png", "docs")).toEqual({ path: "docs/img/a.png" });
  expect(imageSource("/abs/a.png", "docs")).toEqual({ path: "/abs/a.png" });
});

test("markdown images never resolve network shares, home paths, or other schemes", () => {
  for (const src of ["", "#top", "?q", "~/a.png", "\\\\server\\share\\a.png", "file://server/share/a.png", "javascript:alert(1)", "s1-thread://v1/thr"]) {
    expect(imageSource(src)).toBeNull();
  }
});

test("links and pictures of a document start at its folder and stay inside the workspace", () => {
  expect(besideFile("formats.md#keys", "docs")).toBe("docs/formats.md#keys");
  expect(besideFile("./a%20b.md", "docs/guide")).toBe("docs/guide/a b.md");
  expect(besideFile("../README.md", "docs")).toBe("README.md");
  expect(besideFile("../../outside.md", "docs")).toBe("../../outside.md");
  expect(besideFile("shots/a.md", "/tmp/run")).toBe("/tmp/run/shots/a.md");
  expect(imageSource("../img/a.png", "docs/guide")).toEqual({ path: "docs/img/a.png" });
  for (const address of ["#keys", "https://example.org/a", "/tmp/a.md", "~/a.md", "mailto:a@example.org", ""]) expect(besideFile(address, "docs")).toBe(address);
});
