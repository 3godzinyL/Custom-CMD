import "@fontsource-variable/jetbrains-mono";
import "@xterm/xterm/css/xterm.css";
import { FitAddon } from "@xterm/addon-fit";
import { Unicode11Addon } from "@xterm/addon-unicode11";
import { WebglAddon } from "@xterm/addon-webgl";
import { Terminal } from "@xterm/xterm";

/** Rozmiar czcionki dobieramy tak, żeby okno miało ok. 120–170 kolumn, jak prawdziwa konsola. */
const fixed = Number(new URLSearchParams(location.search).get("font"));
const fontSize = () => fixed || Math.max(9, Math.min(17, Math.floor(innerWidth / 132 / 0.6)));

await document.fonts.load('16px "JetBrains Mono Variable"');
const term = new Terminal({ fontFamily: '"JetBrains Mono Variable", Consolas, monospace', fontSize: fontSize(), lineHeight: 1, letterSpacing: 0, scrollback: 0, cursorBlink: true, allowProposedApi: true, customGlyphs: true, theme: { background: "#0c0c0c", foreground: "#cccccc", cursor: "#ffffff" } });
const fit = new FitAddon();
term.loadAddon(fit);
term.loadAddon(new Unicode11Addon());
term.unicode.activeVersion = "11";
term.open(document.getElementById("t")!);
try { term.loadAddon(new WebglAddon()); } catch { /* bez WebGL zostaje wolniejsze rysowanie w DOM */ }
fit.fit();

const ws = new WebSocket(`${location.protocol === "https:" ? "wss" : "ws"}://${location.host}/ws?${term.cols}x${term.rows}`);
ws.binaryType = "arraybuffer";
ws.onmessage = (e) => term.write(new Uint8Array(e.data));
ws.onclose = () => term.write("\x1b[0m\x1b[?1003l\r\n\r\nCMDK zakończył pracę. Odśwież stronę, aby uruchomić go ponownie.\x1b[?25l");
const send = (s: string) => { if (ws.readyState === 1) ws.send(s); };
term.onData(send);
term.onResize(({ cols, rows }) => send(`\x1b[8;${rows};${cols}t`));
addEventListener("resize", () => { term.options.fontSize = fontSize(); fit.fit(); });
term.parser.registerOscHandler(52, (d) => {
  const text = new TextDecoder().decode(Uint8Array.from(atob(d.split(";")[1] ?? ""), (c) => c.charCodeAt(0)));
  void navigator.clipboard?.writeText(text).catch(() => {});
  return true;
});
// Klawisze, które przeglądarka zabrałaby dla siebie.
term.attachCustomKeyEventHandler((e) => { if (/^F\d+$/.test(e.key) || (e.altKey && !e.ctrlKey)) e.preventDefault(); return true; });
term.focus();
