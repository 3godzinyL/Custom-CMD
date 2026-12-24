import { app, attempt, copy, run } from "./app";
import { call } from "./bridge";
import { h } from "./dom";
import type { PaletteItem, PaletteResult, Section, Shell } from "./types";

/** Slash Engine: wejście i lista. Dopasowaniem zajmuje się silnik. */
export class Palette {
  private input = h("input", { type: "text", spellcheck: false, autocomplete: "off", "aria-label": "Polecenie CMDK", role: "combobox", "aria-expanded": "true", "aria-controls": "palette-list" });
  private title = h("span", { class: "title" });
  private listEl = h("div", { class: "items", role: "listbox", id: "palette-list" });
  readonly el = h("div", { class: "palette", hidden: true, role: "dialog", "aria-label": "Paleta poleceń" },
    h("div", { class: "head" }, this.input, this.title), this.listEl,
    h("footer", null, h("span", null, h("kbd", null, "Tab"), "uzupełnij"), h("span", null, h("kbd", null, "Enter"), "wykonaj"), h("span", null, h("kbd", null, "Esc"), "zamknij")));
  private items: PaletteItem[] = [];
  private index = 0;
  private ticket = 0;
  private fromTerminal = false;

  constructor() {
    this.input.addEventListener("input", () => {
      if (!this.input.value.startsWith("/")) return this.input.value === "" ? this.close() : void (this.input.value = `/${this.input.value}`);
      this.index = 0;
      void this.query();
    });
    this.input.addEventListener("keydown", (e) => this.key(e));
    this.input.addEventListener("blur", () => setTimeout(() => !this.el.contains(document.activeElement) && this.close(false), 120));
    this.listEl.addEventListener("pointerdown", (e) => e.preventDefault()); // kliknięcie nie zabiera fokusu z pola
  }

  get isOpen() { return !this.el.hidden; }

  open(text = "/", fromTerminal = false) {
    this.fromTerminal = fromTerminal;
    this.el.classList.toggle("from-term", fromTerminal);
    this.el.hidden = false;
    this.input.value = text;
    this.index = 0;
    this.input.focus();
    this.input.setSelectionRange(text.length, text.length);
    void this.query();
  }

  close(restore = true) {
    if (!this.isOpen) return;
    this.el.hidden = true;
    this.ticket++;
    if (restore) this.fromTerminal ? app.focusTerminal() : app.focusDeck();
  }

  private async query() {
    const t = ++this.ticket;
    const r = await attempt(() => call<PaletteResult>("palette.query", { query: this.input.value, session: app.ctx().session }));
    if (!r || t !== this.ticket) return;
    this.items = r.items;
    this.title.textContent = r.title;
    this.render(r.empty);
  }

  private render(empty = "") {
    this.listEl.replaceChildren(...(this.items.length
      ? this.items.map((it, i) => h("div", { class: `item ${it.section}${i === this.index ? " on" : ""}`, role: "option", id: `pal-${i}`, "aria-selected": String(i === this.index), onclick: () => { this.index = i; void this.accept(); }, onpointermove: () => { if (this.index !== i) { this.index = i; this.mark(); } } },
          h("i", { "aria-hidden": "true" }), h("code", null, it.label), h("span", null, it.detail)))
      : [h("div", { class: "empty" }, empty)]));
    this.mark();
  }

  private mark(scroll = false) {
    [...this.listEl.children].forEach((c, i) => { c.classList.toggle("on", i === this.index); c.setAttribute("aria-selected", String(i === this.index)); });
    this.input.setAttribute("aria-activedescendant", `pal-${this.index}`);
    if (scroll) this.listEl.children[this.index]?.scrollIntoView({ block: "nearest" });
  }

  private key(e: KeyboardEvent) {
    e.stopPropagation();
    const n = this.items.length;
    if (e.key === "ArrowDown" || e.key === "ArrowUp") {
      e.preventDefault();
      if (n) { this.index = (this.index + (e.key === "ArrowDown" ? 1 : n - 1)) % n; this.mark(true); }
    } else if (e.key === "Tab") {
      e.preventDefault();
      const it = this.items[this.index];
      if (it) this.fill(it.complete);
    } else if (e.key === "Enter") {
      e.preventDefault();
      void this.accept();
    } else if (e.key === "Escape") {
      e.preventDefault();
      this.close();
    }
  }

  private fill(text: string) {
    this.input.value = text;
    this.index = 0;
    void this.query();
  }

  private async accept() {
    // Szybkie „/scan⏎” może wyprzedzić odpowiedź na ostatnią literę.
    await this.query();
    const it = this.items[this.index];
    if (!it) return;
    const a = it.action;
    if (a.type === "fill") return this.fill(a.text);
    this.close(a.type !== "card" && a.type !== "search-history" && a.type !== "panel");
    switch (a.type) {
      case "cd": return void run("session.cd", { path: a.path });
      case "agent": return void run("agents.launch", { id: a.id, path: a.path });
      case "run": return void run("session.run", { command: a.command });
      case "card": return app.showCard(a.value as Section);
      case "panel": return app.openPanel(a.value);
      case "copy-cwd": return void copy(app.cwd() ?? "", "Skopiowano bieżący katalog");
      case "reveal-cwd": return void attempt(() => call("shell.reveal", { path: app.cwd() }));
      case "new": return app.action("new-terminal");
      case "new-powershell": return app.action("new-powershell" satisfies `new-${Shell}`);
      default: return app.action(a.type);
    }
  }
}
