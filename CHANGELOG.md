# Changelog

Versionsregel: MAJOR.FEATURE.FIX (neue Funktion = mittlere Zahl, Fehlerbehebung = letzte Zahl).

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
