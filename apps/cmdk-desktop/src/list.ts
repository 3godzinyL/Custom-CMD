import { h, icon } from "./dom";

export interface Action { label: string; run: () => void; primary?: boolean; key?: string }

export interface Row<T> {
  id: string;
  item: T;
  main: Node;
  meta?: Node;
  /** Etykieta grupy, wyświetlana, gdy różni się od poprzedniej. */
  group?: string;
  hero?: boolean;
  dim?: boolean;
  details: () => { info: [string, Node | string][]; actions: Action[] };
  enter: () => void;
}

/** Lista z jednym zaznaczonym wierszem, który można rozwinąć. Wspólna dla wszystkich kart. */
export class List<T> {
  readonly el = h("div", { class: "list", role: "listbox", tabIndex: -1 });
  private rows: Row<T>[] = [];
  private nodes: HTMLElement[] = [];
  private index = 0;
  private open = false;
  private empty: Node | string = "";
  /** Wpisano nowe szukanie, a lista jeszcze pokazuje stare wyniki: Enter nie może wtedy nic uruchomić. */
  stale = false;

  constructor(label: string) {
    this.el.setAttribute("aria-label", label);
  }

  set(rows: Row<T>[], empty: Node | string) {
    this.stale = false;
    const first = this.rows[0]?.id;
    const keep = this.rows[this.index]?.id;
    const before = this.nodes[this.index]?.offsetTop ?? 0;
    this.rows = rows;
    this.empty = empty;
    const at = keep ? rows.findIndex((r) => r.id === keep) : -1;
    if (at < 0) this.open = false;
    // Zaznaczenie na pierwszym wierszu zostaje na pierwszym, żeby nowe polecenie było od razu pod Enterem.
    // Tak samo, gdy użytkownik pracuje gdzie indziej, a na górze pojawiło się coś nowego.
    const away = !this.el.closest(".card")?.contains(document.activeElement);
    if ((this.index === 0 && !this.open) || (away && rows[0]?.id !== first)) {
      this.index = 0;
      this.open = false;
      this.render();
      this.el.scrollTop = 0;
      return;
    }
    this.index = Math.max(at, 0);
    this.render();
    // Nowe wiersze nad zaznaczonym nie mogą go przesunąć pod kursorem.
    if (at >= 0) this.el.scrollTop += (this.nodes[this.index]?.offsetTop ?? 0) - before;
  }

  get selected() { return this.rows[this.index]; }

  select(id: string, open = true) {
    const i = this.rows.findIndex((r) => r.id === id);
    if (i < 0) return;
    this.index = i;
    this.open = open;
    this.render(true);
  }

  private render(scroll = false) {
    const top = this.el.scrollTop;
    this.nodes = [];
    this.el.replaceChildren();
    if (!this.rows.length) {
      this.el.append(h("div", { class: "empty" }, this.empty));
      return;
    }
    let group: string | undefined;
    this.rows.forEach((r, i) => {
      if (r.group !== undefined && r.group !== group) {
        group = r.group;
        this.el.append(h("div", { class: "group", role: "presentation" }, group));
      }
      const node = this.node(r, i);
      this.nodes.push(node);
      this.el.append(node);
    });
    this.el.scrollTop = top;
    if (scroll) this.reveal();
  }

  private node(r: Row<T>, i: number): HTMLElement {
    const on = i === this.index;
    const line = h("div", {
      class: "line",
      onclick: () => { if (this.index === i) this.open = !this.open; else { this.index = i; this.open = true; } this.render(true); },
      ondblclick: () => r.enter(),
    }, h("span", { class: "main" }, r.main), r.meta && h("span", { class: "meta" }, r.meta), icon("chevron") as unknown as Node);
    const cls = ["row", r.hero && "hero", r.dim && "dim", on && "on", on && this.open && "open"].filter(Boolean).join(" ");
    const el = h("div", { class: cls, role: "option", "aria-selected": String(on), id: `opt-${this.el.getAttribute("aria-label")}-${i}`.replace(/\s/g, "") }, line);
    if (on && this.open) {
      const d = r.details();
      el.append(h("div", { class: "details" },
        d.info.length > 0 && h("dl", null, d.info.flatMap(([k, v]) => [h("dt", null, k), h("dd", null, v)])),
        h("div", { class: "btns" }, d.actions.map((a) => h("button", { type: "button", class: a.primary ? "btn primary" : "btn", onclick: () => a.run() }, a.label))),
      ));
    }
    return el;
  }

  private reveal() {
    this.nodes[this.index]?.scrollIntoView({ block: "nearest" });
  }

  /** Zwraca true, jeśli klawisz został obsłużony. */
  key(e: KeyboardEvent): boolean {
    const last = this.rows.length - 1;
    if (last < 0) return false;
    const go = (i: number) => { this.index = Math.min(Math.max(i, 0), last); this.open = false; this.render(true); return true; };
    switch (e.key) {
      case "ArrowDown": return go(this.index + 1);
      case "ArrowUp": return go(this.index - 1);
      case "PageDown": return go(this.index + 8);
      case "PageUp": return go(this.index - 8);
      case "Home": return go(0);
      case "End": return go(last);
      case "Enter": if (!this.stale) this.selected?.enter(); return true;
      case " ": this.open = !this.open; this.render(true); return true;
      default: return false;
    }
  }
}
