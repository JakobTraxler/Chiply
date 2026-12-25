# Versionen

Der Abschnitt zur aktuellen Version erscheint auf GitHub und in Chiply unter „Was ist neu?“.

## 0.9.0 (25.12.2026)

- **3D-Teile laden:** STEP- und STL-Dateien direkt im Fräsen öffnen. Teil in 3D drehen, die ebene Fläche anklicken, die oben liegen soll, und Chiply macht daraus die Zeichnung. Auf Wunsch kommen Taschen und Absätze darunter mit. Die Zeichnung lässt sich auch als DXF speichern.
- **Große Programme viel schneller:** Zeichnung, 3D-Ansicht und Simulation bleiben auch bei hunderttausenden Bewegungen flüssig und brauchen weniger Arbeitsspeicher. In der Simulation zurückspringen rechnet nicht mehr alles neu.
- **Versionsverlauf** in den Einstellungen im neuen Reiter „Updates“, zum Auf- und Zuklappen, mit Suche nach neuen Versionen.

## 0.8.1 (25.12.2026)

- **Wichtig – fehlende Fräsbahnen:** Bei manchen Abständen ging in Taschen und Konturen eine ganze Bahn verloren und es blieb Material stehen. Behoben, beim Drehen vorsorglich ebenfalls.
- Sehr feine Konturen (tausende Punkte) werden vollständig gerechnet.
- Wirbelfräsen nimmt auch einzelne stehen gebliebene Spitzen mit.

## 0.8.0 (25.12.2026)

- **Installer:** Chiply wird jetzt mit `Chiply-Setup.exe` installiert, mit Symbol im Startmenü und auf Wunsch am Desktop. Administratorrechte sind nicht nötig.
- **Updates mit einem Klick:** „Jetzt aktualisieren“ lädt, prüft, installiert und startet Chiply neu. Offene Projekte sind danach wieder offen.
- „Was ist neu?“ zeigt die Änderungen vor dem Update. Eine Version lässt sich auch überspringen.
- **Drehen und Fräsen sehen gleich aus:** gleiche Farben je Bearbeitung, gleiche Simulation mit farbigen Arbeitsschritten, Anzeige und farbigem G-Code.
- **Volle Fräserbreite:** Die Zeichnung zeigt die ganze Fläche, die der Fräser abträgt. Was in den Ecken einer Tasche stehen bleibt, ist rot.
- **Rohteil einzeichnen:** Rechteck oder Kreis über die Zeichnung ziehen, sehen ob das Teil hineinpasst, Nullpunkt aufs Rohteil setzen. Die Simulation benutzt dieses Rohteil.
- **Neue 3D-Ansicht:** klare Farbflächen mit sauberen Kanten statt Licht und Glanz. Drehmeißel mit Platte, Spannfinger und Schraube, Bohrer und Fräser mit Spannuten. Bahnen hinter dem Werkstück sind verdeckt.
- **Alle Symbole neu gezeichnet**, in einem einheitlichen Stil.
- **Behoben:** Zick-Zack-Räumen konnte in seltenen Fällen eine Insel anschneiden. Kaputte DXF-Dateien mit ungültigen Zahlen werden abgefangen.
- Belastungstests im Ordner `Testdateien/Belastung`.
- **Gewinde drehen:** Eine andere Steigung macht das Gewinde nicht mehr tiefer. Die Normtiefe gibt es auf Knopfdruck.
- Statt Build-Nummern gibt es überall normale Versionsnummern. Quelle und Token sind aus den Einstellungen verschwunden.

## 0.7.0 (24.12.2026)

- **Fräsen im Ablauf wie Estlcam:** Werkzeug, Funktion, Tiefe, dann eine oder viele Konturen.
- Inseln bleiben nur stehen, wenn du sie auswählst.
- Starttiefe je Bearbeitung, „Einzeln aufteilen“.

## 0.6.0 (24.12.2026)

- Text, V-Carving, SVG, Anordnen, Vorlagen, Anfahrweg.

## 0.5.0 (24.12.2026)

- Fräsen im Aufbau vom Drehen, bessere Fräs- und Drehwege, neue Strategien, Laufweg optimieren.
