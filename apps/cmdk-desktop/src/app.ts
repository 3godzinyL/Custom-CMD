// Wspólny kontekst: moduły interfejsu rozmawiają ze sobą tylko przez ten obiekt.
import { call } from "./bridge";
import { h } from "./dom";
import type { Bootstrap, Opened, Section } from "./types";

export interface App {
  boot: Bootstrap;
  /** Rozmiar i identyfikator aktywnej sesji dla metod, które mogą otworzyć nową. */
  ctx(): { session?: string; cols: number; rows: number };
  cwd(): string | undefined;
  openPalette(text?: string, fromTerminal?: boolean): void;
  showCard(s: Section, focusId?: string): void;
  openPanel(name: string): void;
  focusTerminal(): void;
  focusDeck(): void;
  /** Po operacji, która działa w sesji: pokaż właściwą kartę terminala. */
  follow(r: Opened): Promise<void>;
  action(id: string): void;
  saveSettings(): Promise<void>;
}

export const app = {} as App;

const toasts = h("div", { class: "toasts", role: "status", "aria-live": "polite" });
export const toastHost = toasts;

export function toast(text: string, kind: "info" | "error" = "info") {
  const el = h("div", { class: `toast ${kind}` }, text);
  toasts.append(el);
  setTimeout(() => el.classList.add("out"), kind === "error" ? 6000 : 2600);
  el.addEventListener("transitionend", () => el.classList.contains("out") && el.remove());
}

/** Wykonuje operację i pokazuje błąd silnika, jeśli wystąpi. */
export async function attempt<T>(f: () => Promise<T>): Promise<T | undefined> {
  try {
    return await f();
  } catch (e) {
    toast((e as Error).message, "error");
    return undefined;
  }
}

export async function copy(text: string, what = "Skopiowano") {
  try {
    await navigator.clipboard.writeText(text);
    toast(what);
  } catch {
    toast("System nie pozwolił na dostęp do schowka.", "error");
  }
}

export const run = (method: string, params: object) =>
  attempt(async () => app.follow(await call<Opened>(method, { ...app.ctx(), ...params })));
