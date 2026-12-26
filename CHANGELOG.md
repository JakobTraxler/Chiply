# Versionen

Der Abschnitt zur aktuellen Version erscheint auf GitHub und in Chiply unter „Was ist neu?“.

## 0.12.0 (26.12.2026)

- **G-Code automatisch (Fräsen und Drehen):** neuer Knopf oben in beiden Bereichen. STEP laden (beim Fräsen auch STL), Rohteil angeben, fertig: Chiply legt alle Schritte selbst an, nimmt die Tiefen aus dem 3D-Teil und die Werkzeuge aus deiner Liste. Beim Fräsen wird das Teil mit möglichst wenig Verschnitt ins Rohteil gelegt, beim Drehen werden Aufspannungen und Trennlinie gesucht. Danach wird das Programm simuliert und mit dem Teil verglichen, ein Bericht sagt, was nicht geht. Alle Schritte sind normal änderbar. Ein schon eingezeichnetes Rohteil ist vorausgefüllt.
- **Rechtsklick-Menü in der Zeichnung:** ausschneiden, kopieren, einfügen, drehen, spiegeln, skalieren, gruppieren, als DXF speichern, auf dem Rohteil ausrichten, Rohteil auffüllen. Strg+C, Strg+X und Strg+V gehen auch mit Konturen samt Bearbeitung.
- **Gruppen:** mehrere Konturen zusammenfassen, gemeinsam verschieben, drehen und skalieren, wieder auflösen.
- **Rohteil auffüllen und ausrichten:** so viele Teile wie möglich auf der Platte, auf Wunsch gedreht, mit einstellbarem Abstand.
- **Rohteil in eigener Farbe** mit Schraffur, damit man es nicht mit einer Kontur verwechselt.
- **Einstellungen › Bedienung:** Welche Maustaste in 3D dreht und verschiebt, Richtungen, Tempo und Zoom zur Maus, mit Vorlagen (Onshape, Fusion 360, SolidWorks) und Würfel zum Ausprobieren. Das Verschieben in 3D folgt jetzt genau der Maus.
- **Eintauchen „mit der Kontur“:** Der Fräser senkt sich beim Umfahren laufend ab und bleibt zwischen den Tiefen nicht mehr stehen.

## 0.11.0 (26.12.2026)

- **Neue Taschen-Strategie „Adaptiv Speed“:** wie Adaptiv, aber ohne Rückweg. Am Ende jedes Bogens fährt der Fräser direkt seitlich ins Material und fräst in Gegenrichtung weiter, also abwechselnd im Gleichlauf und Gegenlauf. In eckigen Taschen bleiben fast nur noch die Wege von Ecke zu Ecke übrig. Das kurze Stück ins Material fährt er mit halbem Vorschub.
- „Adaptiv“ heißt in der Auswahl jetzt „Adaptiv (Schälen)“, wie in Estlcam.

## 0.10.0 (26.12.2026)

- **Schnellere Taschen:** Im schon geräumten Bereich fährt der Fräser im Eilgang knapp über dem Grund statt abzuheben. Um Ecken und Inseln herum bleibt er knapp über dem Material, solange er dabei in der Tasche bleibt. Über Inseln und außerhalb der Tasche fährt er weiterhin auf Sicherheitshöhe, weil dort Spannmittel sitzen können.
- **„Zeilen einseitig“** arbeitet Bereich für Bereich statt quer über das ganze Teil und braucht bei verwinkelten Taschen weniger als die halbe Zeit.
- **„Adaptiv“** fährt Rückwege schneller und in engen Kanälen hin und her. Sind Wirbelfräsen oder Konturparallel dort deutlich schneller, kommt ein Hinweis.
- **Kreistaschen** bis knapp zum doppelten Fräser-Ø werden in einer durchgehenden Helix gefräst.
- **V-Carve und Gravuren in der Simulation:** feineres Raster, klare Kanten und Licht auf den Schrägen, in 2D und 3D.
- **Simulation läuft bei hohem Tempo flüssig mit:** Das abgetragene Material verschwindet nicht mehr ruckweise.
- **Heller Modus:** Simulation, 3D-Ansicht und das Fenster für 3D-Teile sind jetzt ebenfalls hell.
- **3D drehen:** Das Teil folgt der Maus, auch waagrecht.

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
