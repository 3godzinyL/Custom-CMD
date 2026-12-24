import { FitAddon } from "@xterm/addon-fit";
import { Unicode11Addon } from "@xterm/addon-unicode11";
import { WebLinksAddon } from "@xterm/addon-web-links";
import { WebglAddon } from "@xterm/addon-webgl";
import { Terminal } from "@xterm/xterm";
import { app, attempt, copy, toast } from "./app";
import { call } from "./bridge";
import { h } from "./dom";
import type { SessionInfo, SessionState } from "./types";

const THEME = {
  background: "#101216", foreground: "#dcdde0", cursor: "#f2c14e", cursorAccent: "#101216", selectionBackground: "#3d4350",
  black: "#1b1e24", red: "#ef7a6d", green: "#8cc9a1", yellow: "#f2c14e", blue: "#7fb7e6", magenta: "#c3b1e8", cyan: "#7fcfcb", white: "#dcdde0",
  brightBlack: "#767c89", brightRed: "#ff9d90", brightGreen: "#a9dfba", brightYellow: "#ffd87a", brightBlue: "#a5cff3", brightMagenta: "#d9ccf4", brightCyan: "#a3e4e0", brightWhite: "#ffffff",
};
/** Potwierdzamy wyjście porcjami, żeby nie dokładać wywołania do każdej klatki. */
const ACK_EVERY = 256 << 10;
const utf8 = new TextEncoder();

export class Term {
  readonly el = h("div", { class: "term" });
  readonly xterm: Terminal;
  state: SessionState;
  cwd: string;
  private fit = new FitAddon();
  private seq = -1;
  private early: { seq: number; data: string }[] = [];
  private replaying = true;
  private outbox = "";
  private sending = false;
  private unacked = 0;
  private touched = false;
  /** Czy w tej sesji coś już wpisano albo uruchomiono. */
  used = false;
  private lastKey = 0;
  private size = "";

  constructor(readonly info: SessionInfo, private shortcut: (e: KeyboardEvent) => boolean) {
    this.state = info.state;
    this.cwd = info.cwd;
    this.xterm = new Terminal({
      fontFamily: '"JetBrains Mono Variable", Consolas, monospace',
      fontSize: app.boot.settings.fontSize,
      lineHeight: 1.2,
      theme: THEME,
      cursorBlink: !app.boot.settings.reduceMotion,
      scrollback: 10_000,
      allowProposedApi: true,
      windowsPty: { backend: "conpty", buildNumber: app.boot.windowsBuild },
    });
    this.xterm.loadAddon(this.fit);
    this.xterm.loadAddon(new Unicode11Addon());
    this.xterm.unicode.activeVersion = "11";
    this.xterm.loadAddon(new WebLinksAddon((_e, url) => void attempt(() => call("shell.openUrl", { url }))));
    this.xterm.onData((d) => this.input(d));
    this.xterm.attachCustomKeyEventHandler((e) => this.key(e));
  }

  /** Pokazuje dotychczasowe wyjście, a potem dogania zdarzenia, które przyszły w międzyczasie. */
  async attach() {
    this.xterm.open(this.el);
    try {
      const gl = new WebglAddon();
      gl.onContextLoss(() => gl.dispose()); // xterm wraca wtedy do rysowania w DOM
      this.xterm.loadAddon(gl);
    } catch { /* brak WebGL: zostaje renderer DOM */ }
    this.resize();
    await this.replay();
  }

  async replay() {
    this.replaying = true;
    this.seq = -1;
    const s = await call<{ seq: number; data: string }>("session.snapshot", { id: this.info.id });
    this.xterm.reset();
    // Odtwarzane zapytania o terminal wywołałyby ponowne odpowiedzi wysłane do powłoki.
    await new Promise<void>((done) => this.xterm.write(s.data, done));
    this.replaying = false;
    this.seq = s.seq;
    const early = this.early;
    this.early = [];
    early.forEach((o) => this.output(o.seq, o.data));
  }

  output(seq: number, data: string) {
    if (this.seq < 0) return void this.early.push({ seq, data });
    if (seq <= this.seq) return;
    this.seq = seq;
    const n = utf8.encode(data).length;
    this.xterm.write(data, () => {
      this.unacked += n;
      if (this.unacked < ACK_EVERY) return;
      void call("session.ack", { id: this.info.id, bytes: this.unacked }).catch(() => {});
      this.unacked = 0;
    });
  }

  setState(state: SessionState, cwd: string) {
    this.state = state;
    this.cwd = cwd;
    if (state === "prompt") this.touched = false;
    if (state === "running") this.used = true;
    if (state === "exited") this.xterm.options.cursorBlink = false;
  }

  private key(e: KeyboardEvent): boolean {
    if (e.type !== "keydown") return true;
    if (this.shortcut(e)) return false;
    const k = e.key.toLowerCase();
    if (e.ctrlKey && !e.altKey && k === "c" && this.xterm.hasSelection()) {
      void copy(this.xterm.getSelection());
      this.xterm.clearSelection();
      return false;
    }
    // false bez preventDefault: przeglądarka wywoła zdarzenie paste, które obsługuje xterm.
    if (e.ctrlKey && !e.altKey && k === "v") return false;
    return true;
  }

  /** Ukośnik na początku pustego wiersza otwiera paletę; w środku polecenia to zwykły znak. */
  private atEmptyPrompt(): boolean {
    if (this.state !== "prompt") return false;
    if (!this.touched) return true;
    if (Date.now() - this.lastKey < 150) return false; // echo ostatniego klawisza mogło jeszcze nie wrócić
    const b = this.xterm.buffer.active;
    const line = b.getLine(b.baseY + b.cursorY)?.translateToString(true) ?? "";
    return line.trimEnd().endsWith(">") && b.cursorX >= line.trimEnd().length;
  }

  private input(d: string) {
    if (this.replaying) return;
    if (this.state === "exited") return;
    if (d === "/" && this.atEmptyPrompt()) return app.openPalette("/", true);
    if (!d.startsWith("\x1b[?") && !d.startsWith("\x1b[I") && !d.startsWith("\x1b[O")) this.touched = this.used = true;
    this.lastKey = Date.now();
    this.send(d);
  }

  /** Jedno wywołanie naraz: klawisze zawsze docierają do powłoki w kolejności wpisania. */
  send(d: string) {
    this.outbox += d;
    if (!this.sending) void this.flush();
  }

  private async flush() {
    this.sending = true;
    try {
      while (this.outbox) {
        const data = this.outbox;
        this.outbox = "";
        await call("session.write", { id: this.info.id, data });
      }
    } catch (e) {
      this.outbox = "";
      toast((e as Error).message, "error");
    } finally {
      this.sending = false;
    }
  }

  resize() {
    if (!this.el.offsetParent || this.el.clientHeight < 40) return;
    this.fit.fit();
    const { cols, rows } = this.xterm;
    const s = `${cols}x${rows}`;
    if (s === this.size) return;
    this.size = s;
    void call("session.resize", { id: this.info.id, cols, rows }).catch(() => {});
  }

  applySettings() {
    this.xterm.options.fontSize = app.boot.settings.fontSize;
    this.xterm.options.cursorBlink = !app.boot.settings.reduceMotion;
    this.resize();
  }
}
