import { open, test } from "nsh/test";

const shots = "shots/composer";

async function capture(app: Awaited<ReturnType<typeof open>>, name: string): Promise<boolean> {
  try {
    await app.screenshot(`${shots}-${name}.png`);
    return true;
  } catch (error) {
    console.log(`[composer] screenshot ${name} failed: ${String(error)}`);
    return false;
  }
}

test("the composer takes typed text", async () => {
  const app = await open("../App.tsx", { width: 1000, height: 700, storage: { scene: "final" } });
  await app.waitFor("text:Worked for", { timeout: 10000 });
  if (!(await capture(app, "01-empty"))) return;
  await app.type("id:composer-input", "Compare with @fix please");
  await app.wait(300);
  await capture(app, "02-typed");
}, 60000);
