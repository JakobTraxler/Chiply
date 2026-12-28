<p align="center"><img src="assets/chiply_icon.png" width="110" alt="Chiply"></p>
<h1 align="center">Chiply</h1>
<p align="center">Einfaches CAM-Programm für CNC-Drehmaschinen, CNC-Fräsen und Laser<br>
<b><a href="https://github.com/JakobTraxler/Chiply/releases/latest/download/Chiply-Setup.exe">⬇ Chiply für Windows herunterladen</a></b></p>

![Drehen: Schruppen außen](docs/bilder/drehen.png)

Teil laden, Bearbeitungen anklicken, Programm speichern. Chiply erzeugt aus STEP, STL, DXF, SVG oder einer eigenen Skizze fertigen G-Code, fürs Drehen (grblHAL), fürs Fräsen (grblHAL oder Estlcam als Steuerung) und fürs Lasern (GRBL). Die Oberfläche ist auf Deutsch.

## Drehen

- **STEP laden:** Drehachse und Halbprofil werden erkannt. Auch DXF oder eine eigene bemaßte Skizze.
- **Bearbeitungen:** Plandrehen, Schruppen und Schlichten außen/innen, Einstechen, Abstechen, Bohren, Gewinde außen/innen, Freistiche nach DIN 76.
- **Schruppen** längs, plan oder konturparallel. Wo schon frei ist, wird nicht noch einmal gefahren.
- **Schruppen mit dem Stechmeißel:** überlappend, mit Stegen oder als Stechdrehen, danach werden die Stufen abgefahren.
- **Zustellung und Durchgänge** rechnen sich gegenseitig um.
- **G-Code automatisch:** aus STEP und Rohteil entstehen alle Schritte für eine oder zwei Aufspannungen, danach normal änderbar.
- **Zwei Aufspannungen**, Dreibackenfutter in der Zeichnung, Ausspannung per Ziehen.
- **Werkzeuge maßstäblich** nach ISO-Bezeichnung (z. B. CNMG 120408) mit Schnittwerten je Werkstoff.
- Was ein Meißel nicht erreicht, wird rot markiert.

| Stechschruppen, heller Modus | Gewinde mit bemaßter Skizze |
|---|---|
| ![Schruppen mit dem Stechmeißel](docs/bilder/stechschruppen_hell.png) | ![Gewinde](docs/bilder/gewinde.png) |
| **Simulation mit Materialabtrag** | **Werkzeugliste** |
| ![Simulation](docs/bilder/simulation.png) | ![Werkzeuge](docs/bilder/werkzeuge.png) |

![Drehen in 3D](docs/bilder/drehen_3d.png)

## Fräsen

![Fräsen: Tasche mit Inseln](docs/bilder/fraesen.png)

- **Gleicher Aufbau wie beim Drehen:** oben die Funktionen, links der Baum mit den Bearbeitungen, rechts Werkzeuge und Einstellungen.
- **Ablauf wie in Estlcam:** Werkzeug, Funktion, Tiefe, dann eine oder viele Konturen anklicken oder aufziehen. Die Werte gelten für alle, auf Wunsch einzeln aufteilen.
- **Taschen** konturparallel, als Spirale, adaptiv (Schälen, gleichbleibender Eingriff), als „Adaptiv Speed“ hin und her fast ohne Leerwege, im Zickzack, einseitig oder mit Wirbelfräsen. Inseln bleiben stehen, wenn man sie auswählt, Restecken räumt ein kleinerer Fräser.
- **Volle Fräserbreite in der Zeichnung:** Man sieht sofort, was in den Ecken stehen bleibt.
- **Rohteil einzeichnen** (Rechteck oder Kreis), verschieben und den Nullpunkt darauf setzen.
- **G-Code automatisch:** 3D-Teil laden, Plattenmaße angeben, Bearbeitungen und Tiefen kommen aus dem Modell. Geht auch mit einer Zeichnung, dann gibst du die Tiefen an.
- **Mehrere Dateien und Tabs:** Zeichnungen und 3D-Teile zusammen in ein Projekt laden, mehrere Projekte gleichzeitig offen.
- **Rechtsklick-Menü, Gruppen, Rohteil auffüllen:** kopieren, drehen, spiegeln, als DXF speichern, viele Teile mit wenig Verschnitt auf eine Platte legen.
- **Eintauchen** mit Helix, Rampe, laufend mit der Kontur, senkrecht oder in ein vorgebohrtes Loch.
- **Laufweg optimieren:** wenig Werkzeugwechsel, kurze Wege.
- **Text** mit jeder Schrift des Rechners oder einer einlinigen Gravurschrift, **V-Carving** für Schriften und Verzierungen.
- **Anordnen:** verschieben (auch mit der Maus), drehen, spiegeln, skalieren, vervielfältigen im Raster oder im Kreis.
- Laden aus DXF und SVG, ein 3D-Teil (STEP, STL) in eine Zeichnung umwandeln oder selbst zeichnen. Einstellungen als Vorlage speichern.
- Ausschnitte mit Haltestegen, Bohren, Kreistaschen, Gewindefräsen, Gravuren, Fasen.
- 2D- und 3D-Ansicht (flache Farbflächen, frei drehbar), Simulation, Übergabe an Estlcam CNC, dessen Fenster auf Wunsch im Reiter „Maschine“ liegt (noch in Erprobung).

| Simulation in 3D | Schild mit V-Carving |
|---|---|
| ![Fräsen in 3D](docs/bilder/fraesen_3d.png) | ![Schild](docs/bilder/schild_3d.png) |

## Laser

![Laser: Ausschneiden und Gravieren](docs/bilder/laser.png)

- **Schneiden und gravieren:** DXF, SVG, eigene Skizze, Fotos und Zeichnungen. Je Kontur einstellbar.
- **Materialliste** mit Leistung und Geschwindigkeit je Stärke, dazu Testlaserung, Schnittfugenausgleich und Brennpunkt-Test.
- **Direkt steuern:** K40 und ähnliche mit GRBL-Board (z. B. MKS DLC32) verbinden, von Hand fahren, Rahmen abfahren, lasern. Optional motorischer Tisch und Webcam zum Ausrichten.
- Neu und noch nicht an einem echten Laser getestet: mit kleiner Leistung und Reststück anfangen.

## Installieren

1. [Chiply-Setup.exe](https://github.com/JakobTraxler/Chiply/releases/latest/download/Chiply-Setup.exe) herunterladen und öffnen. Administratorrechte sind nicht nötig.
2. Windows warnt beim ersten Mal, weil die Datei nicht signiert ist: „Weitere Informationen“ > „Trotzdem ausführen“.
3. Zum Ausprobieren gibt es fertige Projekte im Ordner [`Testdateien`](Testdateien), auch für die Automatik und das Ausrichten auf der Platte.

**Updates:** Chiply sucht beim Start nach einer neuen Version. „Jetzt aktualisieren“ installiert sie und startet Chiply neu. Was sich geändert hat, steht im [Versionsverlauf](CHANGELOG.md).

Wer nichts installieren will, nimmt die einzelne [Chiply.exe](https://github.com/JakobTraxler/Chiply/releases/latest/download/Chiply.exe) und startet sie direkt.

Voraussetzung: Windows 10 oder 11, 64 Bit. Bleibt das Fenster weiß, in Einstellungen > Aussehen den anderen Grafikweg wählen oder die Umgebungsvariable `CHIPLY_GRAFIK` setzen.

## Wichtig

> Chiply ist ein privates Projekt in Entwicklung. Prüfe jedes Programm in der Simulation und fahre es zuerst ohne Werkstück oder mit kleinem Vorschub. Benutzung auf eigene Gefahr.

Gewindedrehen braucht grblHAL mit Spindel-Encoder (G33). Chiply gehört nicht zu Estlcam.

## Selbst bauen

[Rust](https://rustup.rs) und die Visual Studio Build Tools (C++) installieren, dann `build.bat` starten. Mehr dazu und zu allen Funktionen in der [ausführlichen Anleitung](docs/Anleitung.md).
