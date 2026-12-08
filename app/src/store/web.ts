import { UrlScheme } from "nsh";
import { wait } from "../lib/timers";
import { Client } from "s1-native";

import { installBrowserHost } from "./browserHost";

export const webOpened = Client.webOpened;
export const webReceived = Client.webReceived;
export const webClosed = Client.webClosed;

export function connectWeb(): boolean {
  installBrowserHost();
  const address = UrlScheme.url();
  if (!address) return false;
  const page = new URL(address);
  if (page.protocol !== "http:" || page.hostname !== "127.0.0.1") return false;
  let delay = 150;
  async function connect() {
    try {
      const response = await fetch(page.origin + "/s1-dev/ticket", { headers: { "X-S1-Dev": "1" } });
      if (!response.ok) throw new Error("ticket");
      const ticket = await response.text();
      const ws = new WebSocket("ws://" + page.host + "/s1-dev/socket?ticket=" + encodeURIComponent(ticket.trim()));
      ws.onopen = () => {
        delay = 150;
        webOpened(crypto.randomUUID(), (frame) => { if (ws.readyState === 1) ws.send(frame); });
      };
      ws.onmessage = (event) => { if (typeof event.data === "string") webReceived(event.data); };
      ws.onclose = retry;
    } catch { retry(); }
  }
  function retry() {
    webClosed();
    void wait(delay).then(connect);
    delay = Math.min(delay * 2, 5000);
  }
  void connect();
  return true;
}
