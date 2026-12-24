import { app, attempt, copy, run, toast } from "./app";
import { call } from "./bridge";
import { cardShell, type Card } from "./deck";
import { ago, baseName, bytes, duration, h, icon, iconButton } from "./dom";
import { chord, isBindable, RESERVED } from "./keys";
import { List, type Row } from "./list";
import type { Agent, HistoryEntry, Project, ToolReport, ToolStatus } from "./types";

const svg = (name: string) => icon(name) as unknown as Node;

function searchBox(label: string, list: { stale: boolean }, onInput: () => void) {
  let t = 0;
  return h("input", {
    type: "search", class: "search", placeholder: label, "aria-label": label, spellcheck: false, autocomplete: "off",
    oninput: () => { list.stale = true; clearTimeout(t); t = window.setTimeout(onInput, 90); },
  });
}

function toggle(label: string, onChange: (on: boolean) => void) {
  const b = h("button", { type: "button", class: "chip", "aria-pressed": "false" }, label);
  b.onclick = () => { const on = b.getAttribute("aria-pressed") !== "true"; b.setAttribute("aria-pressed", String(on)); onChange(on); };
  return b;
}

/** Status ma osobny kształt, więc nie zależy od rozróżniania kolorów. */
const GLYPH: Record<ToolStatus, string> = { VERIFIED: "●", FOUND: "○", OUTDATED: "▲", BROKEN: "✕", CONFLICT: "≠", NOT_AVAILABLE: "–" };
export function statusTag(s: ToolStatus) {
  return h("span", { class: `status ${s.toLowerCase()}` }, h("i", { "aria-hidden": "true" }, GLYPH[s]), s.replace("_", " "));
}

// ───────────────────────── Ostatnie polecenia ─────────────────────────

export function commandsCard(): Card {
  const list = new List<HistoryEntry>("Ostatnie polecenia");
  const f = { since: 0, here: false, favorites: false, failed: false };
  const search = searchBox("Szukaj w historii", list, () => load());
  let ticket = 0;

  const ranges: [string, () => number][] = [
    ["Zawsze", () => 0],
    ["Dziś", () => new Date().setHours(0, 0, 0, 0)],
    ["7 dni", () => Date.now() - 7 * 86_400_000],
  ];
  const seg = h("div", { class: "segment", role: "group", "aria-label": "Zakres dat" }, ranges.map(([label, since], i) =>
    h("button", { type: "button", "aria-pressed": String(i === 0), onclick: (e: Event) => {
      f.since = since();
      seg.querySelectorAll("button").forEach((b) => b.setAttribute("aria-pressed", String(b === e.currentTarget)));
      load();
    } }, label)));
  const filters = h("div", { class: "filters" }, seg,
    toggle("Ten katalog", (on) => { f.here = on; load(); }),
    toggle("Ulubione", (on) => { f.favorites = on; load(); }),
    toggle("Z błędem", (on) => { f.failed = on; load(); }));

  async function load() {
    const t = ++ticket;
    const rows = await attempt(() => call<HistoryEntry[]>("history.query", {
      text: search.value, since: f.since || undefined, cwd: f.here ? app.cwd() : undefined, favorites: f.favorites, failed: f.failed,
    }));
    if (!rows || t !== ticket) return;
    const filtered = search.value || f.since || f.here || f.favorites || f.failed;
    list.set(rows.map(row), filtered ? "Żadne polecenie nie pasuje do filtrów." : "Historia jest pusta. Wpisz pierwsze polecenie w terminalu poniżej.");
  }

  function row(e: HistoryEntry, i: number): Row<HistoryEntry> {
    const exec = () => run("history.run", { row: e.id, here: true });
    const failed = e.exitCode !== null && e.exitCode !== 0;
    return {
      id: e.command,
      item: e,
      hero: i === 0,
      main: h("span", { class: "cmd" }, e.favorite && svg("star"), e.sensitive && svg("lock"), h("code", null, e.command)),
      meta: h("span", null, failed && h("b", { class: "code" }, `kod ${e.exitCode}`), i === 0 && e.durationMs !== null && h("span", null, duration(e.durationMs)), h("span", null, ago(e.startedAt))),
      enter: exec,
      details: () => ({
        info: [
          ["Katalog", h("code", null, e.cwd)],
          ["Czas", e.durationMs === null ? "trwa lub przerwane" : duration(e.durationMs)],
          ["Kod wyjścia", e.exitCode === null ? "brak danych (zwykle polecenie wbudowane)" : String(e.exitCode)],
          ["Uruchomiono", `${new Date(e.startedAt).toLocaleString("pl")}${e.runs > 1 ? `, łącznie ${e.runs}×` : ""}`],
          ...(e.sensitive ? [["Ochrona", "Zawiera sekret. Pełna treść jest zaszyfrowana kluczem Twojego konta Windows."] as [string, string]] : []),
        ],
        actions: [
          { label: "Wykonaj", run: exec, primary: true },
          { label: "Wykonaj w tamtym katalogu", run: () => run("history.run", { row: e.id, here: false }) },
          { label: e.favorite ? "Usuń z ulubionych" : "Dodaj do ulubionych", run: () => attempt(() => call("history.favorite", { row: e.id, on: !e.favorite })).then(load) },
          { label: "Kopiuj", run: () => attempt(async () => copy(await call<string>("history.reveal", { row: e.id }))) },
          { label: "Usuń", run: () => attempt(() => call("history.delete", { row: e.id })).then(load) },
        ],
      }),
    };
  }

  const el = cardShell("commands", "Ostatnie polecenia", [search], filters, list.el,
    [["↑↓", "wybór"], ["Enter", "wykonaj"], ["Spacja", "szczegóły"], ["Ctrl+R", "szukaj"]]);
  return { section: "commands", title: "Polecenia", el, search, key: (e) => list.key(e), refresh: load };
}

// ───────────────────────── Projekty ─────────────────────────

export function projectsCard(): Card {
  const list = new List<Project>("Projekty");
  const search = searchBox("Szukaj folderu", list, () => load());
  let ticket = 0;

  async function load() {
    const t = ++ticket;
    const rows = await attempt(() => call<Project[]>("projects.list", { query: search.value }));
    if (!rows || t !== ticket) return;
    list.set(rows.map(row), search.value ? "Nie ma takiego folderu na liście." : "Lista zapełni się sama, gdy wejdziesz w terminalu do katalogu projektu.");
  }

  function row(p: Project): Row<Project> {
    const open = () => p.exists ? run("session.create", { cwd: p.path }) : toast(`Katalog nie istnieje: ${p.path}`, "error");
    return {
      id: p.path,
      item: p,
      dim: !p.exists,
      main: h("span", { class: "project" }, h("b", null, p.pinned && svg("pin"), p.name), h("code", null, p.path)),
      meta: h("span", null, p.branch && h("span", { class: "branch" }, svg("branch"), p.branch), h("span", null, p.exists ? ago(p.lastOpened) : "brak na dysku")),
      enter: open,
      details: () => ({
        info: [
          ["Rodzaj", [p.isGit ? "Repozytorium Git" : "Folder", ...p.stack].join(", ")],
          ["Ostatnio w", h("code", null, p.lastDir)],
          ["Wejścia", String(p.visits)],
        ],
        actions: [
          { label: "Otwórz w nowej sesji", run: open, primary: true },
          { label: "Przejdź w bieżącej", run: () => run("session.cd", { path: p.path }) },
          { label: p.pinned ? "Odepnij" : "Przypnij", run: () => attempt(() => call("projects.pin", { path: p.path, on: !p.pinned })).then(load) },
          { label: "Kopiuj ścieżkę", run: () => copy(p.path, "Skopiowano ścieżkę") },
          { label: "Eksplorator", run: () => attempt(() => call("shell.reveal", { path: p.path })) },
          { label: "Usuń z listy", run: () => attempt(() => call("projects.remove", { path: p.path })).then(load) },
        ],
      }),
    };
  }

  const el = cardShell("projects", "Projekty", [search], null, list.el,
    [["Enter", "otwórz w nowej sesji"], ["Spacja", "szczegóły"], ["/cd", "zmień katalog"]]);
  return { section: "projects", title: "Projekty", el, search, key: (e) => list.key(e), refresh: load };
}

// ───────────────────────── Agenci AI ─────────────────────────

const KIND = { CLI: "Terminal", APP: "Aplikacja", CLOUD: "Chmura" } as const;

export function agentsCard(): Card & { update(): void } {
  const list = new List<Agent>("Agenci AI");
  async function load() {
    const rows = await attempt(() => call<Agent[]>("agents.list"));
    if (!rows) return;
    const has = (a: Agent) => a.kind === "CLOUD" || !!a.report?.executable;
    rows.sort((a, b) => Number(has(b)) - Number(has(a)));
    list.set(rows.map((a) => row(a, has(a))), "Trwa pierwsze wykrywanie…");
  }

  function row(a: Agent, has: boolean): Row<Agent> {
    const start = () => {
      if (a.kind === "CLOUD") return void attempt(() => call("agents.launch", { id: a.id }));
      if (!has) return copy(a.installHint, "Skopiowano polecenie instalacji");
      app.openPalette(`/${a.id} `);
    };
    const r = a.report;
    return {
      id: a.id,
      item: a,
      group: has ? "Gotowe do uruchomienia" : "Nie znaleziono w systemie",
      dim: !has,
      main: h("span", { class: "tool" }, h("b", null, a.name), h("span", { class: "kind" }, KIND[a.kind])),
      meta: h("span", null, r?.version && h("code", null, r.version), a.kind !== "CLOUD" && r && has && statusTag(r.status)),
      enter: start,
      details: () => ({
        info: a.kind === "CLOUD"
          ? [["Działanie", "Pracuje na serwerze dostawcy, na repozytorium podłączonym na jego stronie. Lokalnego folderu nie da się tam przekazać."]]
          : has
            ? [["Plik", h("code", null, r!.executable!)], ["PATH", r!.inPath ? "dostępny" : "poza PATH, uruchamiany pełną ścieżką"], ...(r!.note ? [["Uwaga", r!.note] as [string, string]] : [])]
            : [["Instalacja", h("code", null, a.installHint)]],
        actions: a.kind === "CLOUD"
          ? [{ label: "Otwórz w przeglądarce", run: start, primary: true }]
          : has
            ? [
                { label: "Wybierz projekt i uruchom", run: start, primary: true },
                ...(app.cwd() ? [{ label: `Uruchom w ${baseName(app.cwd()!)}`, run: () => run("agents.launch", { id: a.id, path: app.cwd() }) }] : []),
              ]
            : [{ label: "Kopiuj polecenie instalacji", run: start, primary: true }],
      }),
    };
  }

  const el = cardShell("agents", "Agenci AI", [], null, list.el, [["Enter", "wybierz projekt"], ["Spacja", "szczegóły"]]);
  return { section: "agents", title: "Agenci", el, key: (e) => list.key(e), refresh: load, update: load };
}

// ───────────────────────── Środowiska ─────────────────────────

const SOURCE = { PATH: "PATH", REGISTRY: "rejestr", KNOWN: "typowa lokalizacja" } as const;

export function toolsCard(): Card & { focusTool(id: string): void; setScanning(on: boolean): void; onData(f: (t: ToolReport[]) => void): void } {
  const list = new List<ToolReport>("Środowiska");
  const search = searchBox("Szukaj narzędzia", list, () => render());
  const rescan = iconButton("refresh", "Skanuj ponownie (Ctrl+Shift+S)", () => app.action("scan"));
  let tools: ToolReport[] = [];
  let missing = false;
  let notify: (t: ToolReport[]) => void = () => {};
  const filters = h("div", { class: "filters" }, toggle("Pokaż niezainstalowane", (on) => { missing = on; render(); }), h("span", { class: "summary" }));

  async function load() {
    const r = await attempt(() => call<ToolReport[]>("tools.list"));
    if (!r) return;
    tools = r;
    notify(tools);
    render();
  }

  function render() {
    const q = search.value.toLowerCase();
    const found = tools.filter((t) => t.status !== "NOT_AVAILABLE");
    const issues = found.filter((t) => ["CONFLICT", "BROKEN", "OUTDATED"].includes(t.status)).length;
    filters.querySelector(".summary")!.textContent = tools.length ? `Znaleziono ${found.length} z ${tools.length}${issues ? `, do sprawdzenia: ${issues}` : ""}` : "";
    const rows = (missing || q ? tools : found).filter((t) => `${t.name} ${t.category}`.toLowerCase().includes(q));
    list.set(rows.map(row), tools.length ? "Nic nie pasuje." : "Trwa pierwsze wykrywanie…");
  }

  function row(t: ToolReport): Row<ToolReport> {
    const off = t.status === "NOT_AVAILABLE";
    const start = () => off
      ? t.installHint ? copy(t.installHint, "Skopiowano polecenie instalacji") : toast(`${t.name} nie jest zainstalowane.`)
      : run("session.run", { command: t.inPath ? t.launch : `"${t.executable}" ${t.launch.split(" ").slice(1).join(" ")}`.trim() });
    const inspect = async (path: string) => {
      const r = await attempt(() => call<{ kind: string; signature: string; sha256: string | null; size: number; warnings: string[] }>("tools.inspect", { path }));
      if (!r) return;
      const sig = { VALID: "podpis prawidłowy", INVALID: "podpis NIEPRAWIDŁOWY", NOT_EMBEDDED: "bez podpisu w pliku" }[r.signature];
      toast(`${baseName(path)}: ${sig}, ${bytes(r.size)}${r.warnings.length ? `. ${r.warnings.join(" ")}` : ""}`, r.warnings.length ? "error" : "info");
    };
    return {
      id: t.id,
      item: t,
      group: t.category,
      dim: off,
      main: h("span", { class: "tool" }, h("b", null, t.name), t.version && h("code", null, t.version)),
      meta: statusTag(t.status),
      enter: start,
      details: () => ({
        info: off
          ? [["Instalacja", t.installHint ? h("code", null, t.installHint) : "brak podpowiedzi dla tego narzędzia"]]
          : [
              ["Plik", h("code", null, t.executable!)],
              ["PATH", t.inPath ? "dostępne" : "poza PATH: zadziała tylko z pełną ścieżką"],
              ...(t.note ? [["Uwaga", t.note] as [string, string]] : []),
              ...(t.installs.length > 1
                ? [["Instalacje", h("ul", null, t.installs.map((i) => h("li", null, h("code", null, `${i.version ?? "?"}  ${i.path}`), ` ${SOURCE[i.source]}${i.problem ? `. ${i.problem}` : ""}`)))] as [string, Node]]
                : []),
            ],
        actions: off
          ? t.installHint ? [{ label: "Kopiuj polecenie instalacji", run: start, primary: true }] : []
          : [
              { label: `Uruchom: ${t.launch}`, run: start, primary: true },
              { label: "Sprawdź plik", run: () => inspect(t.executable!) },
              { label: "Kopiuj ścieżkę", run: () => copy(t.executable!, "Skopiowano ścieżkę") },
            ],
      }),
    };
  }

  const el = cardShell("tools", "Środowiska", [search, rescan], filters, list.el, [["Enter", "uruchom"], ["Spacja", "szczegóły"], ["/scan", "odśwież"]]);
  return {
    section: "tools", title: "Środowiska", el, search, key: (e) => list.key(e), refresh: load,
    focusTool: (id) => { search.value = ""; render(); list.select(id); },
    setScanning: (on) => rescan.classList.toggle("spin", on),
    onData: (f) => { notify = f; },
  };
}

// ───────────────────────── Szybkie akcje ─────────────────────────

const ACTIONS: [string, string, string][] = [
  ["new-terminal", "Nowy terminal", "Otwiera się w bieżącym katalogu."],
  ["new-powershell", "Nowa sesja PowerShell", "PowerShell 7, a jeśli go nie ma, wersja systemowa."],
  ["open-project", "Otwórz projekt", "Wybór z ostatnich folderów albo dowolna ścieżka."],
  ["search-history", "Szukaj w historii", "W terminalu działa, gdy powłoka czeka na polecenie."],
  ["scan", "Skanuj środowiska", "Ponowne wykrycie narzędzi i agentów w tle."],
  ["aliases", "Aliasy", "Krótkie nazwy dla długich poleceń."],
  ["plugins", "Pluginy", "Dodatkowe polecenia z katalogu pluginów."],
  ["settings", "Ustawienia", "Powłoka, wygląd, historia, wykrywanie."],
  ["doctor", "Diagnostyka", "Sprawdza ConPTY, bazę, PATH i uprawnienia."],
  ["system", "Informacje o systemie", "Wersja Windows, procesor, pamięć."],
];

export function actionsCard(): Card {
  const list = new List<string>("Szybkie akcje");
  function render() {
    list.set(ACTIONS.map(([id, name, detail]) => {
      const key = app.boot.settings.shortcuts[id];
      return {
        id, item: id,
        main: h("b", null, name),
        meta: key ? h("kbd", null, key) : h("span", { class: "none" }, "bez skrótu"),
        enter: () => app.action(id),
        details: () => ({
          info: [["Opis", detail]],
          actions: [
            { label: "Uruchom", run: () => app.action(id), primary: true },
            { label: "Zmień skrót", run: () => record(id) },
            ...(key ? [{ label: "Usuń skrót", run: () => assign(id, "") }] : []),
          ],
        }),
      };
    }), "");
  }

  function assign(id: string, value: string) {
    app.boot.settings.shortcuts[id] = value;
    void app.saveSettings().then(render);
  }

  function record(id: string) {
    toast("Naciśnij nowy skrót. Esc anuluje.");
    window.addEventListener("keydown", function grab(e) {
      e.preventDefault();
      e.stopImmediatePropagation();
      const c = chord(e);
      if (!c) return;
      window.removeEventListener("keydown", grab, true);
      if (c === "Escape") return;
      if (!isBindable(c)) return toast("Skrót musi zawierać Ctrl lub Alt albo być klawiszem F1–F12.", "error");
      if (RESERVED.has(c)) return toast(`${c} jest potrzebny terminalowi albo CMDK.`, "error");
      const taken = Object.entries(app.boot.settings.shortcuts).find(([k, v]) => v === c && k !== id);
      if (taken) return toast(`${c} ma już akcja „${ACTIONS.find((a) => a[0] === taken[0])?.[1] ?? taken[0]}”.`, "error");
      assign(id, c);
    }, true);
  }

  const el = cardShell("actions", "Szybkie akcje", [], null, list.el, [["Enter", "uruchom"], ["Spacja", "szczegóły i skrót"]]);
  return { section: "actions", title: "Akcje", el, key: (e) => list.key(e), refresh: render };
}
