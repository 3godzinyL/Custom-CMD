import { h, iconButton } from "./dom";
import type { Section } from "./types";

export interface Card {
  section: Section;
  title: string;
  el: HTMLElement;
  search?: HTMLInputElement;
  key(e: KeyboardEvent): boolean;
  refresh(): void;
}

/** Karuzela pięciu kart. Kolejność jest zapętlona, więc po obu stronach zawsze coś widać. */
export class Deck {
  readonly stage = h("div", { class: "stage" });
  readonly el: HTMLElement;
  readonly tabs: HTMLElement;
  private index = 0;
  private tabEls: HTMLButtonElement[];

  constructor(private cards: Card[]) {
    this.tabEls = cards.map((c, i) =>
      h("button", { class: `tab ${c.section}`, type: "button", role: "tab", title: `Ctrl+${i + 1}`, onclick: () => this.go(i, true) }, c.title));
    this.tabs = h("div", { class: "tabs", role: "tablist", "aria-label": "Sekcje" }, this.tabEls);
    cards.forEach((c, i) => {
      c.el.addEventListener("click", (e) => {
        if (i !== this.index) { e.stopPropagation(); this.go(i, true); }
      }, true);
      this.stage.append(c.el);
    });
    this.el = h("section", { class: "deck", "aria-label": "Pulpit", tabIndex: -1 },
      this.stage,
      iconButton("left", "Poprzednia karta (←)", () => this.go(this.index - 1, true), "nav prev"),
      iconButton("chevron", "Następna karta (→)", () => this.go(this.index + 1, true), "nav next"));
    this.pointer();
    this.go(0);
  }

  get active() { return this.cards[this.index]; }

  show(s: Section, focus = false) { this.go(this.cards.findIndex((c) => c.section === s), focus); }

  go(i: number, focus = false) {
    const n = this.cards.length;
    this.index = ((i % n) + n) % n;
    this.cards.forEach((c, j) => {
      let off = j - this.index;
      if (off > n / 2) off -= n;
      if (off < -n / 2) off += n;
      c.el.style.setProperty("--off", String(off));
      c.el.style.setProperty("--dist", String(Math.abs(off)));
      c.el.classList.toggle("active", off === 0);
      // Karta przeskakująca z jednego końca na drugi nie może przelecieć przez środek.
      const prev = Number(c.el.dataset.off ?? off);
      c.el.classList.toggle("jump", Math.abs(prev - off) > 2);
      c.el.dataset.off = String(off);
      c.el.inert = false;
      c.el.querySelector<HTMLElement>(".card-body")!.inert = off !== 0;
      c.el.setAttribute("aria-hidden", String(off !== 0));
      this.tabEls[j].setAttribute("aria-selected", String(off === 0));
      this.tabEls[j].tabIndex = off === 0 ? 0 : -1;
    });
    this.active.refresh();
    if (focus) this.focus();
  }

  focus() { this.el.focus({ preventScroll: true }); }

  key(e: KeyboardEvent): boolean {
    const typing = e.target instanceof HTMLInputElement;
    if (e.ctrlKey || e.altKey || e.metaKey) return false;
    if (!typing || (e.target as HTMLInputElement).value === "") {
      if (e.key === "ArrowLeft") { this.go(this.index - 1, true); return true; }
      if (e.key === "ArrowRight") { this.go(this.index + 1, true); return true; }
    }
    if (typing && [" ", "Home", "End"].includes(e.key)) return false;
    // Enter i spacja na przycisku mają działać jak zwykle.
    if (e.target instanceof HTMLButtonElement && ["Enter", " "].includes(e.key)) return false;
    if (this.active.key(e)) return true;
    // Pisanie na karcie od razu szuka.
    if (!typing && e.key.length === 1 && e.key !== "/" && e.key !== " " && this.active.search) this.active.search.focus();
    return false;
  }

  private pointer() {
    let start: number | null = null;
    let wheelLock = 0;
    this.stage.addEventListener("pointerdown", (e) => { if (!(e.target as Element).closest("button,input")) start = e.clientX; });
    window.addEventListener("pointerup", (e) => {
      if (start === null) return;
      const dx = e.clientX - start;
      start = null;
      if (Math.abs(dx) > 70 && !getSelection()?.toString()) this.go(this.index + (dx < 0 ? 1 : -1), true);
    });
    this.stage.addEventListener("wheel", (e) => {
      if (Math.abs(e.deltaX) < 20 || Math.abs(e.deltaX) < Math.abs(e.deltaY)) return;
      e.preventDefault();
      if (Date.now() < wheelLock) return;
      wheelLock = Date.now() + 380;
      this.go(this.index + (e.deltaX > 0 ? 1 : -1));
    }, { passive: false });
  }
}

export function cardShell(section: Section, title: string, tools: Node[], filters: Node | null, body: Node, hints: [string, string][]) {
  return h("article", { class: `card ${section}`, "aria-label": title },
    h("div", { class: "card-body" },
      h("header", null, h("h2", null, title), h("div", { class: "card-tools" }, tools)),
      filters,
      body,
      h("footer", null, hints.map(([k, t]) => h("span", null, h("kbd", null, k), t)))));
}
