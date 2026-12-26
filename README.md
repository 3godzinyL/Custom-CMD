# CMDK

Centrum środowiska deweloperskiego w konsoli. `cmdk` to zwykły program konsolowy: uruchamia się w oknie CMD,
PowerShell albo Windows Terminal i steruje prawdziwym `cmd.exe` (ConPTY).
Wymaga 64-bitowego Windows 10 1809 lub nowszego. Nie potrzebuje WebView2, administratora ani dodatkowych bibliotek.

## Instalacja

`releases\CMDK_1.0.0_x64-setup.exe` instaluje program dla bieżącego użytkownika i dopisuje go do PATH.
W nowym oknie konsoli wpisz `cmdk`. `releases\cmdk.exe` działa też bez instalacji.
Pliki nie są podpisane, więc SmartScreen może pokazać ostrzeżenie.

## Obsługa

| Klawisz | Działanie |
|---|---|
| `←` `→` | obrót karuzeli (sama obraca się co kilka sekund), na liście: poprzednia i następna sekcja |
| `↓` `↑` | z karuzeli na kafelki sekcji, z kafelków do CMD i z powrotem |
| `Enter` | kafelek: uruchom; karuzela: pełna lista sekcji |
| `Tab` albo pisanie | rozwinięcie CMD w dół |
| `Spacja` | na liście: szczegóły z przyciskami |
| `/` | paleta poleceń, np. `/cd`, `/history`, `/codex`, `/doctor` |
| `F12` | przełączanie między karuzelą a CMD |
| `Alt+1`…`Alt+9` | karty |
| `Shift+PgUp` | przewijanie wyjścia |
| `Esc` | wstecz |
| `/exit` albo `×` w rogu | koniec |

Mysz: klik w przedmiot, kafelek, wiersz, kartę lub pasek CMD, przeciąganie karuzeli i paska przewijania, kółko.
Kółko w górę na początku wyjścia CMD wraca do karuzeli.
W CMD działają też polskie słowa: `paleta`, `karuzela`, `polecenia`, `projekty`, `agenci`, `środowiska`, `akcje`, `ustawienia`.

### Dodawanie katalogów

Pierwszy kafelek w Projektach, `Alt+N` albo słowo `dodaj` w CMD. Ekran pokazuje projekty znalezione na dyskach, dyski z wolnym
miejscem i folder użytkownika jako drzewo. `→` rozwija, `Enter` albo przycisk `+ dodaj` dodaje, ponowny klik cofa.
Można też wpisać nazwę albo wkleić ścieżkę, także sieciową. `F2` pokazuje ukryte foldery, `F5` odświeża.
Program tylko czyta katalogi. Dysk, który nie odpowiada, nie blokuje reszty.

### Tryb świąteczny

Ustawienia → Święta albo słowo `święta` w CMD. Wybór jest zapamiętywany.

Opcje: `cmdk <katalog>`, `cmdk --no-intro`, `cmdk --version`. Animacje ogranicza `/settings`, liczbę klatek zmienna `CMDK_FPS` (5–60).

## Budowanie na Windows

Potrzebne: Rust (MSVC) i Visual Studio Build Tools z C++.

```bat
cargo build --release -p cmdk-console
```

Wynik: `target\release\cmdk.exe`. Instalator (NSIS 3): `makensis /DEXE=<pełna ścieżka do cmdk.exe> /DOUT=<setup.exe> installer\cmdk.nsi`.

Podgląd w przeglądarce, tylko do pracy nad wyglądem: `npm install && npm run build` w `apps\cmdk-devserver`,
potem `cargo build -p cmdk-console -p cmdk-devserver` i `target\debug\cmdk-devserver --dist apps\cmdk-devserver\dist`.
Daje dostęp do powłoki, więc domyślnie słucha tylko na 127.0.0.1; `--expose` to zmienia.

## Testy

```bat
cargo test --workspace --lib
cargo test -p cmdk-console -- --test-threads=2
cargo test -p cmdk-core -- --test-threads=2
```

`tests/terminal/tools.rs` uruchamia prawdziwe git, npm, cargo i python. Brak narzędzia to błąd, nie ciche pominięcie;
świadomie pomija się je przez `CMDK_SKIP_TOOLS=python,cargo`.

## Układ

| Warstwa | Gdzie |
|---|---|
| Terminal Engine | `crates/cmdk-terminal`, `cmdk-security` (Job Objects, DPAPI, weryfikacja plików) |
| Intelligence Engine | `cmdk-discovery`, `cmdk-agents`, `cmdk-projects`, `cmdk-history`, `cmdk-launcher`, `cmdk-command-palette`, `cmdk-plugin-api`, `cmdk-diagnostics`, `cmdk-database` |
| Experience Engine | `apps/cmdk-console`: `scene` (karuzela 3D), `pages` (sekcje), `palette`, `term` (CMD), `tty` (konsola Windows) |

`cmdk-core` spina silnik. Interfejs zna tylko `Engine::call(metoda, json)` i strumień zdarzeń.
C++20 w `native/windows` jest za C ABI i odczytuje dane procesów oraz plików; nie jest warstwą bezpieczeństwa.
`apps/cmdk-desktop` to poprzednia wersja z oknem. Nie jest budowana i można ją usunąć.

## Dane

`%LOCALAPPDATA%\dev.cmdk.desktop\data` (inne miejsce: `CMDK_DATA_DIR`). Nic nie jest wysyłane.
Rozpoznane sekrety w historii są maskowane, a oryginał szyfruje DPAPI. Dziennik nie zawiera poleceń ani wyjścia terminala.

## Pluginy

Katalog z `plugin.json` w `%LOCALAPPDATA%\dev.cmdk.desktop\data\plugins`. Przykład: `plugins/git-skroty`.
Plugin tylko dodaje polecenia `/nazwa`, wymaga zgody i wyłącza się, gdy jego pliki się zmienią.
