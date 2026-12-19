# Changelog

Versionsregel: MAJOR.FEATURE.FIX (neue Funktion = mittlere Zahl, Fehlerbehebung = letzte Zahl).

## Bekannte Einschränkungen

- Unschärfe (blur) wirkt auf aktuellem KDE Plasma (Wayland) nicht: KWin bietet nur noch
  ext-background-effect-v1 an, iced/winit kennen nur das ältere org_kde_kwin_blur.
  Wird nachgerüstet, sobald die Bibliotheken es unterstützen.

## 0.10.2

- GitHub Models entfernt: der Dienst wurde am 30.07.2026 eingestellt (antwortete nur noch „OK“).
  Ist noch ai_provider = "github" eingestellt, erscheint ein klarer Hinweis.
- Standard-Anbieter ist jetzt Ollama (lokal, kostenlos, kein Schlüssel)
- README: Einrichtung von Ollama mit AMD-Grafikkarte per Podman

## 0.10.1

- GitHub Models: Antwort war „nicht lesbar“, weil GitHub beim Accept-Header
  application/vnd.github+json nur den nackten Text schickt. Jetzt application/json,
  reine Textantworten werden zusätzlich verstanden.
- Unlesbare Antworten zeigen Status, Typ und Anfang der Antwort

## 0.10.0

- KI-Hilfe mit GitHub Models (Standard), OpenAI, Claude und Ollama (lokal oder im Netz)
  - Strg+Shift+A: Markierung erklären bzw. markierten oder letzten Befehl erklären/zusammenfassen,
    nochmal drücken schließt die Leiste
  - Fehlgeschlagene Befehle zeigen „✗ … · erklären“, ein Klick erklärt den Fehler
  - „# Beschreibung“ + Strg+Enter: Befehlsvorschlag, Enter übernimmt ihn in die Eingabezeile
    (wird nie ausgeführt). Ohne „#“ ist Strg+Enter ein normales Enter.
  - Antworten in einer Leiste unten (Kopieren, Esc schließt, Esc geht dabei nicht an die Shell)
- Datenschutz: nur Ausgewähltes wird gesendet, höchstens ai_max_lines Zeilen; Passwörter, Tokens,
  private Schlüssel, Zugangsdaten in URLs usw. werden vorher durch [GEHEIM] ersetzt;
  ai_blocked_groups sperrt SSH-Gruppen; Vorschau beim ersten Senden pro Anbieter (ai_preview)
- API-Schlüssel in KWallet / Secret Service (Eingabe in der Leiste oder über die Palette,
  „KI: API-Schlüssel löschen“), alternativ GITHUB_TOKEN / OPENAI_API_KEY / ANTHROPIC_API_KEY.
  Abgelehnter Schlüssel: Damast fragt neu.
- Unbekanntes Modell bei GitHub Models: Fehlermeldung nennt verfügbare Modelle
- Neue Einstellungen ai_provider, ai_model, ai_url, ai_blocked_groups, ai_preview, ai_max_lines
  (werden in bestehende config.toml eingetragen)

## 0.9.2

- Hooks: neue Bedingung `except` (Ausnahmen), z. B. damit „Befehl fertig“ nicht beim Beenden von
  ssh, htop, nano, less usw. auslöst
- Tabfarbe aus einem Hook gilt jetzt auch für Rahmen und „SSH · Host“-Schild (vorher nur der Strich am Tab)
- README: Status und Roadmap aktualisiert

## 0.9.1

- Icon „aus der Schmiede“: Damast-Stahl mit glühendem >_ (SVG und PNG 16–512 in assets/icon)
- `damast install` richtet Programm (~/.local/bin), Icon und Startmenü-Eintrag ein,
  `damast uninstall` entfernt sie wieder. Startmenü-Eintrag mit Aktion „Drop-down ein-/ausblenden“.
- Fenster-Icon gesetzt, Drop-down-Starter und Autostart nutzen das Damast-Icon

## 0.9.0

- Hooks in ~/.config/damast/hooks.toml („wenn X, dann Y“), Änderungen wirken sofort, Fehler mit Hinweis
  unter den Tabs. Beim ersten Start mit kommentierten, ausgeschalteten Beispielen.
- Auslöser: SSH-Verbindung (Host, Gruppe), Befehl fertig (Befehl, Exit-Code, Mindestdauer),
  Text in der Ausgabe (nur echte Ausgabe, nicht Prompt und Eingabe), Ordnerwechsel, vor dem Ausführen
- Aktionen: Befehl ausführen (mit DAMAST_*-Variablen), Text tippen (bei SSH erst nach dem Login,
  nie in eine Passwortabfrage), Desktop-Meldung, Push, Zeilen hervorheben, Tab einfärben, Rückfrage
- Push-Dienste: Pushover, Gotify, ntfy, Webhook (JSON passt für Discord, Home Assistant u. a.).
  Tokens direkt, aus einer Datei oder einer Umgebungsvariablen; hooks.toml wird auf chmod 600 gesetzt.
- Rückfrage vor gefährlichen Befehlen: J führt aus, N/Enter/Esc bricht ab (Enter absichtlich „nein“)
- Palette: „Hooks bearbeiten“

## 0.8.0

- Bilder im Terminal: Kitty-Grafikprotokoll (direkt, Datei, temporäre Datei; PNG und Rohdaten,
  zlib-komprimiert, in Teilen), Sixel und iTerm2-Inline-Bilder (auch in Teilen). Funktioniert mit
  chafa, timg, img2sixel, yazi, fastfetch usw., auch über SSH.
- Bilder sitzen im Text, scrollen mit und verschwinden mit clear. Animierte GIFs laufen.
- Damast antwortet auf Kitty-Abfragen und meldet in den Geräteattributen Sixel, damit Programme
  die Bildunterstützung erkennen
- `damast show BILD` zeigt PNG, JPEG, GIF, WebP und BMP an (--width/--height in Zellen, px oder %).
  In jeder Damast-Shell verfügbar, auch wenn Damast nicht im PATH liegt.
- Speichergrenze für Bilder pro Bereich: image_memory_mb (Standard 256), älteste Bilder fallen zuerst heraus
- Große Sequenzen werden stückweise eingesammelt, normale Textausgabe bleibt so schnell wie vorher

## 0.7.2

- Drop-down war nach dem Wieder-Einblenden leer (keine Schrift): iced baute beim Schließen des letzten
  Fensters seinen Grafikteil ab und neu auf, unter Wayland/Vulkan ohne Schrift. Damast behält ihn jetzt
  (angepasste Kopie von iced_winit unter patches/).
- Drop-down auf dem Hauptbildschirm: Größe und Position kommen von KDE (kscreen-doctor), weil ein
  Fenster unter Wayland seinen Bildschirm nicht erfährt. Vorher wurde mit 1920 × 1080 an Position 0,0
  gerechnet – bei mehreren Bildschirmen landete das Drop-down zu klein in einer Ecke.

## 0.7.1

- Drop-down: `--toggle` blendet ein offenes Drop-down immer aus. Vorher wollte Damast es nach vorn holen,
  wenn es nicht den Fokus hatte; das verweigert KWin unter Wayland, das Drop-down blieb dann stehen.
- DAMAST_DEBUG=1 schreibt Fensterereignisse, Bildschirmgröße, Zellgröße und Terminalgröße mit
  (zur Fehlersuche, z. B. bei mehreren Bildschirmen)

## 0.7.0

- Drop-down-Modus: `damast --dropdown` startet eine eigene Instanz mit eigenen Tabs und eigener Sitzung,
  `damast --toggle` blendet sie ein und aus (und startet sie bei Bedarf). Ausgeblendet laufen die
  Shells weiter. Ein zweites `--dropdown` startet keine zweite Instanz.
- Größe über dropdown_height / dropdown_width (Anteil am Bildschirm), optional ausblenden beim
  Wegklicken (dropdown_hide_on_blur)
- Palette: „Drop-down in KDE einrichten“ legt Starter und KWin-Regel an (oben, ohne Rahmen, immer oben,
  nicht in Taskleiste/Alt+Tab; kwinrulesrc wird vorher gesichert) und öffnet die Kurzbefehle.
  „Drop-down beim Anmelden starten“ schaltet den Autostart um. In einer Distrobox wird über
  distrobox-enter gestartet.
- Palette im normalen Fenster: „Drop-down öffnen“, im Drop-down: „Drop-down beenden“
- Palette, Theme-Auswahl und SSH-Fenster passen sich an kleine Fenster an (Liste bzw. Formular scrollt)
- Hinweisleiste unter den Tabs (z. B. nach der Einrichtung), Klick schließt sie
- `damast --help`

## 0.6.0

- Befehlspalette (Strg+Shift+P): alle Aktionen mit Tastenkürzel, Themes (über „Theme wählen“),
  Prompt-Stile, Tabs und SSH-Hosts in einer Liste mit unscharfer Suche („nt“ findet „Neuer Tab“).
  Die Theme-Auswahl hat kein eigenes Kürzel mehr.
- Suche (Strg+Shift+F) im ganzen Verlauf des aktiven Bereichs: alle Treffer markiert, Zähler,
  Enter nach oben, Shift+Enter nach unten, Schalter für Groß-/Kleinschreibung, reguläre Ausdrücke
  und „nur markierter Befehl“. Markierter Text wird zum Suchtext, Text und Schalter bleiben erhalten.
- Hinweise an Tabs im Hintergrund: Punkt bei neuer Ausgabe, ✓/✗ wenn ein Befehl fertig ist,
  oranger Punkt bei Glocke oder Meldung eines Programms (OSC 9 / OSC 777).
  Desktop-Meldung, wenn Damast nicht im Vordergrund oder der Tab verdeckt ist (höchstens alle 3 s je Bereich),
  dazu blinkt der Eintrag in der Taskleiste.
- Sitzung wiederherstellen (restore_session, Standard an): Tabs, Aufteilung, Ordner, Tab-Namen, Sync
  und SSH-Verbindungen kommen beim nächsten Start zurück. Von Hand getipptes ssh wird in einer Shell
  neu aufgerufen. Der Bildschirminhalt wird nicht gespeichert.
- Strg+Shift+↑/↓ markiert jetzt immer den vorherigen/nächsten Befehl, auch wenn alles auf einen
  Bildschirm passt (vorher passierte dann nichts), und scrollt nur, wenn nötig
- Ältere Config-Dateien bekommen fehlende Abschnitte automatisch angehängt

## 0.5.2

- Durchsichtigkeit in feinen Stufen: Auf vielen Systemen wählte iced ein Bildformat mit nur 2 Bit Alpha
  (4 Stufen). Ab opacity ≈ 0.84 war das Fenster dadurch komplett deckend, darunter sprang es.
  Damast bevorzugt jetzt ein Format mit 8 Bit Alpha (angepasste Kopie von iced_wgpu unter patches/).
- opacity geht jetzt bis 0.0 (vorher stillschweigend mindestens 0.2)
- DAMAST_DEBUG=1 zeigt beim Start die angebotenen und das gewählte Bildformat

## 0.5.1

- Mauszeiger im SSH-Fenster und in der Theme-Auswahl: normaler Pfeil statt Text-Cursor
  (der Text-Cursor des Terminals darunter schlug durch). Hand über Einträgen, Sternen und Farbpunkten,
  Text-Cursor nur noch im Suchfeld und in Eingabefeldern.
- Einträge unter der Maus werden dezent hervorgehoben (die Auswahl bleibt, wo sie ist;
  in der Theme-Auswahl wechselt das Theme also nicht schon beim Drüberfahren)

## 0.5.0

- SSH-Fenster (Strg+Shift+H): alle Hosts aus ~/.ssh/config (mit Include, Muster wie web-* werden ausgelassen),
  Suche, Gruppen, Favoriten, Farbe je Host, „zuletzt verbunden“
- Verbinden mit Enter in neuem Tab, Strg+Enter daneben; schlägt die Verbindung fehl,
  bleibt die Meldung stehen, bis Enter gedrückt wird
- Hosts anlegen, bearbeiten, löschen (Strg+N / Strg+E): landen in ~/.ssh/config.d/damast.conf,
  die per Include in ~/.ssh/config eingebunden wird (vorher Sicherung config.damast-backup).
  Hosts aus der eigenen config sind schreibgeschützt, Gruppe/Farbe/Favorit gehen trotzdem.
- Schlüssel wählbar aus ~/.ssh; gespeichert wird nur der Pfad (IdentityFile), nie Passwörter
  oder Schlüsselinhalte. PuTTY-Schlüssel (.ppk) werden mit Hinweis auf puttygen angezeigt.
- SSH-Sitzungen sind erkennbar, auch wenn ssh von Hand getippt wird: Tab heißt wie der Host,
  SSH-Plakette und Farblinie im Tab, Rahmen in der Host-Farbe, kleines Schild „SSH · host“
- Tab/Shift+Tab springt im Formular von Feld zu Feld

## 0.4.2

- Nummernblock: Ziffern kommen wieder an (vorher wurde die Taste ohne NumLock-Zustand
  ausgewertet, aus 8 wurde z. B. Pfeil hoch; nur die 5 funktionierte)

## 0.4.1

- Mehrzeilige Prompts (z. B. twoline): Highlighting und Vorschläge funktionieren jetzt.
  Die letzte Prompt-Zeile bekommt eine eigene Markierung, weil die Shell beim Tippen nur sie neu zeichnet.
- Alt+Pfeil rechts übernimmt das nächste Wort des Vorschlags (vorher wechselte es immer den Bereich).
  Ohne Vorschlag wechselt Alt+Pfeil rechts wie gewohnt in den rechten Bereich.
- Strg+Pfeil rechts übernimmt ebenfalls das nächste Wort, wenn ein Vorschlag angezeigt wird

## 0.4.0

- Shell-Integration für bash, zsh und fish: wird beim Start automatisch geladen,
  die eigene .bashrc/.zshrc/config.fish bleibt unverändert (abschaltbar mit shell_integration)
- Befehlsblöcke: Streifen links grün/rot je nach Erfolg, Plakette mit Exit-Code und Dauer,
  dünne Linie zwischen Befehlen
- Strg+Shift+↑/↓ springt zum vorherigen/nächsten Befehl und markiert ihn
- Klick in den linken Rand markiert einen Block; Strg+Shift+C kopiert dann die Ausgabe,
  Strg+Shift+Alt+C den Befehl
- Highlighting beim Tippen: Befehl grün (vorhanden) oder rot (unbekannt), Optionen, Texte,
  Variablen, Operatoren, Kommentare; vorhandene Pfade unterstrichen. Kennt Aliase und Funktionen.
- Vorschläge aus dem Verlauf (grau hinter dem Cursor): Pfeil rechts oder Ende übernimmt alles,
  Alt+Pfeil rechts das nächste Wort. Quellen: bash-/zsh-/fish-Verlauf plus eigener Verlauf mit
  Ordner (Befehle aus dem aktuellen Ordner haben Vorrang)
- Fünf Prompt-Stile für bash und zsh: damast (Powerline), minimal, arrow, classic, twoline;
  mit Git-Zweig und Exit-Code, Wechsel ohne Neustart über "prompt" in der Config
- Powerline-Pfeile und -Halbkreise werden selbst gezeichnet und füllen die volle Zeilenhöhe
- Benachrichtigung, wenn ein langer Befehl fertig ist und Damast nicht im Vordergrund ist
- Ältere config.toml wird automatisch um die neuen Einstellungen ergänzt
- fish behält eigene Vorschläge und eigenes Highlighting, Damast ergänzt die Blöcke

## 0.3.3

- Terminalbereich ist jetzt wirklich so durchsichtig wie in der Config eingestellt
  (unter dem Terminal lag noch eine zweite Farbschicht, die Korrektur aus 0.3.1 hatte sie nicht erreicht)

## 0.3.2

- Tab-Leiste bei Transparenz deckender, damast --version

## 0.3.1

- Transparenz gleichmäßig: Tab-Leiste und Terminal sind gleich durchsichtig (vorher lagen hinter dem
  Terminal zwei Farbschichten übereinander, die Tab-Leiste wirkte dadurch durchsichtiger)

## 0.3.0

- Config-Datei ~/.config/damast/config.toml, wird beim ersten Start mit Kommentaren angelegt
- Änderungen an der Config gelten sofort beim Speichern, ohne Neustart (außer Unschärfe)
- Einstellbar: Theme, Schrift, Schriftgröße, Zeilenhöhe, Innenabstand, Verlauf, Cursor-Form,
  Cursor-Blinken, Shell, Deckkraft (Transparenz), Unschärfe hinter dem Fenster (KDE)
- Fehler in der Config werden als kurze Zeile mit Zeilennummer angezeigt, alte Werte bleiben aktiv
- 29 eingebaute Themes, darunter Matrix, Cyberpunk, Neon, Pikachu, Gold, Silber, Bronze,
  Catppuccin, Dracula, Nord, Gruvbox, Tokyo Night, Rosé Pine, Solarized und helle Varianten
- Eigene Themes als Datei in ~/.config/damast/themes/ (Beispiel liegt bei)
- Theme-Wähler (Strg+Shift+P): Live-Vorschau beim Durchgehen, Suche, Favoriten per Stern oben,
  Enter übernimmt und speichert, Esc stellt das vorherige Theme wieder her
- Tab-Leiste, Rahmen und Trennlinien passen sich jedem Theme an
- Strg+Shift+0 setzt die Schriftgröße auf den Wert aus der Config zurück

## 0.2.0

- Tabs: Leiste oben mit Akzentlinie am aktiven Tab, + für neuen Tab, × und Mittelklick zum Schließen
- Tabs umbenennen per Doppelklick (leerer Name = wieder automatischer Titel), mit der Maus verschieben
- Splits nebeneinander (Strg+Shift+D) und untereinander (Strg+Shift+E), beliebig verschachtelt
- Trennlinie (4 px) mit der Maus verschiebbar, leuchtet beim Darüberfahren
- Aktiver Bereich klar erkennbar: Akzent-Rahmen, andere Bereiche abgedunkelt mit umrandetem Cursor
- Sync (Strg+Shift+S): Eingaben gehen an alle Bereiche im Tab, orange Rahmen und SYNC-Plakette am Tab
- Neue Tabs und Bereiche starten im Ordner des aktiven Bereichs
- Tastenkürzel: Strg+Shift+T/W, Strg+Bild hoch/runter, Alt+1-9, Alt+Pfeiltasten
- Beendet sich eine Shell, schließt sich nur ihr Bereich; letzter Bereich schließt den Tab
- Fenstertitel zeigt den aktiven Tab

## 0.1.0

- Erstes Terminal-Fenster: startet die Standard-Shell, GPU-gezeichnet (Wayland und X11)
- Farben: 16, 256 und Truecolor; fett, kursiv, unterstrichen, durchgestrichen, gedimmt, invers
- Eingebaute Schrift JetBrains Mono mit Ligaturen; breite Zeichen und Emoji
- Blockzeichen (Balken, Schatten, Quadranten) werden lückenlos selbst gezeichnet
- Verlauf mit 10.000 Zeilen, Mausrad, Shift+Bild hoch/runter, dezente Scroll-Anzeige
- Markieren mit der Maus (Doppelklick = Wort, Dreifachklick = Zeile), Mittelklick fügt ein
- Kopieren/Einfügen mit Strg+Shift+C/V, Bracketed Paste
- Maus-Unterstützung für Programme wie vim, htop, btop
- Zoom mit Strg+Shift+Plus/Minus/0 und Strg+Mausrad
- Fenstertitel vom Programm, bereinigt von Bildzeichen
- Fenster schließt sich, wenn die Shell beendet wird
