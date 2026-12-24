import { app, attempt, copy, toast } from "./app";
import { call, isDesktop } from "./bridge";
import { bytes, h, iconButton } from "./dom";
import type { SessionInfo, Settings } from "./types";

type Build = (refresh: () => void) => Promise<Node[]>;

/** Wysuwany panel boczny na rzeczy, do których zagląda się rzadziej. */
export class Drawer {
  private title = h("h2");
  private body = h("div", { class: "drawer-body" });
  readonly el = h("aside", { class: "drawer", "aria-label": "Panel", inert: true, tabIndex: -1, onkeydown: (e: KeyboardEvent) => { if (e.key === "Escape") { e.stopPropagation(); this.close(); } } },
    h("header", null, this.title, iconButton("close", "Zamknij (Esc)", () => this.close())), this.body);

  async open(name: string) {
    const p = PANELS[name];
    if (!p) return;
    this.title.textContent = p.title;
    this.el.setAttribute("aria-label", p.title);
    const refresh = async () => {
      const nodes = await attempt(() => p.build(refresh));
      if (nodes) this.body.replaceChildren(...nodes);
    };
    await refresh();
    this.el.inert = false;
    this.el.classList.add("on");
    this.el.focus();
  }

  close() {
    this.el.classList.remove("on");
    this.el.inert = true;
    app.focusDeck();
  }
}

const p = (t: string) => h("p", { class: "note" }, t);

const settings: Build = async (refresh) => {
  const s = app.boot.settings;
  const set = <K extends keyof Settings>(k: K, v: Settings[K]) => { s[k] = v; void app.saveSettings(); };
  const field = (label: string, note: string, control: Node) => h("label", { class: "field" }, h("span", null, label, note && h("small", null, note)), control);
  const check = (k: "utf8" | "recordHistory" | "scanOnStart" | "monitor" | "reduceMotion") =>
    h("input", { type: "checkbox", role: "switch", checked: s[k], onchange: (e: Event) => set(k, (e.target as HTMLInputElement).checked) });
  const num = (k: "fontSize" | "historyLimit" | "memoryLimitMb", min: number, max: number, step: number) =>
    h("input", { type: "number", min, max, step, value: String(s[k]), onchange: (e: Event) => {
      const v = Number((e.target as HTMLInputElement).value);
      if (Number.isFinite(v)) { s[k] = Math.max(0, Math.round(v)); void app.saveSettings().then(refresh); }
    } });
  const shell = h("select", { onchange: (e: Event) => set("defaultShell", (e.target as HTMLSelectElement).value as Settings["defaultShell"]) },
    h("option", { value: "cmd", selected: s.defaultShell === "cmd" }, "cmd.exe"),
    h("option", { value: "powershell", selected: s.defaultShell === "powershell", disabled: !app.boot.hasPowershell }, "PowerShell"));
  let armed = 0;
  const clear = h("button", { class: "btn", type: "button", onclick: () => {
    if (Date.now() - armed > 4000) { armed = Date.now(); clear.textContent = "Na pewno? Kliknij ponownie"; setTimeout(() => (clear.textContent = "Wyczyść historię"), 4000); return; }
    armed = 0;
    clear.textContent = "Wyczyść historię";
    void attempt(async () => { const n = await call<number>("history.clear"); toast(`Usunięto wpisy: ${n}. Ulubione zostały.`); app.showCard("commands"); });
  } }, "Wyczyść historię");
  return [
    h("h3", null, "Terminal"),
    field("Domyślna powłoka", "", shell),
    field("Rozmiar czcionki", "", num("fontSize", 9, 28, 1)),
    field("Strona kodowa UTF-8", "Uruchamia chcp 65001 w nowych sesjach cmd. Może zmienić działanie starych skryptów .bat.", check("utf8")),
    field("Limit pamięci sesji (MB)", "0 oznacza brak limitu. Dotyczy powłoki i wszystkich jej procesów.", num("memoryLimitMb", 0, 1048576, 256)),
    h("h3", null, "Historia"),
    field("Zapisuj polecenia", "", check("recordHistory")),
    field("Ile wpisów trzymać", "Ulubione nie są usuwane.", num("historyLimit", 100, 500000, 1000)),
    clear,
    h("h3", null, "Wykrywanie"),
    field("Skanuj przy starcie", "Działa w tle, okno otwiera się od razu.", check("scanOnStart")),
    field("Śledź zmiany", "Co 20 s sprawdza PATH i wykrywa nowe instalacje.", check("monitor")),
    h("h3", null, "Wygląd"),
    field("Ogranicz animacje", "", check("reduceMotion")),
    p(`CMDK ${app.boot.version}. Dane: ${app.boot.dataDir}`),
  ];
};

const aliases: Build = async (refresh) => {
  const list = await call<{ name: string; command: string }[]>("aliases.list");
  const name = h("input", { type: "text", placeholder: "gs", "aria-label": "Nazwa aliasu", required: true, spellcheck: false });
  const command = h("input", { type: "text", placeholder: "git status $*", "aria-label": "Polecenie", required: true, spellcheck: false });
  const form = h("form", { class: "inline-form", onsubmit: (e: Event) => {
    e.preventDefault();
    void attempt(async () => { await call("aliases.set", { name: name.value, command: command.value }); refresh(); });
  } }, name, command, h("button", { class: "btn primary", type: "submit" }, "Zapisz"));
  return [
    p("Alias działa w palecie jako /nazwa, a w nowych sesjach cmd także bez ukośnika. $* wstawia argumenty."),
    form,
    list.length ? h("ul", { class: "rows" }, list.map((a) => h("li", null, h("code", null, a.name), h("code", { class: "wide" }, a.command),
      iconButton("close", `Usuń alias ${a.name}`, () => void attempt(async () => { await call("aliases.delete", { name: a.name }); refresh(); }))))) : p("Nie masz jeszcze aliasów."),
  ];
};

interface PluginInfo { dir: string; state: "DISABLED" | "ENABLED" | "MODIFIED" | "INVALID"; digest: string; error: string | null; manifest: { id: string; name: string; version: string; description: string; commands: { name: string; description: string; run: string }[] } | null }
const PLUGIN_STATE = { DISABLED: "wyłączony", ENABLED: "włączony", MODIFIED: "zmieniony od włączenia", INVALID: "nieprawidłowy" };

const plugins: Build = async (refresh) => {
  const r = await call<{ root: string; items: PluginInfo[] }>("plugins.list");
  return [
    p("Plugin dodaje polecenia do palety. Zanim go włączysz, zobacz, co uruchamia. Gdy jego pliki się zmienią, CMDK zapyta ponownie."),
    ...r.items.map((x) => h("section", { class: "block" },
      h("h3", null, x.manifest?.name ?? x.dir.split("\\").pop()!, h("small", null, [x.manifest?.version, PLUGIN_STATE[x.state]].filter(Boolean).join(", "))),
      x.manifest?.description && p(x.manifest.description),
      x.error && h("p", { class: "error" }, x.error),
      x.manifest && h("ul", { class: "rows" }, x.manifest.commands.map((c) => h("li", null, h("code", null, `/${c.name}`), h("code", { class: "wide" }, c.run)))),
      x.manifest && h("button", { class: x.state === "ENABLED" ? "btn" : "btn primary", type: "button", onclick: () => attempt(async () => {
        await call(x.state === "ENABLED" ? "plugins.disable" : "plugins.enable", { id: x.manifest!.id, digest: x.digest });
        refresh();
      }) }, x.state === "ENABLED" ? "Wyłącz" : x.state === "MODIFIED" ? "Zatwierdź zmiany" : "Włącz"))),
    !r.items.length ? p("Brak pluginów.") : "",
    h("div", { class: "btns" }, h("button", { class: "btn", type: "button", onclick: () => attempt(() => call("shell.reveal", { path: r.root })) }, "Otwórz katalog pluginów"), h("button", { class: "btn", type: "button", onclick: () => refresh() }, "Odśwież")),
  ].filter((n): n is HTMLElement => n !== "");
};

const sessions: Build = async (refresh) => {
  const list = await call<SessionInfo[]>("session.list");
  const procs = await Promise.all(list.map((s) => call<{ pid: number; name: string; path: string; isShell: boolean }[]>("session.processes", { id: s.id })));
  return [
    ...list.map((s, i) => h("section", { class: "block" },
      h("h3", null, s.title, h("small", null, s.running ? `działa: ${s.running}` : s.state === "prompt" ? "czeka na polecenie" : "")),
      h("p", { class: "note" }, h("code", null, s.cwd)),
      h("ul", { class: "rows" }, procs[i].map((x) => h("li", null, h("code", null, String(x.pid)), h("span", { class: "wide", title: x.path }, x.name),
        x.isShell ? h("small", null, "powłoka") : iconButton("close", `Zakończ ${x.name}`, () => void attempt(async () => { await call("session.kill", { id: s.id, pid: x.pid }); setTimeout(refresh, 200); }))))))),
    h("button", { class: "btn", type: "button", onclick: () => refresh() }, "Odśwież"),
  ];
};

const doctor: Build = async (refresh) => {
  const list = await call<{ name: string; level: "ok" | "warn" | "fail"; detail: string }[]>("doctor.run");
  const mark = { ok: "●", warn: "▲", fail: "✕" };
  return [
    h("ul", { class: "checks" }, list.map((c) => h("li", { class: c.level }, h("i", { "aria-hidden": "true" }, mark[c.level]), h("div", null, h("b", null, c.name), h("span", null, c.detail))))),
    h("div", { class: "btns" }, h("button", { class: "btn", type: "button", onclick: () => refresh() }, "Sprawdź ponownie"),
      h("button", { class: "btn", type: "button", onclick: () => copy(list.map((c) => `[${c.level}] ${c.name}: ${c.detail}`).join("\n"), "Skopiowano raport") }, "Kopiuj raport")),
  ];
};

const system: Build = async () => {
  const s = await call<Record<string, string | number | null>>("system.info");
  const rows: [string, unknown][] = [
    ["System", [s.product, s.release].filter(Boolean).join(" ")], ["Wersja", s.version], ["Architektura", s.arch], ["Procesor", s.cpu], ["Wątki", s.threads],
    ["Pamięć", `${bytes(Number(s.memoryTotal))}, wolne ${bytes(Number(s.memoryFree))}`], ["Komputer", s.computer], ["Użytkownik", s.user], ["WebView2", s.webview2],
    ["Interfejs", isDesktop ? "aplikacja" : "przeglądarka (serwer deweloperski)"],
  ];
  return [h("dl", { class: "facts" }, rows.filter(([, v]) => v).flatMap(([k, v]) => [h("dt", null, k), h("dd", null, String(v))]))];
};

const PANELS: Record<string, { title: string; build: Build }> = {
  settings: { title: "Ustawienia", build: settings },
  aliases: { title: "Aliasy", build: aliases },
  plugins: { title: "Pluginy", build: plugins },
  sessions: { title: "Sesje i procesy", build: sessions },
  doctor: { title: "Diagnostyka", build: doctor },
  system: { title: "Informacje o systemie", build: system },
};
