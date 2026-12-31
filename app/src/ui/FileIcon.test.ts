import { expect, test } from "nsh/test";
import { fileIconName } from "./FileIcon";

test("file icons match the whole name first, then the longest extension, then fall back", () => {
  expect(fileIconName("Cargo.toml")).toBe("cargo");
  expect(fileIconName("app/Dockerfile")).toBe("docker");
  expect(fileIconName("src/parser.rs")).toBe("rust");
  expect(fileIconName("App.tsx")).toBe("typescript-react");
  expect(fileIconName("types/index.d.ts")).toBe("typescript-def");
  expect(fileIconName("parser.spec.ts")).toBe("typescript-test");
  expect(fileIconName("README.md")).toBe("readme");
  expect(fileIconName("docs/Notes.MD")).toBe("markdown");
  expect(fileIconName("notes.unknownext")).toBe("_file");
  expect(fileIconName("LICENSE-free-name")).toBe("_file");
});
