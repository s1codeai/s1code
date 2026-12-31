import { mount, signal, Text } from "nsh";
import { Window } from "nsh/desktop";
import { Client } from "s1-native";

const result = signal("");
async function readSwitch() {
  if (Client.canConnect()) return;
  const initial = Client.localEnvironmentEnabled();
  const off = await Client.setLocalEnvironmentEnabled(false);
  const on = await Client.setLocalEnvironmentEnabled(true);
  result.set(JSON.stringify([initial, off.ok, off.code, on.ok, on.code, Client.localEnvironmentEnabled()]));
}

void readSwitch();
mount(() => <Window id="main"><Text>{result()}</Text></Window>);
