// Jedyny punkt styku z silnikiem. W aplikacji: IPC Tauri, w przeglądarce: WebSocket do cmdk-devserver.
import type { EngineEvent } from "./types";

type Listener = (e: EngineEvent) => void;
const listeners = new Set<Listener>();
const publish = (e: EngineEvent) => listeners.forEach((l) => l(e));
export const onEvent = (l: Listener) => void listeners.add(l);

export const isDesktop = "__TAURI_INTERNALS__" in window;

let send: (method: string, params: unknown) => Promise<unknown>;

export function call<T = void>(method: string, params: unknown = {}): Promise<T> {
  return send(method, params) as Promise<T>;
}

export async function connect(): Promise<void> {
  if (isDesktop) {
    const [{ invoke }, { listen }] = await Promise.all([import("@tauri-apps/api/core"), import("@tauri-apps/api/event")]);
    await listen<EngineEvent>("cmdk", (e) => publish(e.payload));
    send = (method, params) => invoke("rpc", { method, params }).catch((e) => Promise.reject(new Error(String(e))));
    return;
  }
  await openSocket();
}

function openSocket(): Promise<void> {
  const url = `${location.protocol === "https:" ? "wss" : "ws"}://${location.host}/ws`;
  const waiting = new Map<number, { ok: (v: unknown) => void; fail: (e: Error) => void }>();
  let ws: WebSocket;
  let next = 1;
  let up: Promise<void>;

  const open = (first: boolean): Promise<void> =>
    new Promise((resolve) => {
      ws = new WebSocket(url);
      ws.onopen = () => {
        resolve();
        if (!first) publish({ type: "resync" });
      };
      ws.onmessage = (m) => {
        const d = JSON.parse(m.data as string);
        if (d.reply === undefined) return publish(d);
        const w = waiting.get(d.reply);
        waiting.delete(d.reply);
        if (d.error !== undefined) w?.fail(new Error(d.error));
        else w?.ok(d.ok);
      };
      ws.onclose = () => {
        waiting.forEach((w) => w.fail(new Error("Utracono połączenie z silnikiem CMDK.")));
        waiting.clear();
        setTimeout(() => (up = open(false)).then(resolve), 800);
      };
    });

  send = async (method, params) => {
    await up;
    return new Promise((ok, fail) => {
      const id = next++;
      waiting.set(id, { ok, fail });
      ws.send(JSON.stringify({ id, method, params }));
    });
  };
  return (up = open(true));
}
