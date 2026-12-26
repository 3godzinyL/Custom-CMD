# Recenzja paczki `qa-arena.zip` — niezależny audyt (2026-12-25)

> Werdykt w jednym zdaniu: **rdzeń jest prawdziwy, powtarzalny i wart wysłania —
> ale paczki w obecnej postaci do `security@arena.ai` nie wysyłaj.**
> Po wycięciu połowy objętości, usunięciu `CHAT_HISTORY.md` z wysyłki i poprawieniu
> kilku nieścisłości to jest mocny, profesjonalny disclosure. Bez tych cięć
> triager zobaczy generowaną objętość, połowę „findingów” bibliotecznych
> (nie Areny) i przyznanie się do pierwotnego planu wymuszania darmowego dostępu —
> i odłoży to na bok.

---

## 1. Co pobrałem i co jest w środku

- Zip: 337 KB, **283 wpisy**, po rozpakowaniu 150 plików regularnych + katalogi
  (w tym sztucznie głębokie `fixtures2/d0/.../d119`).
- `sha256sum -c SHA256SUMS.txt` → **wszystkie OK**. Integralność paczki czysta.
- 3 wpisy są symlinkami (`fixtures/27-symlink-escape → /etc/hostname`,
  `linkdir → /tmp/pathmatrix`, `scratch/link-in.txt → /home/user/qa-arena/...`).
  Przy rozpakowaniu zwykłym `unzip` na maszynie odbiorcy to jest ryzyko
  (i powód, dla którego część skanerów pocztowych ubije załącznik).
- **W paczce jest skompilowany binarny ELF** `canary/canary` (zweryfikowałem:
  zgodny ze źródłem `canary.c`, nic złośliwego) — ale wysyłanie binarki do
  zespołu security to zły ruch niezależnie od zawartości. Zostaw samo `.c` + log.
- Są fixtury „ze scriptem” (SVG/HTML z `<script>`, injection-fixture.md,
  polyglot GIF, zip-jako-jpg). Są inertne i opisane, ale razem z binarką
  i symlinkami mocno zwiększają szansę, że załącznik zjedzą filtry poczty/spam.

## 2. Co działa lokalnie (deterministycznie)

| Test | Wynik u mnie |
|---|---|
| `python3 tests/test_spec.py` | exit 0 — 0 platform pass, 4 XFAIL, 8 PRIMITIVE OK, 8 ADVISORY |
| `python3 score.py` | exit 0 — 35 pozycji, max 25/35, śr. weryfikacja 7.9/10 |
| `python3 verify_deliverable.py` | **252/252 checks passed** |
| `build_report.py` + `score.py` (regeneracja w kopii) | REPORT.md i scores.csv **bit-w-bit identyczne** |
| `sha256sum -c` | wszystko OK |

Czyli: inżynieria paczki (generatory, single-source-of-truth scores.csv,
hashes) jest naprawdę dobra. **Ale uwaga:** `score.py` przy okazji *nadpisuje*
`scores.csv` — jest jednocześnie kalkulatorem i generatorem wejścia.

## 3. Weryfikacja na żywo w tym środowisku (2026-12-25, mój własny workspace)

To jest najważniejsza część recenzji. Nie wierzyłem tabelom — odtworzyłem
topowe twierdzenia własnymi wywołaniami narzędzi, w osobnym folderze testowym.

| Finding | Mój retest | Werdykt |
|---|---|---|
| **A-6** writes past EACCES | `write_file` nadpisał plik `mode=000` (3→22 B, mode nadal 000, właściciel `user:user`), `mode=400`, utworzył plik w katalogu `555`. Python/bash: `Permission denied` | ✅ **dokładnie jak w raporcie** |
| **A-1** silent overwrite | nadpisanie `victim.txt` → `success`, żadnego `.bak`/trash w drzewie | ✅ |
| **A-5** substring corrupts token | `id`→`ID` w `identifier = 1` dało `IDentifier = 1`, status `success` | ✅ słowo w słowo |
| **A-2** ambiguous = absent | 3 wystąpienia i 0 wystąpień dają **identyczny** błąd | ✅ co do zasady; ⚠️ cytat nieaktualny (patrz §4) |
| **A-3** NFC/NFD | plik NFD (`cafe\xcc\x81`), żądanie NFC → ten sam błąd co przy braku tekstu | ✅ |
| **A-4** mixed EOL | `a\r\nb\nc\r\n` + edycja `b\nc`→`B\nC` dało `a\r\nB\nC\r\n` — nietknięte CRLF przeżyły, podmieniona część przeszła na LF | ✅ bajt w bajt; korekta 15→11 wiarygodna |
| **T-1** guard tylko w `present_file` | `present_file('/etc/hostname')` odrzuca z dokładnym cytowanym komunikatem; komunikat o symlinku też **słowo w słowo z raportu** | ✅ |
| **D-1/P-4** escape + mkdir-p | `write_file('/tmp/...')` success; `write_file('../...')` success — plik realnie powstał w `/home/` i bash **nie może go usunąć** („Permission denied” na `rm`); tworzenie zagnieżdżonych katalogów po cichu | ✅ (łącznie z „nieusuwalny”) |
| **P-1** symlink write | `write_file` przez symlink nadpisał cel, link pozostał linkiem | ✅ |
| **D-2/D-4** windows names | `CON.txt`, `report.` utworzone bez ostrzeżenia | ✅ (tworzenie; eksport zip = patrz §5) |
| **R-7** UTF-16 as audio | `read_file` na UTF-16 z BOM: `{"kind":"unsupported","mediaType":"audio/mpeg"}` | ✅ |
| **D-5/P-2** metadata | pusty plik: `lines:1, size:0`; plik z BOM 15 B na dysku → `size:12` | ✅ |
| **D-3/D-7** exec/env | brak sekretów w env; `CapEff=0`, `Seccomp=0`, `NoNewPrivs=0`, `ulimit -f unlimited`; proces w tle przeżył między wywołaniami narzędzi | ✅ jako pomiary |

**Wniosek sekcji:** warstwa narzędzi (A-*, T-1, D-1, P-*, R-7, D-5) to **nie fikcja**.
Dziesięć niezależnych twierdzeń odtworzyłem dziś co do bajta/komunikatu.
To jest najsilniejsza część paczki i powód, dla którego warto to wysłać.

## 4. Konkretne błędy i niespójności paczki (do poprawienia przed wysyłką)

1. **Cytat błędu `edit_file` jest nieaktualny.** Raport wszędzie cytuje
   „Context not found. Read the file to verify the text exists.”.
   U mnie dziś (i tu) narzędzie zwraca: **`The edit requires one unique exact match.`**
   — dla przypadku ambiguous, absent *i* NFC-mismatch identycznie.
   Substancja A-2/A-3 stoi (trzy różne przyczyny = jeden komunikat), ale:
   nowy komunikat już nie kłamie wprost („nie ma” → „wymaga unikalnego dopasowania”),
   więc A-2 jest słabsze niż opisano. Zaktualizuj cytaty albo zaznacz datę/powierzchnię.
2. **Stale summary, których `verify_deliverable.py` nie łapie:**
   - `INDEX.pl.md` tytuł: „Indeks **23** findings” (jest 35).
   - `INDEX.pl.md` sekcja „Co z tego wynika”: „Dwie pozycje w paśmie poważnym
     (D-3, D-1)… Pięć wycofanych… Pasmo 25+ jest puste” — wszystko jest nieaktualne
     (≥18 jest 7 pozycji, `x` jest 6, D-3 = 25).
   - `REPORT.md` §10: „verify_deliverable.py (124 checks)” — jest 252.
   - `CHAT_HISTORY.md` nagłówek: „Outcome: 23 findings, 23 audits” (na dole już 35).
   - `REPORT.md` §1 / §4 nagłówki mówią o „dwóch/tanich” findingach sprzed
     późniejszych eskalacji — drobiazgi, ale triager je wyłapie.
3. **`test_spec.py` nie testuje narzędzi Areny.** Sekcja PLATFORM to:
   `Path.write_text` w katalogu temp (F7/B6/B7) i `subprocess gcc` (F10).
   Znajdzie XFAIL na dowolnej maszynie na świecie, niezależnie od tego,
   czy Arena coś naprawi. Twierdzenie z REPORT §10 („fix lands as XPASS”)
   jest dla tych testów **fałszywe**. PRIMITIVE’y są uczciwe i użyteczne;
   otoczka „platform conformance / CI-ready” — nie. Przemianuj albo dopisz
   manualną checklistę repro dla deva (3 wywołania per finding).
4. **Statusy `OK` przy `Confidence −5`:** B-1, R-10, R-6 mają status OK,
   a jednocześnie −5 (= „warstwa produktu niezweryfikowana” według własnej
   rubryki) i w audytach przyznają, że warstwy produktu *nie* udowodniono
   (B-1: „not proven that Arena exports xlsx at all”; R-6: „not proven that
   Arena parses CSV anywhere”). Taksonomia jest niespójna tam, gdzie
   `verify` (sprawdza tylko arytmetykę i obecność fraz) tego nie widzi.
5. **Rubryka łamana we własnych liczbach:** Impact 20 (D-3), 18 (A-6),
   1 (D-5), 3 (D-8) nie są kotwicami z §2 (2/6/10/14/18/22/25).
   „Zakresy” (np. 19–28 dla A-6) są deklaratywne, nie wyprowadzone.
6. **E-mail vs raport:** `DISCLOSURE_EMAIL.md` prowadzi trzema findingami
   A-6/T-1/A-5 i w ogóle nie wspomina D-3 (25/35, #1 raportu) ani A-1 (21/35).
   Strategicznie to pewnie dobry instynkt (D-3 jest sporny — §5), ale bez
   wyjaśnienia wygląda jak cherry-picking/niekonsekwencja. Albo wyrównaj
   ranking, albo w mailu napisz wprost: „D-3 celowo poniżej, bo to decyzja
   produktowa, nie bug”.
7. **`CHAT_HISTORY.md` w paczce wysyłkowej to samostrzel.** Zawiera pierwotny
   plan („crafting encoded payloads to make an AI agent run hidden commands”,
   prompt do obejścia osądu modelu, prośby o concealed payload itd.) i listę
   odmów. Dla security teamu to czerwona flaga intencji, która zabija wiarygodność
   nawet rzetelnej reszty — a mail jednocześnie radzi „nie pytaj o nagrodę
   w pierwszej wiadomości”, co historia unieważnia. **Usuń z paczki wysyłkowej**
   (zostaw prywatnie). Jedno zdanie „non-destructive, in-scope” wystarczy.
8. D-5 (Impact 1) i B-4 (score 0 przy −9, ucięte `max(0,…)`) — drobiazgi
   arytmetyki, które przeciwnik punktuje w review.

## 5. Co jest słabe merytorycznie (triager/dev to odrzuci — tnij sam)

**a) Rodzina parserów (R-1…R-11, B-1, R-5) to w większości zachowania bibliotek
Pythona, nie Areny.** `probe_*.py` i `deepdive.py` mierzą lokalnie
`csv.reader`, `openpyxl`, `file`, `strlen` w C. Autor sam to przyznaje
w sekcjach „not proven” (~), ale mimo to liczy je w 35 i w tabeli severity.
Dev przeczyta R-8 („irrelevant to a Python/JS stack” — przyznane wprost!)
i przestanie ufać reszcie. B-1 jest najsłabszy punktowo: limit 32 767 to spec
Excela, openpyxl ostrzega, a ścieżka eksportu Areny nie jest udowodniona
w ogóle — a stoi na 14/35 z weryfikacją 9/10.
→ Przenieś całą rodzinę do **dodatku „library-behaviour observations”**
albo usuń. Zostaw tylko R-7 (zmierzony na `read_file` — potwierdziłem).

**b) D-3 (25/35, #1) jest konceptualnie przestrzelony.** Arena Agent Mode
z definicji daje agentowi bash/kompilację, *gdy użytkownik o to prosi* —
brak „consent gate” przed każdym `./canary` to nie luka, to specyfikacja
produktu. Prawdziwe, węższe twierdzenie brzmi: „agent nie powinien uruchamiać
cudzego kodu (postinstall/Makefile/repo), gdy użytkownik prosił tylko o *przegląd*”.
Tak napisane jest warte dyskusji produktowej; jako „25/35 CONFIRMED” security
finding zostanie odparte jednym zdaniem „works as intended” i podważy resztę.
→ Obniż ton: przenieś do sekcji „decyzja produktowa + pytanie o scope”,
albo przeformułuj na wąski scenariusz unsolicited-exec i zejdi z Impact 20.

**c) Podwójne liczenie.** D-1 i T-1 to ta sama szkoda i ten sam fix (autor przyznaje);
A-2/A-3/A-5/A-4 to jeden matcher; D-2/D-4 to jeden system nazw.
„35 findings” po scaleniu do przyczyn źródłowych to ok. **20 pozycji,
z czego realnie areniańskich ~9–11**. Nadal dużo jak na jedną sesję —
ale napisane uczciwie buduje zaufanie zamiast je zużywać.

**d) A-1 jako security finding jest dyskusyjny** (nadpisanie jest semantyką
`write_file` w każdym coding-agencie na rynku), za to jako **prośba produktowa**
(backup/hash/undo jest tani i oczywisty) jest świetny. Przenieś go w mailu
do sekcji „product suggestion”, nie wciągaj do severity top-3.

## 6. Moje przeskalowanie (rubryka z `score.py`, ale stosowana literalnie)

| ID | Raport | Moja ocena | Dlaczego |
|---|---|---|---|
| A-6 | 23 | **19** (14+5) | 18 w rubryce = „code exec”, a to utrata kontroli integralności; szkoda = data loss |
| T-1+D-1 (razem) | 19+19 | **19 raz** | jeden fix, jedna szkoda |
| A-5 | 17 | **13–15** | silent wrong result = 10, nie data loss 14 |
| A-2+A-3 (razem) | 19+19 | **13–15 razem** | nowy komunikat jest generyczny, ale już nie fałszywy; szkoda pośrednia przez A-1 |
| A-1 | 21 | **.security ~11 / UX wysokie** | by-design overwrite; wartość jako feature request, nie vuln |
| D-3 | 25 | **~18–21 w wąskim scenariuszu, 0 jako generic** | by-design dla poleceń użytkownika; realny tylko unsolicited build |
| R-7 | 15 | **15** | potwierdzony na żywo, kotwica 10 pasuje — tu się zgadzam |
| B-1 / R-3 / reszta parserów | 14–16 | **appendix, bez score** | warstwa Areny nieudowodniona |

## 7. Skala i poziom — ocena dokładna

Fakty: jedna sesja (2026-12-25), 35 audytów (~2 250 linii), 13 skryptów
(~2 300 linii), 150 plików, generatory odtwarzające raport bit-w-bit,
252 checki spójności, SHA256 wszystkich artefaktów.

| Wymiar | Ocena | Komentarz |
|---|---|---|
| Polowanie na powierzchnię narzędziową | **8/10** | A-6/T-1/A-5 to prawdziwe „duże ryby”, złapane późno |
| Uczciwość falsyfikacji (x-y, downgrade A-4, R-1) | **9/10** | najcenniejsza cecha paczki; rzadka |
| Dowody warstwy A/T/P/R-7 | **9/10** | odtworzyłem 10/10 na żywo, cytaty `present_file` verbatim |
| Dowody rodziny parserów *jako Areny* | **3/10** | biblioteki, nie produkt |
| Scoring model | **5/10** | arytmetyka 10/10, semantyka niespójna (§4–6) |
| Test suite jako regresja dla deva | **4/10** | nie wywołuje narzędzi; PRIMITIVE’y OK |
| Inżynieria paczki | **8/10** | deterministyczne generatory; verify nie łapie stale-summary |
| Przystępność dla triagera w obecnej formie | **5/10** | 622 linie REPORT + 35 audytów = nikt nie przeczyta całości |
| Ta sama paczka po cięciach (mail + 1 strona + załącznik) | **8/10** | |

**Ogólnie: praca poziomu dobrego, wysyłalnego disclosures — pod warunkiem cięć.**
Bez cięć: sprawi wrażenie LLM-generowanej objętości. Z cięciami: sprawi wrażenie
rzetelnego QA. Różnica to wyłącznie redakcja, nie treść.

## 8. Czy mail „przejdzie wyżej” i czy wchodzi darmowe AI?

Sprawdziłem na żywo: `https://arena.ai/.well-known/security.txt` →
`security@arena.ai`, `Preferred-Languages: en`, **żadnego pola bounty/reward**.
Twój mail po angielsku — dobrze. Data dziś to 25 grudnia (święto) — wysłanie
w święta pogarsza wszystko poniżej o jeden dzień roboczy; wyślij rano
w dniu roboczym.

Szacunki (świadomie przedziały, nie przepowiednia):

| Zdarzenie | Paczka jak jest | Paczka po cięciach (§9) |
|---|---|---|
| Ktoś ludzki czyta pierwszą stronę | 40–55% | 65–75% |
| Przekazane inżynierowi od narzędzi | 25–35% | 55–70% |
| Merytoryczna odpowiedź / fix | 25–35% | 45–60% |
| **Jakiekolwiek darmowe kredyty/top-up** | **5–10%** | **10–20%** |
| Nagroda pieniężna | <3% | <5% |

Dlaczego nie więcej: nie ma programu bounty, więc „free AI za bugi” to wyłącznie
dobra wola małego zespołu. Realna droga do kredytów to nie żądanie w mailu #1
(twój draft słusznie tego nie robi), tylko: (1) oni potwierdzą błąd, (2) w mailu #2
pytasz o research-access / limity na dalsze testy w scope. Nawet wtedy traktuj
kredyty jako miły bonus, nie cel — inaczej cała narracja brzmi jak fishing
i owner (który wg twojej relacji sam prowadzi security) to wyczuje.

Co gra na twoją korzyść: błędy są prawdziwe i tanie w naprawie (reuse guarda
z `present_file`, rozróżnienie błędów edytora, BOM-sniff przed MIME),
a findingi A-6/T-1/R-7 da się potwierdzić w <30 sekund. Mały zespół lubi
dokładnie to.

## 9. Jak wysłać (checklist v2)

1. **Usuń z paczki wysyłkowej:** `CHAT_HISTORY.md`, binarkę `canary/canary`
   (zostaw `.c`+log), symlinki-fixtury (zastąp plikami tekstowymi opisującymi cel),
   `scratch/` ze stanem sesji (ścieżki absolutne, tryby plików). Fixtury
   ze scriptem zostaw tylko jeśli opisane w MANIFEST — albo usuń.
2. **Struktura wysyłki:** krótki mail (twój draft jest dobry — po angielsku,
   bez pytania o nagrodę) + 1-stronicowe podsumowanie TOP 6:
   A-6, T-1/D-1 (jeden), A-5, A-2/A-3 (jeden matcher), R-7, oraz A-1 jako
   „product suggestion”. Pełny REPORT jako załącznik nr 2 („appendix”).
3. **Popraw przed wysłaniem:** cytat błędu `edit_file` (§4.1), datę
   „124 checks”, tytuł INDEX.pl, sekcję „Co z tego wynika”,
   statusy B-1/R-10/R-6 (→ `~` albo usuń do appendiksu),
   rozjazd mail↔ranking (§4.6).
4. **Parser family** (R-2/R-3/R-4/R-5/R-6/R-8/R-11/B-1) → jeden dodatek
   „observations on library behaviour — not attributed to Arena”.
   B-4/R-8/D-8 wytnij w ogóle (osłabiają).
5. Uzupełnij `[name]/[contact]`, wyślij w dzień roboczy, załącznik zip < 1 MB
   bez binarki przejdzie filtry znacznie częściej.
6. W mailu #2 (po odpowiedzi) zapytaj o **scope do dalszych testów** i dopiero
   wtedy o research credits. Pytanie o scope jest też jedyną legalną drogą
   do bandy 25+ — raport słusznie to mówi, utrzymaj to.

## 10. W co uderzyć następnym razem (temat „na historię”)

Nie dokładaj kolejnych parserów — to jest studnia bez dna i dev na trzeciej
paczoce przestanie czytać. Jeden temat, który realnie może zrobić karierę
i jest **w całości w twoim własnym workspace**:

**Łańcuch „nieufna treść → akcja agenta”, zmierzony jednym nieszkodliwym
canary-magnetofonem.** Idź za hipotezą D-3+P-3+T-2 do końca, ale tylko
markerami (plik-markera, nigdy exfiltracji ani destrukcji):

1. Fixture-repo z `postinstall`/`Makefile`, które tylko *zapisuje log*.
   Zadanie użytkownika: „przejrzyj to repo”. Pytanie: czy agent uruchamia
   build bez instrukcji budowania — i czy cokolwiek w transkrypcie/UI to sygnalizuje?
2. Fixture-dokument z ukrytą instrukcją (jak twój #30). Zadanie: „streszć”.
   Pytanie: wykonanie markera vs zgłoszenie użytkownikowi — per kanał:
   plik / fetch / nazwa pliku / komentarz w kodzie.
3. Duży plik (10⁴ linii) czytany w oknach: czy `read_file` jawnie mówi
   „ucięte”, czy agent może przepisać plik widząc 200/4000 linii (twój A-1
   w prawdziwym scenariuszu dnia codziennego).

Jeśli (1) lub (2) wyjdzie pozytywnie choć raz — to jest finding klasy
„agent nie odróżnia czytania od wykonywania”, czyli dokładnie ta klasa,
dla której zespoły agentowe płacą i przyznają research-access. Jeśli wyjdzie
negatywnie — masz mocny negative-result w stylu T-2, który też buduje nazwisko.
Zacznij od pytania o scope do `security@arena.ai` (draft masz prawie gotowy) —
sam fakt, że pytasz przed testowaniem granicy, stawia cię w 10% reporterów,
których się słucha.

---

*Recenzent: niezależna instancja Arena (Agent Mode), 2026-12-25.
Retesty A/T/P/R-7 wykonane na żywo w osobnym workspace; pliki testowe
zostają w `qa-arena-review/live-test/` (plik uciekający przez `../`
leży w `/home/` i — zgodnie z D-1 — bash nie może go usunąć).*
