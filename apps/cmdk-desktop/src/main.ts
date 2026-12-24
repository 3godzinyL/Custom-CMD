import "@fontsource-variable/instrument-sans/standard.css";
import "@fontsource-variable/jetbrains-mono";
import "@xterm/xterm/css/xterm.css";
import "./style.css";

import { app, attempt, toast, toastHost } from "./app";
import { call, connect, onEvent } from "./bridge";
import { actionsCard, agentsCard, commandsCard, projectsCard, toolsCard } from "./cards";
import { Deck } from "./deck";
import { Dock } from "./dock";
import { h, icon, iconButton, plural } from "./dom";
import { chord } from "./keys";
import { Palette } from "./palette";
import { Drawer } from "./panels";
import type { Bootstrap, SessionInfo, Settings, ToolReport } from "./types";

const root = document.getElementById("app")!;

async function start() {
  await connect();
  app.boot = await call<Bootstrap>("app.bootstrap");

  const commands = commandsCard();
  const projects = projectsCard();
  const agents = agentsCard();
  const tools = toolsCard();
  const cards = [commands, projects, agents, tools, actionsCard()];

  const drawer = new Drawer();
  const palette = new Palette();
  const dock = new Dock((e) => shortcuts(e, true));
  const strip = h("nav", { class: "strip", "aria-label": "Wykryte środowiska" });
  const banner = h("div", { class: "banner", hidden: true });

  Object.assign(app, {
    ctx: () => ({ session: dock.current?.info.id, ...dock.size() }),
    cwd: () => dock.current?.cwd,
    openPalette: (text, fromTerm) => palette.open(text, fromTerm),
    showCard: (s, id) => { dock.toggleMax(false); deck.show(s, true); if (id) tools.focusTool(id); },
    openPanel: (name) => void drawer.open(name),
    focusTerminal: () => dock.current?.xterm.focus(),
    focusDeck: () => (document.body.classList.contains("max") ? dock.current?.xterm.focus() : deck.focus()),
    follow: async (r) => {
      if (!r.id) return;
      if (r.opened !== false) await dock.sync();
      await dock.show(r.id);
    },
    action: (id) => {
      switch (id) {
        case "new-terminal": return void dock.create();
        case "new-powershell":
          return app.boot.hasPowershell ? void dock.create("powershell") : toast("Nie znaleziono PowerShell w tym systemie.", "error");
        case "open-project": return palette.open("/cd ");
        case "search-history": app.showCard("commands"); commands.search!.focus(); return commands.search!.select();
        case "scan": return void attempt(async () => { if (!(await call<boolean>("tools.scan"))) toast("Skanowanie już trwa."); });
        case "clear": return dock.clear();
        default: return void drawer.open(id);
      }
    },
    saveSettings: async () => {
      const s = await attempt(() => call<Settings>("settings.set", app.boot.settings));
      if (s) app.boot.settings = s;
      applySettings();
    },
  } satisfies Omit<typeof app, "boot">);

  const deck = new Deck(cards);
  const applySettings = () => {
    document.body.classList.toggle("calm", app.boot.settings.reduceMotion);
    dock.terms.forEach((t) => t.applySettings());
  };

  tools.onData((list) => renderStrip(list));
  function renderStrip(list: ToolReport[]) {
    const order = ["node", "rustc", "cargo", "clang", "gcc", "msvc", "python", "dotnet", "java", "go", "php", "ruby", "docker", "git", "cmake", "bun", "deno"];
    const found = list.filter((t) => t.status !== "NOT_AVAILABLE").sort((a, b) => (order.indexOf(a.id) + 99) % 99 - (order.indexOf(b.id) + 99) % 99);
    strip.replaceChildren(
      ...found.map((t) => h("button", { type: "button", class: `env ${t.status.toLowerCase()}`, title: t.note ?? `${t.name}: ${t.status}`, onclick: () => app.showCard("tools", t.id) }, h("b", null, t.name), t.version)),
      ...(found.length ? [] : [h("span", { class: "quiet" }, "Wykrywanie środowisk…")]));
  }

  root.append(
    h("header", { class: "bar" },
      h("span", { class: "logo" }, h("img", { src: "/icon.svg", alt: "" }), "CMDK"),
      deck.tabs,
      h("button", { class: "slash", type: "button", onclick: () => palette.open("/") }, h("kbd", null, "/"), "Polecenia CMDK"),
      iconButton("gear", "Ustawienia (Ctrl+,)", () => drawer.open("settings"))),
    banner,
    h("main", null, deck.el, strip, dock.el),
    palette.el, drawer.el, toastHost);

  // ── Klawiatura ──
  function shortcuts(e: KeyboardEvent, inTerminal: boolean): boolean {
    const c = chord(e);
    if (!c) return false;
    const done = () => { e.preventDefault(); e.stopPropagation(); return true; };
    if (inTerminal && dock.current?.state === "exited" && c === "Enter") { void dock.revive(); return done(); }
    if (/^Ctrl\+[1-5]$/.test(c)) { dock.toggleMax(false); deck.go(Number(c.slice(5)) - 1, true); return done(); }
    if (c === "Ctrl+`") { inTerminal ? app.focusDeck() : app.focusTerminal(); return done(); }
    if (c === "Ctrl+J") { dock.toggleMax(); return done(); }
    if (c === "Ctrl+Tab" || c === "Ctrl+Shift+Tab") { dock.step(c === "Ctrl+Tab" ? 1 : -1); return done(); }
    if (c === "Ctrl+W" && (!inTerminal || dock.current?.state !== "running")) { void dock.close(); return done(); }
    const hit = Object.entries(app.boot.settings.shortcuts).find(([, v]) => v === c);
    if (!hit) return false;
    // Ctrl+R należy do programów takich jak bash czy psql, dopóki działają.
    if (inTerminal && dock.current?.state === "running" && !c.includes("Shift")) return false;
    app.action(hit[0]);
    return done();
  }

  window.addEventListener("keydown", (e) => {
    if (e.defaultPrevented || dock.el.contains(e.target as Node) && (e.target as Element).classList.contains("xterm-helper-textarea")) return;
    if (palette.isOpen) return;
    if (shortcuts(e, false)) return;
    const el = e.target as Element;
    if (drawer.el.contains(el)) return;
    if (e.key === "Escape") return app.focusTerminal();
    if (e.key === "/" && !(el instanceof HTMLInputElement && el.value)) { e.preventDefault(); return palette.open("/"); }
    if ((el === document.body || deck.el.contains(el)) && deck.key(e)) e.preventDefault();
  });

  // ── Zdarzenia silnika ──
  const later = (f: () => void) => { let t = 0; return () => { clearTimeout(t); t = window.setTimeout(f, 60); }; };
  const history = later(() => commands.refresh());
  const projectsChanged = later(() => projects.refresh());
  const toolsChanged = later(() => { tools.refresh(); agents.update(); });
  onEvent((e) => {
    switch (e.type) {
      case "output": return dock.terms.get(e.id)?.output(e.seq, e.data);
      case "state": return dock.setState(e.id, e.state, e.cwd);
      case "exited": return dock.exited(e.id, e.code);
      case "history": return history();
      case "projects": return projectsChanged();
      case "tool": return toolsChanged();
      case "scan":
        tools.setScanning(e.running);
        strip.classList.toggle("scanning", e.running);
        return toolsChanged();
      case "sessions": return void dock.sync().catch(() => {});
      case "resync":
        return void attempt(async () => {
          await dock.sync();
          await Promise.all([...dock.terms.values()].filter((t) => t.xterm.element).map((t) => t.replay()));
          cards.forEach((c) => c.refresh());
        });
    }
  });

  cards.forEach((c) => c.refresh());
  applySettings();
  await document.fonts.ready;
  await Promise.all(['14px "JetBrains Mono Variable"'].map((f) => document.fonts.load(f)));

  // ── Odtworzenie po awarii albo pierwsza sesja ──
  if (app.boot.sessions.length) await dock.sync();
  else await attempt(async () => { await call<SessionInfo>("session.create", dock.size()); await dock.sync(); });
  const initial = app.boot.sessions.length ? undefined : dock.current;
  const lost = app.boot.recovery;
  if (lost.length) {
    const hide = () => { banner.hidden = true; };
    banner.hidden = false;
    banner.append(
      h("span", null, `CMDK nie zamknął się poprawnie. Możesz przywrócić ${lost.length} ${plural(lost.length, "sesję", "sesje", "sesji")} w ${plural(lost.length, "jej katalogu", "ich katalogach", "ich katalogach")}.`),
      h("button", { class: "btn primary", type: "button", onclick: () => attempt(async () => { 
        await call("recovery.restore", dock.size());
        hide();
        // Nietknięta sesja startowa byłaby zbędną kartą obok odtworzonych.
        if (initial && !initial.used) await dock.close(initial.info.id);
        else await dock.sync();
      }) }, "Przywróć"),
      h("button", { class: "btn", type: "button", onclick: () => attempt(async () => { await call("recovery.dismiss"); hide(); }) }, "Odrzuć"));
  }
  deck.focus();
}

start().catch((e) => {
  root.replaceChildren(h("div", { class: "fatal" }, icon("close") as unknown as Node, h("h1", null, "CMDK nie wystartował"), h("p", null, (e as Error).message)));
});
