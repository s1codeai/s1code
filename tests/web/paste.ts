import type { Locator } from "@playwright/test";

export const pixel = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNkYAAAAAYAAjCB0C8AAAAASUVORK5CYII=";

export async function paste(editor: Locator, name: string) {
  await editor.locator("textarea").evaluate((input, [file, encoded]) => {
    const data = new DataTransfer();
    const bytes = Uint8Array.from(atob(encoded), (char) => char.charCodeAt(0));
    data.items.add(new File([bytes], file, { type: "image/png" }));
    input.dispatchEvent(new ClipboardEvent("paste", { bubbles: true, clipboardData: data }));
  }, [name, pixel]);
}
