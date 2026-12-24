type Child = Node | string | null | undefined | false;
type Props = Record<string, unknown> & { class?: string };

/** Tekst zawsze trafia do DOM jako węzeł tekstowy, więc treść z terminala nie może stać się HTML-em. */
export function h<K extends keyof HTMLElementTagNameMap>(tag: K, props?: Props | null, ...kids: (Child | Child[])[]): HTMLElementTagNameMap[K] {
  const el = document.createElement(tag);
  for (const [k, v] of Object.entries(props ?? {})) {
    if (v === undefined || v === null || v === false) continue;
    if (k.startsWith("on")) el.addEventListener(k.slice(2), v as EventListener);
    else if (k === "class") el.className = v as string;
    else if (k in el && !k.startsWith("aria") && k !== "role" && k !== "list") (el as unknown as Record<string, unknown>)[k] = v;
    else el.setAttribute(k, v === true ? "" : String(v));
  }
  for (const c of kids.flat()) if (c) el.append(c);
  return el;
}

const PATHS: Record<string, string> = {
  gear: "M12 9a3 3 0 1 0 0 6 3 3 0 0 0 0-6M19 12l2-1.5-2-3.5-2.4 1a7 7 0 0 0-1.6-1L14.5 4h-5L9 7a7 7 0 0 0-1.6 1L5 7 3 10.5 5 12l-2 1.5L5 17l2.400-1a7 7 0 0 0 1.600 1l.5 3h5l.5-3a7 7 0 0 0 1.600-1l2.400 1 2-3.500z",
  plus: "M12 5v14M5 12h14",
  close: "M6 6l12 12M18 6L6 18",
  star: "M12 4l2.500 5.200 5.500.800-4 4 1 5.600L12 17l-5 2.600 1-5.600-4-4 5.500-.800z",
  pin: "M9 4h6l-1 6 3 3H7l3-3zM12 13v7",
  chevron: "M9 6l6 6-6 6",
  left: "M15 6l-6 6 6 6",
  expand: "M5 14v5h5M19 10V5h-5M5 19l6-6M19 5l-6 6",
  collapse: "M11 18v-5H6M13 6v5h5M11 13l-6 6M13 11l6-6",
  refresh: "M19 12a7 7 0 1 1-2-5l2 2M19 4v5h-5",
  branch: "M7 5v14M7 14c0-4 10-2 10-7M17 5v2M5 5h4M5 19h4M15 5h4",
  lock: "M6 11h12v8H6zM9 11V8a3 3 0 0 1 6 0v3",
};

export function icon(name: string): SVGSVGElement {
  const ns = "http://www.w3.org/2000/svg";
  const svg = document.createElementNS(ns, "svg");
  svg.setAttribute("viewBox", "0 0 24 24");
  svg.setAttribute("aria-hidden", "true");
  svg.classList.add("icon");
  const p = document.createElementNS(ns, "path");
  p.setAttribute("d", PATHS[name] ?? "");
  svg.append(p);
  return svg;
}

export function iconButton(name: string, label: string, onclick: (e: MouseEvent) => void, cls = ""): HTMLButtonElement {
  return h("button", { class: `icon-btn ${cls}`, type: "button", title: label, "aria-label": label, onclick }, icon(name) as unknown as Node);
}

const rel = new Intl.RelativeTimeFormat("pl", { numeric: "auto" });
export function ago(ms: number): string {
  const s = Math.round((ms - Date.now()) / 1000);
  if (s > -45) return "przed chwilą";
  if (s > -3600) return rel.format(Math.round(s / 60), "minute");
  if (s > -86400) return rel.format(Math.round(s / 3600), "hour");
  if (s > -7 * 86400) return rel.format(Math.round(s / 86400), "day");
  return new Date(ms).toLocaleDateString("pl", { day: "numeric", month: "short", year: "numeric" });
}

export function duration(ms: number): string {
  if (ms < 1000) return `${ms} ms`;
  if (ms < 60_000) return `${(ms / 1000).toFixed(1).replace(".", ",")} s`;
  const m = Math.floor(ms / 60_000);
  return m < 60 ? `${m} min ${Math.round((ms % 60_000) / 1000)} s` : `${Math.floor(m / 60)} godz. ${m % 60} min`;
}

export function bytes(n: number): string {
  const u = ["B", "KB", "MB", "GB"];
  let i = 0;
  while (n >= 1024 && i < 3) { n /= 1024; i++; }
  return `${n.toFixed(i > 1 ? 1 : 0).replace(".", ",")} ${u[i]}`;
}

export const baseName = (p: string) => p.replace(/\\+$/, "").split("\\").pop() || p;
export const plural = (n: number, one: string, few: string, many: string) =>
  n === 1 ? one : n % 10 >= 2 && n % 10 <= 4 && (n % 100 < 12 || n % 100 > 14) ? few : many;
