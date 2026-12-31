import { expect, test } from "nsh/test";
import { TextView } from "nsh/base";
import { readableMarkdown } from "./markdownSource";

test("shortcodes become emoji only in text", () => {
  expect(readableMarkdown("Done :rocket: and :+1:")).toBe("Done 🚀 and 👍");
  for (const text of ["`:rocket:`", "```yaml\nicon: :rocket:\n```", "10:100:30", ":unknown_code:", "[a](x/:rocket:/y)", "<b title=\":rocket:\">x</b>", "https://example.org/:rocket:/a", "``a ` :rocket: b``"]) {
    expect(readableMarkdown(text)).toBe(text);
  }
  expect(readableMarkdown("```\n:rocket:\n```\n:rocket:")).toBe("```\n:rocket:\n```\n🚀");
  expect(readableMarkdown("```\nstill open :rocket:")).toBe("```\nstill open :rocket:");
});

test("front matter becomes code and an ordinary rule stays a rule", () => {
  expect(TextView.parse(readableMarkdown("---\ntitle: Guide\n---\n\n# Guide")).blocks).toMatchObject([
    { type: "codeBlock", language: "yaml", code: "title: Guide" }, { type: "heading", anchor: "guide" },
  ]);
  for (const text of ["---\n\nAnswer: yes\n\n---\n", "Text\n\n---\nkey: value\n---\n", "---\ntitle: never closed"]) expect(readableMarkdown(text)).toBe(text);
});

test("elements that cannot be shown stay readable and never run", () => {
  const text = (source: string) => TextView.plainText(TextView.parse(readableMarkdown(source)));
  expect(text("<script>alert(1)</script>")).toBe("<script>alert(1)</script>");
  expect(text("<style>p { color: red }</style>")).toContain("<style>p { color: red }</style>");
  expect(text("Before <canvas></canvas> after")).toContain("<canvas></canvas>");
  expect(readableMarkdown("<iframe src=\"https://example.org/a\"></iframe>")).toBe("<a href=\"https://example.org/a\">https://example.org/a</a>");
  expect(readableMarkdown("<video controls>\n<source src=\"tour.mp4\">\n</video>")).toBe("<a href=\"tour.mp4\">tour.mp4</a>");
  expect(readableMarkdown("```html\n<script>void 0</script>\n```")).toBe("```html\n<script>void 0</script>\n```");
  expect(text("before <!-- <script>x</script> --> after")).toBe("before  after");
});

test("an inline drawing becomes a picture with its size and name", () => {
  const read = readableMarkdown("<svg width=\"40\" height=\"20\" aria-label=\"A &lt; B\">\n\n<rect/>\n</svg>");
  const [block] = TextView.parse(read).blocks;
  const [image] = block?.type === "paragraph" ? block.content : [];
  expect(image).toMatchObject({ type: "image", alt: "A < B", width: 40, height: 20 });
  const source = image?.type === "image" ? image.src : "";
  expect(source.startsWith("data:image/svg+xml;base64,")).toBe(true);
  expect(Buffer.from(source.split(",")[1] ?? "", "base64").toString()).toBe("<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"40\" height=\"20\" aria-label=\"A &lt; B\">\n\n<rect/>\n</svg>");
});
