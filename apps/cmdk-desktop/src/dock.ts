import { app, attempt, copy, toast } from "./app";
import { call } from "./bridge";
import { baseName, h, iconButton } from "./dom";
import { Term } from "./terminal";
import type { SessionInfo, SessionState, Shell } from "./types";

/** Dolna część okna: zakładki sesji i aktywny terminal. */
export class Dock {
  readonly el: HTMLElement;
  readonly terms = new Map<string, Term>();
  private tabs = h("div", { class: "sessions", role: "tablist", "aria-label": "Sesje" });
  private path = h("button", { class: "cwd", type: "button", title: "Kopiuj ścieżkę", onclick: () => this.current && copy(this.current.cwd, "Skopiowano ścieżkę") });
  private body = h("div", { class: "terms" });
  private max: HTMLButtonElement;
  private active = "";

  constructor(private shortcut: (e: KeyboardEvent) => boolean) {
    this.max = iconButton("expand", "Powiększ terminal (Ctrl+J)", () => this.toggleMax());
    const grip = h("div", { class: "grip", role: "separator", "aria-orientation": "horizontal", "aria-label": "Wysokość terminala", tabIndex: 0 });
    this.el = h("section", { class: "dock", "aria-label": "Terminal" }, grip,
      h("div", { class: "dock-bar", ondblclick: (e: Event) => e.target === e.currentTarget && this.toggleMax() },
        this.tabs, iconButton("plus", "Nowy terminal", () => app.action("new-terminal")), h("span", { class: "fill" }), this.path, this.max),
      this.body);
    this.dragging(grip);
    new ResizeObserver(() => this.current?.resize()).observe(this.body);
  }

  get current() { return this.terms.get(this.active); }

  /** Kolumny i wiersze dla sesji, która dopiero powstanie. */
  size() {
    const x = this.current?.xterm;
    return { cols: x?.cols ?? Math.max(60, Math.floor(innerWidth / 8.6)), rows: x?.rows ?? 16 };
  }

  async sync() {
    const list = await call<SessionInfo[]>("session.list");
    const ids = new Set(list.map((s) => s.id));
    for (const [id, t] of this.terms) {
      if (ids.has(id)) continue;
      t.xterm.dispose();
      t.el.remove();
      this.terms.delete(id);
    }
    for (const s of list) {
      if (this.terms.has(s.id)) continue;
      const t = new Term(s, this.shortcut);
      this.terms.set(s.id, t);
      t.el.hidden = true;
      this.body.append(t.el);
      // Terminal otwieramy dopiero po pokazaniu, inaczej zmierzyłby zerowy rozmiar.
    }
    if (!this.terms.has(this.active)) {
      const last = [...this.terms.keys()].pop();
      if (last) await this.show(last, false);
      else this.active = "";
    }
    this.render();
  }

  async show(id: string, focus = true) {
    const t = this.terms.get(id);
    if (!t) return;
    this.active = id;
    this.terms.forEach((x, k) => (x.el.hidden = k !== id));
    this.render();
    if (!t.xterm.element) await t.attach();
    t.resize();
    if (focus) t.xterm.focus();
  }

  async create(shell?: Shell) {
    await attempt(async () => {
      const s = await call<SessionInfo>("session.create", { ...this.size(), shell, cwd: this.current?.cwd });
      await this.sync();
      await this.show(s.id);
    });
  }

  setState(id: string, state: SessionState, cwd: string) {
    this.terms.get(id)?.setState(state, cwd);
    this.render();
  }

  exited(id: string, code: number) {
    const t = this.terms.get(id);
    if (!t) return;
    t.setState("exited", t.cwd);
    t.xterm.write(`\r\n\x1b[90mSesja zakończona (kod ${code}). Enter otwiera nową, Ctrl+W zamyka kartę.\x1b[0m`);
    this.render();
  }

  async close(id = this.active) {
    if (!id) return;
    const keys = [...this.terms.keys()];
    const next = keys[keys.indexOf(id) + 1] ?? keys[keys.indexOf(id) - 1];
    if (id === this.active && next) await this.show(next);
    await attempt(() => call("session.close", { id }));
    await this.sync();
    if (!this.terms.size) await this.create();
  }

  step(d: number) {
    const keys = [...this.terms.keys()];
    void this.show(keys[(keys.indexOf(this.active) + d + keys.length) % keys.length]);
  }

  toggleMax(on = !document.body.classList.contains("max")) {
    document.body.classList.toggle("max", on);
    const label = on ? "Pokaż pulpit (Ctrl+J)" : "Powiększ terminal (Ctrl+J)";
    this.max.replaceWith((this.max = iconButton(on ? "collapse" : "expand", label, () => this.toggleMax())));
    if (on) this.current?.xterm.focus();
  }

  private render() {
    this.tabs.replaceChildren(...[...this.terms].map(([id, t], i) => {
      const on = id === this.active;
      return h("div", { class: `session ${t.state}${on ? " on" : ""}` },
        h("button", { type: "button", role: "tab", "aria-selected": String(on), title: `${t.info.title}, ${t.cwd}`, onclick: () => this.show(id), onauxclick: (e: MouseEvent) => e.button === 1 && this.close(id) },
          h("i", { "aria-hidden": "true" }), h("span", { class: "nr" }, String(i + 1).padStart(2, "0")), baseName(t.cwd), t.info.shell === "powershell" && h("small", null, "PS")),
        iconButton("close", `Zamknij sesję ${i + 1}`, () => this.close(id)));
    }));
    this.path.textContent = this.current?.cwd ?? "";
  }

  private dragging(grip: HTMLElement) {
    const set = (px: number) => {
      const pct = Math.min(75, Math.max(18, (px / innerHeight) * 100));
      document.documentElement.style.setProperty("--dock", `${pct}vh`);
      localStorage.setItem("dock", String(pct));
    };
    const saved = Number(localStorage.getItem("dock"));
    if (saved >= 18 && saved <= 75) document.documentElement.style.setProperty("--dock", `${saved}vh`);
    grip.addEventListener("pointerdown", (e) => {
      grip.setPointerCapture(e.pointerId);
      const move = (m: PointerEvent) => set(innerHeight - m.clientY);
      grip.addEventListener("pointermove", move);
      grip.addEventListener("pointerup", () => grip.removeEventListener("pointermove", move), { once: true });
    });
    grip.addEventListener("keydown", (e) => {
      const step = e.key === "ArrowUp" ? 24 : e.key === "ArrowDown" ? -24 : 0;
      if (step) { set(this.el.offsetHeight + step); e.preventDefault(); e.stopPropagation(); }
    });
  }

  /** Enter w zakończonej sesji otwiera nową w tym samym miejscu. */
  async revive() {
    const old = this.current;
    if (old?.state !== "exited") return;
    await this.create(old.info.shell);
    await attempt(() => call("session.close", { id: old.info.id }));
    await this.sync();
  }

  clear() {
    const t = this.current;
    if (!t) return;
    if (t.state !== "prompt") return void toast("Terminal wyczyścisz, gdy program skończy działanie.");
    t.send(t.info.shell === "cmd" ? "cls\r" : "Clear-Host\r");
  }
}
