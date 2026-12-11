import { open, test } from "nsh/test";

test("the Web local environment getter stays enabled and both writes return unsupported", async () => {
  const app = await open("./LocalEnvironmentHarness.tsx");
  await app.waitFor('text:[true,false,"unsupported",false,"unsupported",true]');
});
