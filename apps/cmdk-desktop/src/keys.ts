const NAMES: Record<string, string> = { " ": "Space", ArrowUp: "↑", ArrowDown: "↓", ArrowLeft: "←", ArrowRight: "→" };

/** Zapis skrótu z klawiatury, np. `Ctrl+Shift+T`. Pusty tekst dla samych modyfikatorów. */
export function chord(e: KeyboardEvent): string {
  if (["Control", "Shift", "Alt", "Meta", "AltGraph", "Dead"].includes(e.key)) return "";
  // `code` zamiast `key`: polski układ z AltGr i Shiftem nie zmienia wtedy litery skrótu.
  const key = /^Key[A-Z]$/.test(e.code) ? e.code.slice(3) : /^Digit\d$/.test(e.code) ? e.code.slice(5) : NAMES[e.key] ?? e.key;
  return [e.ctrlKey && "Ctrl", e.altKey && "Alt", e.shiftKey && "Shift", key].filter(Boolean).join("+");
}

/** Skrót musi mieć Ctrl lub Alt albo być klawiszem funkcyjnym, żeby nie blokować pisania. */
export const isBindable = (c: string) => /^(Ctrl|Alt)\+/.test(c) || /^(Shift\+)?F\d{1,2}$/.test(c);
/** Klawisze, bez których terminal przestaje być używalny. */
export const RESERVED = new Set(["Ctrl+C", "Ctrl+V", "Ctrl+D", "Ctrl+Z", "Ctrl+J", "Ctrl+`", "Ctrl+1", "Ctrl+2", "Ctrl+3", "Ctrl+4", "Ctrl+5"]);
