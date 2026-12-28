# Chiply – ausführliche Anleitung

CAM-Programm für die eigene CNC-Drehmaschine (grblHAL) und Fräse (grblHAL oder Estlcam als Sender).

## Neu in Version 0.19 (28.12.2026)

**Layout einrichten.** Eine Gruppe im Menüband mit der Maus packen und an die gewünschte Stelle ziehen. Jeder Bereich und jeder Reiter merkt sich seine eigene Reihenfolge. Baum und Einstellungen haben oben einen Griff aus Punkten: Ziehen setzt das Feld auf die andere Seite. An der Kante lässt sich die Breite ändern. „Ansicht“ › „Layout zurücksetzen“ stellt alles wieder her.

**Menü links.** Der Doppelpfeil klappt es aus und ein.

**Sicherung.** Einstellungen › Sicherung oder die Startseite. Zum Wiederherstellen eine Sicherung wählen und „Wiederherstellen und neu starten“ drücken. Auf einem neuen Rechner: Chiply installieren, „Wiederherstellen“ auf der Startseite. Projekte landen in `Dokumente\Chiply wiederhergestellt`, außer du wählst den ursprünglichen Ort. Projekte, die nicht offen sind, kommen nur mit, wenn ein Projektordner eingetragen ist, und nur in die Sicherung von Hand.

**Estlcam im Reiter „Maschine“.** Oben „Estlcam“ wählen. Läuft Estlcam-CNC, legt Chiply sein Fenster in den Reiter, sonst „Estlcam öffnen“ drücken. „An Estlcam übergeben“ speichert das Programm und öffnet es dort. Läuft Estlcam schon, die Datei in Estlcam öffnen und den Pfad mit Strg+V einfügen. In einem anderen Reiter liegt Estlcam hinter Chiply und bleibt über die Taskleiste erreichbar. Beim Fräsen darum im Reiter „Maschine“ bleiben.

**Laser am Werkstück ausrichten.** CAM › „Nullpunkt“: Punkt anklicken. „Schief ausrichten“: vordere linke Ecke anklicken, dann einen weit entfernten Punkt auf derselben Kante. Winkel, Ecke und Abstand zur Kante lassen sich rechts nachstellen. Das Kamerabild stimmt nur, wenn das Material so hoch liegt wie beim Einmessen. Vor dem Lasern „Rahmen abfahren“.

**Spiegel einstellen.** Maschine › „Spiegel einstellen“, vorher verbinden und Referenzfahrt machen. Nach jedem Puls sperrt Chiply den Laser wieder.

## Neu in Version 0.18: Oberfläche und Laser (28.12.2026)

**Aufbau.** Ganz oben liegen die offenen Teile als Tabs. „+“ legt ein Frästeil, Drehteil, einen Laserauftrag oder eine Skizze an. Ein Klick auf das Logo öffnet die Startseite. Werkzeuge, Hell/Dunkel und Einstellungen stehen im Menü links.

* **Reiter:** Datei, Skizze, CAM, Simulation, Maschine, Ansicht. Darunter stehen die Knöpfe in Gruppen. Doppelklick auf einen Reiter klappt die Knöpfe ein, noch einer klappt sie aus. In schmalen Fenstern blättern Pfeile oder das Mausrad.
* **Baum links:** Rohteil, Nullpunkt und alle Bearbeitungen. Klick wählt, Ziehen ändert die Reihenfolge, das Auge überspringt, Rechtsklick kopiert oder löscht.
* **Rechts:** Werkzeugtabelle und Einstellungen der gewählten Bearbeitung.

**Laser.** Für CO2-Laser mit GRBL-Board (zum Beispiel K40 mit MKS DLC32).

1. Einstellungen › Laser: Bauraum, Geschwindigkeiten, Endschalter, größte erlaubte Leistung, wenn vorhanden motorischer Tisch, Wächter und Kamera.
2. CAM: DXF, SVG oder Bild hinzufügen, Material und Stärke wählen. Oben festlegen, was geschnitten und was graviert wird. Doppelklick auf eine Linie wählt einzelne Konturen.
3. Testlaserung: Raster lasern, das beste Feld anklicken, der Wert kommt in die Materialliste.
4. Schnittfuge messen: Quadrat ausschneiden, nachmessen, Maß eintragen. Danach stimmen die Teile.
5. Maschine: verbinden, Referenzfahrt, „Rahmen abfahren“, dann „Lasern“.
6. Brennpunkt-Test: nummerierte Linien in verschiedenen Höhen, die Nummer der dünnsten eintragen. Danach noch einmal fein.

Am Board muss der Lasermodus an sein ($32=1). Chiply prüft das vor dem Start und bietet das Einschalten an. Die alten Werte werden vorher gesichert.

Sicherheit: Immer dabeibleiben, Kühlwasser und Absaugung einschalten, Deckel zu. STOPP in Chiply ersetzt keinen Not-Aus-Schalter. PVC und Kunstleder nie lasern, dabei entsteht giftiges Chlorgas.

## Bild nachzeichnen (Version 0.18)

- Im Fräsbereich über „Laden“ ein Bild (PNG, JPG, BMP, GIF, WebP) öffnen. Es erscheint ein Fenster mit Vorschau: Mausrad zoomt, Ziehen verschiebt, Doppelklick passt ein.
- „Striche“ macht aus jedem Strich eine Linie in der Mitte. „Flächen“ nimmt den Rand gefüllter Flächen.
- Breite oder Höhe in mm eintippen, die andere Seite rechnet mit.
- Fehlen blasse Linien oder kommt Schmutz mit, die Schwelle verschieben.
- „Umriss nicht geschlossen“ ist nur ein Hinweis. „Lücken“ größer stellen oder „Übernehmen und in der Skizze schließen“ wählen.
- HEIC-Fotos vom iPhone kann Chiply nicht lesen, bitte als JPG oder PNG speichern.

## Neu in Version 0.15 (26.12.2026)

**3D-Flächen fräsen.** Am einfachsten über **Automatik**: STEP oder STL wählen, Rohteil eintragen, „3D-Flächen fräsen“ angehakt lassen. Von Hand geht es so:

1. 3D-Teil laden. Hat es oben keine ebene Fläche (Relief, Kuppel), die Unterseite wählen und „liegt unten“ anhaken.
2. Links **3D → Schruppen**, Schaftfräser wählen, Umriss anklicken. Tiefe und Aufmaß sind vorgeschlagen.
3. Links **3D → Schlichten**, Kugelfräser wählen, denselben Umriss anklicken. **Genauigkeit** wählen (grob bis sehr fein) oder den Bahnabstand in mm eintragen, darunter steht, wie hoch die Rillen werden.
4. Für enge Stellen ein zweites Schlichten mit kleinerem Kugelfräser und „Nur Reste nach T…“.

Jeder Schritt hat sein eigenes Werkzeug. Taschen, Bohrungen und Außenkontur bleiben normale Bearbeitungen im selben Programm. Eine eigene Kontur innerhalb des Teils begrenzt den Bereich. Gefräst wird von oben, Hinterschnitte gehen nicht.

**Material.** Unter der Werkzeugtabelle Material und Steifigkeit der Fräse wählen. Die Werte sind vorsichtige Startwerte aus Richtwerttabellen: vor dem ersten Teil einen Probeschnitt machen. Was du änderst, merkt sich Chiply je Material. Einstellungen → Fräse: Höchstdrehzahl und höchsten Vorschub eintragen, dann bleiben die Vorschläge darunter.

## Neu in Version 0.14 (26.12.2026)

* **Haltestege direkt einstellbar:** Anzahl, Breite, Höhe und Form stehen rechts, sobald Haltestege eingeschaltet sind. Ebenso die Werte für Schlichten, Ecken räumen und Wirbeln und die Fräsrichtung bei Konturen.
* **Fenster rechts unten:** Höhe mit der Maus verstellbar, mit dem Pfeil einklappbar. Chiply merkt sich die Einstellung.
* **Teil für Teil fräsen:** Bei mehreren gleichen Teilen wählst du unten neben „Reihenfolge“ oder beim Verteilen auf der Platte, ob jedes Teil fertig gefräst wird, bevor das nächste kommt. Das gilt für Bearbeitungen, die nacheinander mit demselben Werkzeug laufen, zusätzliche Werkzeugwechsel gibt es dadurch nie.
* **Ausrichten auf der Platte:** Teile, die vorher übereinander lagen, wurden als ein Teil behandelt und blieben übereinander. Behoben. Außerdem werden jetzt alle langen Kanten als Drehlage probiert, und die Teile von links und von unten her gelegt; es gewinnt, was das größere Reststück lässt.

## Neu in Version 0.13 (26.12.2026)

* **Oberfläche aufgeräumt, beim Fräsen und Drehen gleich:** Links steht, was man macht, in der Reihenfolge, in der man arbeitet. Rechts steht, was gewählt ist, mit allen Aktionen dazu. Unten nur der Ablauf, oben das ganze Projekt. Die schwebende Leiste unten ist weg, der Rechtsklick ist nur noch eine Abkürzung.
* **Tabs:** mehrere Projekte gleichzeitig offen, in einer Leiste ganz oben. Jeder Tab ist ein Frästeil, ein Drehteil oder eine Skizze, „+“ legt einen neuen an.
* **Dateien dazuladen:** mehrere DXF, SVG, STEP und STL auf einmal auswählen oder hineinziehen. Ist schon etwas da, fragt Chiply: dazuladen, neuer Tab oder ersetzen.
* **G-Code automatisch ohne 3D-Teil:** geht jetzt auch mit einer Zeichnung. Für jedes Loch und jede Tasche gibst du die Tiefe an, den Rest macht die Automatik. Der Knopf „Automatik“ steht links.
* **3D-Teil in Zeichnung umwandeln:** Linien auf allen Ebenen kommen mit, auch Ränder von Fasen, Senkungen und Rundungen. Orange Linien zeigen vorher, was übernommen wird.
* **Auf Platte verteilen:** Fräserdurchmesser wählbar, der Abstand richtet sich danach. Beim Ausrichten rücken Teile auch in Lücken anderer Teile, wenn der Fräser rundherum Platz hat. Es wird angezeigt, wie viele Bearbeitungen jede Kopie mitbekommt.
* **Bearbeitungen übertragen:** an einem Teil anlegen und mit einem Klick auf alle gleichen Teile übernehmen.
* **Warnung,** wenn der Fräser einer Außenkontur ins Nachbarteil schneiden würde.
* **Haltestege** sind gelb in der Zeichnung und lassen sich mit der Maus verschieben. Rechtsklick entfernt einen oder setzt einen neuen.
* **Runde Taschen schälen:** eine durchgehende Spirale bis zur Wand mit ganzem Kreis am Schluss, ohne Abheben.
* **Simulation großer Platten** rechnet so fein, dass auch kleine Fräser saubere Kanten zeigen.
* **Auswahl deutlicher:** Die gewählte Bearbeitung leuchtet, die anderen treten zurück. Auch der aktive Bereich links ist klar zu erkennen.

**Viele gleiche Teile fräsen:** Rohteil einzeichnen, ein Teil laden, Bohrungen und Außenkontur anlegen, Teil wählen, rechts „Auf Platte“ → „Rohteil auffüllen“. Jede Kopie bekommt die Bearbeitungen mit.

## Neu in Version 0.12 (26.12.2026)

* **G-Code automatisch (Fräsen und Drehen):** neuer Knopf oben in beiden Bereichen. STEP laden (beim Fräsen auch STL), Rohteil angeben, fertig: Chiply legt alle Schritte selbst an, nimmt die Tiefen aus dem 3D-Teil und die Werkzeuge aus deiner Liste. Beim Fräsen wird das Teil mit möglichst wenig Verschnitt ins Rohteil gelegt, beim Drehen werden Aufspannungen und Trennlinie gesucht. Danach wird das Programm simuliert und mit dem Teil verglichen, ein Bericht sagt, was nicht geht. Alle Schritte sind normal änderbar. Ein schon eingezeichnetes Rohteil ist vorausgefüllt.
* **Rechtsklick-Menü in der Zeichnung:** ausschneiden, kopieren, einfügen, drehen, spiegeln, skalieren, gruppieren, als DXF speichern, auf dem Rohteil ausrichten, Rohteil auffüllen. Strg+C, Strg+X und Strg+V gehen auch mit Konturen samt Bearbeitung.
* **Gruppen:** mehrere Konturen zusammenfassen, gemeinsam verschieben, drehen und skalieren, wieder auflösen.
* **Rohteil auffüllen und ausrichten:** so viele Teile wie möglich auf der Platte, auf Wunsch gedreht, mit einstellbarem Abstand.
* **Rohteil in eigener Farbe** mit Schraffur, damit man es nicht mit einer Kontur verwechselt.
* **Einstellungen › Bedienung:** Welche Maustaste in 3D dreht und verschiebt, Richtungen, Tempo und Zoom zur Maus, mit Vorlagen (Onshape, Fusion 360, SolidWorks) und Würfel zum Ausprobieren. Das Verschieben in 3D folgt jetzt genau der Maus.
* **Eintauchen „mit der Kontur“:** Der Fräser senkt sich beim Umfahren laufend ab und bleibt zwischen den Tiefen nicht mehr stehen.

**G-Code automatisch, Kreise:** Gibt es einen passenden Bohrer, wird gebohrt. Sonst fräst Chiply bis Ø20 ein Loch, darüber eine Tasche oder einen Durchbruch. Weite Durchbrüche werden nur umfahren, Haltestege halten das Mittelstück.

**G-Code automatisch, was es nicht kann:** Bearbeitung von unten oder von der Seite, Gewinde beim Fräsen erkennen (im STEP steht nur das Kernloch, darum anhaken). Spannpratzen, Backen und Reitstock kennt das Programm nicht. Immer zuerst die Simulation ansehen.

## Neu in Version 0.11 (26.12.2026)

* **Adaptiv Speed** (Tasche → Strategie): fräst hin und her statt immer in eine Richtung. Am Ende eines Bogens geht es direkt seitlich ins Material und zurück, abwechselnd Gleichlauf und Gegenlauf. Für eckige Taschen die schnellste Strategie. Der Gegenlauf belastet Fräser und Maschine etwas mehr; für schwer zerspanbares Material oder eine weiche Maschine weiter „Adaptiv (Schälen)“ nehmen. In sehr engen Nuten sind Wirbelfräsen oder Konturparallel schneller.

## Neu in Version 0.10 (26.12.2026)

* **Taschen:** kurze Wege im geräumten Bereich im Eilgang knapp über dem Grund, sonst knapp über dem Material innerhalb der Tasche. Über Inseln und außerhalb immer auf Sicherheitshöhe (Schrauben, Spannpratzen).
* **Zeilen einseitig** arbeitet Bereich für Bereich. **Adaptiv** meldet, wenn die Tasche fast nur aus engen Kanälen besteht: dort ist Wirbelfräsen oder Konturparallel schneller.
* **Simulation:** V-Carve und Gravuren mit klaren Kanten, flüssig auch bei hohem Tempo.
* **Heller Modus** gilt für alles, auch Simulation und 3D. **3D drehen:** das Teil folgt der Maus.

## Neu in Version 0.9 (25.12.2026)

* **3D-Teil in eine Zeichnung umwandeln:** Im Fräsen unten links „Laden“ und eine STEP- oder STL-Datei wählen (oder hineinziehen). Es öffnet sich ein Fenster mit dem Teil in 3D: links ziehen dreht, rechts verschiebt, das Mausrad zoomt.
  1. Die ebene Fläche anklicken, die beim Fräsen oben liegen soll. Das Teil legt sich flach hin, genau so liegt danach die Zeichnung.
  2. Bei Bedarf „90° drehen“ oder „Taschen und Absätze darunter mitnehmen“ (zum Beispiel für eine Bohrung im Taschenboden).
  3. „In Fräsen übernehmen“ oder „DXF speichern…“. Die Ecke links unten ist der Nullpunkt der Zeichnung.
  * Die Tiefen stellst du wie gewohnt bei der Bearbeitung ein, sie kommen nicht aus dem 3D-Teil. Beispiel: `Testdateien/fraesteil_halterung.step`.
* **Große Programme** (viele tausend Bewegungen) werden viel schneller gezeichnet und simuliert.
* **Versionsverlauf:** Einstellungen > Updates.

## Neu in Version 0.8 (25.12.2026)

* **Installer:** Chiply kommt jetzt als `Chiply-Setup.exe`, mit Symbol im Startmenü und auf Wunsch am Desktop.
* **Updates mit einem Klick**, siehe Abschnitt „Updates“.
* **Einheitliches Aussehen:** Drehen und Fräsen benutzen dieselben Farben (Räumen orange, Schlichten und Konturen grün, Bohren blau, Gewinde pink, Einstechen und Gravur violett) und dieselbe Simulation: links die Arbeitsschritte zum Anklicken, oben die Position, rechts der farbige G-Code. Braun ist Rohteil, golden (2D) oder grau (3D) ist bearbeitet.
* **Volle Fräserbreite:** Beim Fräsen siehst du die ganze Fläche, die der Fräser abträgt. Rot bleibt in einer Tasche stehen, weil der Fräser nicht in die Ecke kommt. Ausschalten: Knopf „Breite“.
* **Rohteil einzeichnen** (links „Rohteil“): Rechteck oder Kreis wählen und in der Zeichnung aufziehen. Innen ziehen verschiebt, am Rand ziehen ändert die Größe, „Passend zum Teil“ legt es mit Rand um das Teil. Ragt das Teil hinaus, wird der Rand rot. „Nullpunkt aufs Rohteil setzen“ legt X0 Y0 auf Ecke, Kante oder Mitte. Mit eingetragener Dicke zeigt die Simulation Durchbrüche.
* **3D-Ansicht neu:** flache Farbflächen mit Kanten, ohne Licht und Glanz. Drehmeißel, Bohrer und Fräser sind richtige Körper. Bahnen werden vom Werkstück verdeckt.
* **Belastungstests:** Im Ordner `Testdateien/Belastung` liegen Dateien, die das Programm absichtlich quälen. Was sie prüfen, steht dort in `LIESMICH.txt`.
* **Gewinde drehen:** Wer die Steigung ändert, behält die Gewindetiefe. Passt sie nicht zur Norm, erscheint der Knopf „Norm“ mit der passenden Tiefe.

## Neu in Version 0.7 (24.12.2026)

Fräsen: Ablauf wie in Estlcam.

* **Ablauf:** 1. Werkzeug in der Tabelle anklicken. 2. Links die Funktion wählen (Außen, Innen, Tasche, Bohren …). 3. Unten rechts Tiefe und Werte einstellen. 4. Konturen anklicken oder mit einem Rahmen aufziehen. Das gewählte Werkzeug bleibt für alles Weitere aktiv, die Werte gelten auch für die nächste Bearbeitung dieser Art.
* **Mehrere Konturen auf einmal** geht bei jeder Funktion. Alles zusammen ist eine Bearbeitung. **„Einzeln aufteilen“** macht daraus eine Bearbeitung je Kontur, z. B. wenn ein Loch tiefer werden soll.
* **Anderes Werkzeug wählen:** Direkt nach dem Anlegen beginnt damit die nächste Bearbeitung. Ist eine Bearbeitung angeklickt, bekommt sie das neue Werkzeug.
* **Inseln nur, wenn du sie willst:** Eine Tasche räumt alles innerhalb der Kontur aus. Mit **„Insel“** bleiben die Konturen stehen, die du danach anklickst (grün), und alle inneren Konturen, die eine Bearbeitung „Außen“ haben. „Tasche“ und „Insel“ lassen sich wie in Estlcam auch bei „Innen“ einschalten.
* **Starttiefe** (früher „Oberfläche Z“): Ebene, auf der eine Bearbeitung beginnt. 0 = Oberkante Werkstück, 5 = Grund einer 5 mm tiefen Tasche. Die Tiefe zählt ab dort. Wird an der Stelle vorher keine Tasche so tief geräumt, kommt ein Hinweis.
* **Inseln automatisch erkennen:** Alle Konturen direkt in der Tasche bleiben stehen, Kreise nicht (meist Bohrungen). Bei Teilen aus STEP oder STL sieht Chiply im 3D-Teil nach. Anklicken nimmt eine Insel weg oder holt sie dazu. Eingeschaltet gilt es auch für neue Taschen.
* Projekte aus älteren Versionen behalten ihre Inseln.

## Neu in Version 0.6 (24.12.2026)

Fräsen: Funktionen, die es bisher nur in Estlcam gab.

* **Text** (unten links): schreiben, Schrift wählen (alle Schriften des Rechners oder „Einlinig (Gravur)“), Höhe, Abstand, Winkel. Der Text lässt sich mit der Maus ziehen und später über „Text ändern“ bearbeiten, die Bearbeitungen bleiben zugeordnet. Einlinige Schrift: „Gravur › Auf Linie“. Umriss-Schrift: „Gravur › V-Carving“, „Tasche“ oder „Ausschnitt“.
* **V-Carving** (Gravur › V-Carving) mit dem Gravierstichel: Die Tiefe folgt der Breite der Form, in den Ecken läuft der Stichel spitz nach oben aus. „Tiefe max.“ begrenzt; wo die Form breiter ist, bleibt die Mitte stehen oder wird mit „Boden räumen“ ausgefräst.
* **SVG laden:** Pfade, Kreise, Rechtecke usw., Maße aus der Datei. Text vorher im Zeichenprogramm in Pfade umwandeln.
* **Anordnen** (Konturen wählen, unten links): verschieben (Zahlen oder Maus), drehen, spiegeln, Größe ändern, vervielfältigen in Spalten und Reihen oder im Kreis. Bearbeitungen gelten auch für die Kopien. Dazu offene Linien verbinden oder schließen, gruppieren, löschen (Entf).
* **Vorlagen** („Vorlage“ beim Schritt): Werkzeug, Tiefe und alle Werte unter einem Namen speichern und bei anderen Teilen übernehmen.
* **Anfahrweg** bei der Schlichtbahn: taucht neben der Wand ein und schwenkt auf 5 mm Länge heran und wieder weg, damit keine Marke bleibt („Erweitert“).
* **Eigene Werkzeugwerte** fürs Schlichten (Vorschub, Drehzahl) und fürs Bohren mit dem Fräser (Werkzeug bearbeiten › Schnittdaten).

Beispiele: `Testdateien/fraesteil_schild.fcam`, `Testdateien/zeichnung_herz.svg`.

## Neu in Version 0.5 (24.12.2026)

**Fräsen – Bedienung**

* **Aufbau wie beim Drehen:** links die Funktionen, oben rechts die Werkzeuge, unten rechts die Eigenschaften, unten links Laden/Zeichnen/Kopieren, ganz unten die Reihenfolge.
* **Mehrere Löcher auf einmal:** links „Bohren“ wählen, dann die Löcher anklicken oder mit einem Rahmen aufziehen. Alles gehört zu einer Bearbeitung. Nochmal klicken nimmt ein Loch wieder weg, „Gleich große dazu“ holt alle mit demselben Durchmesser. Fertig mit **Esc**. Später ändern: Bearbeitung wählen › „Auswahl ändern“.
* Umgekehrt geht es auch: zuerst Konturen wählen (Strg+Klick oder Rahmen), dann die Funktion.
* **Laufweg optimieren** (unten rechts): ordnet die Bearbeitungen mit wenig Werkzeugwechseln und kurzen Wegen. Bohren bleibt vor Gewinde, eine Tasche vor dem, was auf ihrem Grund liegt, Außenkonturen kommen zuletzt. Löcher und Linien innerhalb eines Schritts werden immer auf kurzem Weg angefahren, auch über mehrere Bohr-Schritte mit demselben Bohrer. Wer die Reihenfolge selbst bestimmen will: „Erweitert“ › „Reihenfolge wie angeklickt“.

**Fräsen – Wege**

* **Taschen:** Es wird nur einmal je Ebene ins volle Material eingetaucht. Danach bleibt der Fräser unten oder hebt kurz ab und senkt sich dort ab, wo schon frei ist.
* **Neue Strategien:** *Spirale* (durchgehend nach außen, ohne Absatz) und *Adaptiv* (seitlich höchstens so viel Eingriff wie eingestellt, dafür tief; Vorgabe 20 % und höchstens 1,5 × Ø tief). Bei schwachen Maschinen die Zustellung kleiner wählen.
* **Eintauchen „vorgebohrt“:** nimmt ein früher gebohrtes Loch in der Tasche oder die mit „Start“ gesetzte Stelle.
* **Haltestege:** Hinter dem Steg taucht der Fräser schräg ein statt senkrecht.
* **Wirbelfräsen:** Eintauchen auf dem ersten Kreis, Rückseiten der Kreise mit doppeltem Vorschub.
* **Gewindefräsen:** keine Leerschnitte mehr als Vorgabe, zwischen den Durchgängen bleibt der Fräser im Loch.

**Drehen**

* **Stechmeißel** (Schruppen und Einstechen): hebt nur knapp über das Material, das dort noch steht, arbeitet der Reihe nach und lässt Stiche aus, wo nichts mehr zu holen ist.
* **Vorgehen beim Schruppen mit dem Stechstahl:** *Mit Stegen* (volle Einstiche, Stege dazwischen gleich danach weg), *Überlappend* oder *Stechdrehen* (einstechen und seitlich fahren – nur mit Platte und Halter, die dafür freigegeben sind).
* **Richtung beim Schruppen außen:** *Längs*, *Plan (quer)* für kurze, dicke Teile, *Konturparallel* für Guss- und Schmiedeteile.
* Längsschruppen beginnt dort, wo noch Material steht.

**Leiste:** Die Namen stehen jetzt immer bei den Symbolen.

## Neu in Chiply V4 (22.12.2026)

* **Schruppen mit dem Stechmeißel:** Schruppen › Stechstahl. Sticht überlappend die ganze Kontur bis aufs Aufmaß und fährt danach die Stufen ab (seitlich höchstens „Seitlich max.“, voreingestellt 0,5 mm). Danach mit einem Drehmeißel schlichten. Beispiel: `Testdateien/drehteil_stechschruppen.dcam`.
* **Bleibt stehen:** Was der Schlichtmeißel nicht erreicht, ist in der Zeichnung rot markiert.
* **Gewinde mit Skizze:** Steigung, Flankenwinkel, Tiefe, Durchmesser, Länge, An- und Auslauf direkt in der bemaßten Skizze eintippen. Trapezgewinde rechnen jetzt die Tiefe nach DIN 103.
* **Schnittlinie:** Gezeichnet wird, was die runde Schneide wirklich schneidet, nicht mehr die gedachte Spitze.
* Passt die Werkzeugart nicht zum Schritt, gibt es einen Fehler statt einer falschen Bahn.

## Neu: Seite „Drehen“ im Aufbau von Estlcam (Chiply V3, 22.12.2026)

* **Links die Funktionen** (Auswählen, Plandrehen, Schruppen, Schlichten, Einstechen, Abstechen, Gewinde, Bohren, Nullpunkt, Spannen, Vorschau), Unterfunktionen klappen daneben auf (Außen / Innen / Freistich). Bei Gewinde, Freistich und Einstich von Hand danach die Fläche anklicken. Gibt es einen Schritt schon, wird er gewählt; **Strg+Klick** legt einen weiteren an. **Esc** bricht ab.
* **Oben rechts die Werkzeuge** mit Zustellung, Vorschub, vc und max. Drehzahl, direkt änderbar. Klick auf eine Zeile gibt dem gewählten Schritt dieses Werkzeug, der Schraubenschlüssel öffnet „Werkzeug bearbeiten“. Dort gibt es eigene Werte fürs Schlichten und Plandrehen.
* **Unten rechts die Eigenschaften.** Zustellung und Durchgänge rechnen sich gegenseitig um. Werte kommen vom Werkzeug und lassen sich je Schritt ändern („Werte vom Werkzeug“ setzt zurück). Alles Weitere unter „Erweitert“.
* **Spannen:** Bauteil am blauen Griff ziehen, das Futter bleibt stehen. Oder das Maß „Ausspannung“ anklicken und tippen (0 im Feld unten rechts = automatisch).
* **Unten die Reihenfolge:** Schritte ziehen, Doppelklick = alle Einstellungen, Rechtsklick = Menü.
* **Werkzeuge** maßstäblich mit genormtem Inkreis: echte Dreiecke, Trigon-Platten, Eckenradien, Halter, Spiralbohrer.
* **Heller Modus:** weiße Zeichenfläche, ab 0.10 auch in Simulation und 3D-Ansicht.

## Neu: Mit Estlcam CNC fräsen (22.12.2026)

Fräsen CAM, blauer Knopf oben rechts (auch im Menü Datei): speichert das Programm im Estlcam-Format unter `Dokumente\Chiply\Estlcam\<Name>_001.nc` (fortlaufend nummeriert, nichts wird überschrieben) und startet damit `Estlcam12_CNC.exe`. Vorher wird geprüft, ob alle Befehle zu den Vorgaben von Estlcam passen. Es fährt nichts von selbst los: Nullpunkt und Start machst du in Estlcam. Lädt Estlcam die Datei nicht selbst, liegt der Pfad in der Zwischenablage. Findet Chiply Estlcam nicht, fragt es einmal nach der Programmdatei. Vor dem ersten echten Teil bitte `Testdateien/estlcam_lufttest.nc` fahren (Z0 ca. 20 mm über dem Tisch).

## Neu: Oberfläche im Stil von Quittly (22.12.2026)

**Linke Leiste** mit den großen Bereichen:

| Bereich | Inhalt |
|---|---|
| Skizze | Drehprofil, Fräs-Skizze oder Werkzeugform zeichnen. Fertig: **„In CAM übernehmen“** (zurück ins Drehen/Fräsen) oder **„Als DXF exportieren“** |
| Drehen CAM | Aufspannungen, Schritte, Simulation, Maschine |
| Fräsen CAM | Konturen, Taschen, Bohrungen, Gravur, Simulation |
| Werkzeugliste | Drehwerkzeuge (mit **ISO-Katalog** der gängigen Wendeschneidplatten), Fräswerkzeuge, **Werkzeug erstellen** (Form in der Skizze zeichnen) |
| Einstellungen | **Aussehen** (Hell / Dunkel / wie System, 9 Farbschemata + eigene Farbe, Abrundung, Schriftgröße), **Drehmaschine** (Arbeitsraum, Leistung, Drehzahl), **Fräse** (Spindel, Vorschub, Arbeitsbereich, G-Code), **Sicherung** |

* **Werkzeugliste:** Werkzeug anklicken → rechts die bemaßte Wendeschneidplatte (IC, l, rε, ε, s, Freiwinkel), alle Werte änderbar. Im Reiter „📦 ISO-Katalog“ liegen CNMG, CCMT, DNMG, DCMT, VNMG, VCMT, VBMT, TNMG, TCMT, WNMG, SNMG, SCMT, RCMT, MGMN/MRMN und Gewindeplatten 16ER/16IR/11IR mit passendem Halter – anklicken legt das Werkzeug an. Änderungen an der Drehwerkzeugliste werden automatisch als Standard gespeichert.
* **Simulation** im neuen Stil: Positionsanzeige oben links (X, Z, S, Vc, F), farbiges Schild mit dem aktuellen Schritt und Werkzeugcode oben rechts, Rohteil kupferbraun, bearbeitete Fläche golden schraffiert, orange Wendeplatte auf dunklem Halter, Schritt-Karten links (aktiv gefüllt, erledigt mit Haken, anklicken springt hin), G-Code farbig mit gelb markierter aktueller Zeile.
* **Schlichten außen – Materialabtrag:** *Stufen parallel zur Kontur* (wie bisher), *Stufen parallel zur Achse* (Längsschnitte bis knapp über die Kontur) oder *nur Kontur*. Die Kontur kommt immer zum Schluss.
* **Sicherung:** Einstellungen → Sicherung → „Sicherung erstellen…“ schreibt eine ZIP-Datei mit allen Einstellungen, Werkzeugen, Werkstoffen, den offenen Projekten und optional einem Projektordner. „Sicherung auswählen…“ zeigt den Inhalt, „Wiederherstellen und neu starten“ spielt sie zurück – der aktuelle Stand wird vorher automatisch in `%APPDATA%\SpanCAM\Sicherungen` gesichert. Projektdateien landen ohne Haken in `Dokumente\SpanCAM wiederhergestellt` (nichts wird überschrieben).
* **Testdateien:** Ordner `Testdateien` mit Dreh- und Frästeilen, STEP/DXF-Dateien und einem Beispiel für „Stufen parallel zur Achse“.


CAM für CNC-Drehmaschinen, so einfach wie Estlcam, mit **grblHAL** als Open-Source-Steuerung.
Das Programm liest eine STEP-Datei ein, erkennt die Drehachse, erzeugt die Werkzeugwege für zwei Aufspannungen, simuliert sie und schickt sie an die Maschine.

## Bedienung

- Aufbau der Seite „Drehen“: siehe oben.
- **Zoomen**: Mausrad oder Strg + / Strg −. **Ansicht**: Blick von oben auf die Maschine, der Meißel steht vorne beim Bediener (unten im Bild), in beiden Aufspannungen. Rohteil-Ø, -Länge und Abtrag werden bemaßt (Menü Ansicht).
- **Strg+Z / Strg+Y**: Rückgängig und Wiederholen für alles, also Skizze, Schritte, Werkzeuge und Einstellungen. **Entf** löscht den gewählten Schritt.
- **Zahlen** dürfen mit Komma eingegeben werden (1,5).
- **Erklärungen**: Bleibt die Maus 2 Sekunden auf einem Element, erscheint eine Beschreibung.

## Funktionen

**Teil**
- **STEP/STP-Import**: Die Drehachse wird automatisch erkannt, das Halbprofil abgeleitet.
  - Erkannt werden analytische Flächen (Zylinder, Kegel, Ebene, Torus, Kugel), Rotationsflächen mit Spline-Kontur und auch reine NURBS-Modelle.
  - Schlüsselflächen und Querbohrungen werden übersprungen.
  - Bei einem Fehler erscheint ein Fenster mit der Ursache.
- **Profil als DXF exportieren**: Halbprofil plus Drehachse (Layer PROFIL/ACHSE). **DXF-Halbprofil** importieren geht über das Menü Datei.
- **Skizze wie im CAD**:
  - **Linie**: Startpunkt klicken, dann jeden weiteren Punkt. Das Ende der vorigen Linie ist automatisch der Anfang der nächsten. Linien dürfen schräg sein. Gefangen wird an Punkten, an der Achse, am Raster und waagrecht/senkrecht (H/V werden als Bedingung gespeichert).
  - **Bemaßung**: Punkt anklicken = Ø (oder Abstand zur Stirnfläche), Linie anklicken = Länge (oder Winkel bei Kegeln). Das Teil passt sich an. Widersprüchliche Maße werden erkannt und zurückgenommen.
  - **Rundung/Fase** an Ecken, **Bogen** aus einer Linie (Radius, Seite).
  - **Beziehungen**: rechtwinklig, parallel, gleich lang, tangential (Linie/Bogen ohne Knick) (erste Linie, dann zweite Linie anklicken). Entfernen über die Linie im rechten Menü.
  - **Auswahl**: Punkte ziehen, Doppelklick ändert ein Maß, Entf löscht.
  - Ein STEP- oder DXF-Profil lässt sich mit „Skizze“ in eine bearbeitbare Skizze umwandeln (Menü Datei > „Als Skizze öffnen“ macht beides in einem Schritt).

**Aufspannungen und Futter**
- Zwei Ansichten, Teil um 180° drehbar, Trennlinie mit der Maus ziehbar.
- **Dreibackenfutter** mit Ausspannlänge je Aufspannung (z. B. 120 mm ab der Planfläche) und groben Futtermaßen. Schruppen und Schlichten fahren nur bis zum einstellbaren **Abstand zum Futter** (Standard 3 mm) vor die Backen, gemessen an der Schneide. Abstechen zu nah am Futter wird als Fehler gemeldet.
- **Rohteil**: Ø, Aufmaß je Stirnseite und Rohteil-Länge (automatisch oder z. B. eine lange Stange).
- **Futter** ist immer eingezeichnet, auch in der Simulation. Die Ausspannlänge ist automatisch (so kurz wie möglich, mit Platz zum Abstechen) oder fest eingetragen.

**Maschinendaten** (gelten für alle Projekte): Höchst-/Mindestdrehzahl, Umlauf-Ø, Drehlänge, X-Weg, Eilgang, max. Vorschub, Spindel-Encoder, Kühlmittel. Zu hohe Drehzahlen/Vorschübe werden begrenzt und gemeldet, zu große Rohteile als Fehler.

**Werkzeugbibliothek** (eigenes Fenster mit Vorschau)
- **Außen-/Plandrehmeißel und Bohrstangen**: Plattenform (C/D/V/T/W/S und **rund**), Schneidrichtung **R/L/N**, Eckenradius (bei Rundplatten der Platten-Ø), Einstellwinkel κr, Schneidenlänge, kleinste Bohrung, Ausspannlänge. Der **Abtauchwinkel** wird daraus berechnet.
- **Stech-/Abstechmeißel**: Breite, max. Stechtiefe, Eckenradius.
- **Gewindedrehmeißel außen/innen**: Flankenwinkel, Steigungsbereich, kleinste Bohrung.
- **Bohrer/Zentrierbohrer**: Ø, Spitzenwinkel, Schneidenzahl z, Schneidenlänge.
- **Schnittdaten**: vc, n (Knopf „n aus vc“), f in mm/U, ap, bei Bohrern fz.
- **Formdrehmeißel / selbst geschliffene Meißel**: In der Liste „+ Formdrehmeißel (selbst zeichnen)“ oder bei jedem Meißel „In der Skizze zeichnen“. Die Form wird im Skizzen-Reiter gezeichnet (Linien, Bögen, Maße, Beziehungen; Spitze = Nullpunkt), „Form übernehmen“ speichert sie im Werkzeug. Für schnelle Skizzen geht auch „Form selbst zeichnen“ direkt in der Vorschau. Simulation und Abtauchwinkel nutzen diese Form.
- Im Reiter **Werkzeug** eines Schritts wird der Meißel groß mit seinen Maßen gezeigt (Eckenradius, κr, Eckenwinkel, Schneidenlänge, Bezugspunkt).

**Bearbeitungen**
- **Einstechen von Hand**: Fläche anklicken > „Einstechen“, dann Lage (Abstand zu einer Planfläche, wie eine Bemaßung), Breite und Ø im Grund. Ohne gewählte Fläche sticht der Schritt automatisch alles aus, was der Drehmeißel nicht erreicht.
- **Abstechen**: automatisch am Teilende oder von Hand von einer Planfläche aus bemaßt (rechte Schneidenkante = Teileseite). Der gewählte Ein-/Abstich zeigt den Stechmeißel in echter Breite mit Maß in der Ansicht.
- **Schlichten** wahlweise ohne Planflächen.
- Plandrehen (optional mit **Schlichtschnitt** – eigenes Aufmaß und Vorschub – und **konstanter Schnittgeschwindigkeit**: Drehzahl steigt zur Mitte, als Stufen oder G96), Schruppen außen/innen mit **Schlichtaufmaß** (Standard 0,2 mm), Schlichten außen/innen mit Schneidenradius-Ausgleich, Einstechen (findet Einstiche und Freistiche automatisch), Bohren mit Entspanen, Abstechen.
- **Schruppen bereichsweise**: Ein Bereich (z. B. vor einem Bund) wird fertig geschruppt, bevor der nächste drankommt.
- **Restmaterial**: Plandrehen und Schruppen beginnen dort, wo noch Material ist, nicht immer am Rohteil-Ø.
- **Kleiner werdende Durchmesser** (hinter einem Bund): Schruppen und Schlichten gehen so weit hinein, wie der Meißel abtauchen kann. Mit einem linken (L) oder neutralen (N) Meißel wird auch von der anderen Seite gedreht. Was übrig bleibt, wird gemeldet.
- Je Schritt sind eigene Schnittdaten, Drehrichtung M3/M4, Kühlung M8 und eine Begrenzung „nur bis Länge“ möglich.

**Gewinde (G33, spindelsynchron)**
- **Ausmodellierte Gewinde** in einer STEP erkennt Chiply beim Laden und fragt nach: „Als Gewinde übernehmen“ macht die Zähne glatt und schlägt Größe, Steigung und Bereich vor, „Zähne so lassen“ ändert nichts. Nötig sind mindestens drei Gänge. Rillen mit Keilriemen-Winkel gelten nicht als Gewinde.
1. Fläche anklicken, dann „Gewinde außen/innen“ wählen. Die Größe wird vorgeschlagen; passt der Ø zu keinem Normgewinde (z. B. Ø27,5), wird ein **eigenes Gewinde** angelegt.
2. Größen: metrisch Regel/Fein (die **Steigung ist immer änderbar**, z. B. M20×1,5), Zoll (UNC/UNF, BSW) und Rohrgewinde G, oder **Eigenes Gewinde**: Ø, Steigung in mm oder Gänge/Zoll, Flankenwinkel, mehrgängig, Gewindetiefe von Hand.
3. Start und Ende gibst du als Abstand zur Stirnfläche ein (z. B. nur 30 mm), oder du nimmst die ganze Fläche.
4. **Freistich** ist ein eigener Schritt (Fläche anklicken > „Freistich“, oder im Gewinde „+ Freistich am Gewindeende“): DIN 76 Form A/B (außen), C/D (innen) oder eigene Maße, mit bemaßter Skizze. Er wird ins Profil eingefügt (Ansicht und DXF) und mit einem Drehmeißel geschruppt und geschlichtet oder mit einem Stechmeißel gestochen. Das Gewinde läuft automatisch in den Freistich aus.
5. Ist Steigung × Drehzahl schneller als der max. Vorschub der Maschine, wird die Drehzahl automatisch gesenkt (mit Hinweis).
6. Die Zustellung ist degressiv, radial oder über die Flanke (29,5°), mit Leerschnitten und Anlaufweg.

**Simulation**: Abspielen, Pause, Tempo 0,25× bis 200×, Zeitleiste. Links eine Anzeige wie an der Maschine: X (Ø) und Z mit Achsgeschwindigkeit, Bahnvorschub, Spindel-Solldrehzahl, Drehrichtung, vc und f. Der Meißel wird in seiner echten Form gezeigt (Plattenform/eigene Form), das Material wird abgetragen, und die G-Code-Zeile läuft mit.

**Maschine (grblHAL-Sender)**: Verbinden, X (Ø) und Z, Ankratzen (Z0 an der Stirn, „Ø gemessen → X setzen“), Verfahren, Overrides, Streaming und Werkzeugwechsel-Dialog.

## Windows-.exe bauen

1. Rust installieren: <https://rustup.rs>, `rustup-init.exe` mit den Standardeinstellungen ausführen, die Visual Studio Build Tools mitinstallieren, falls angeboten.
2. Ordner entpacken und **`build.bat` doppelklicken**. Der erste Build dauert ein paar Minuten.
3. Danach liegt `Chiply.exe` im Ordner.

## Updates

Chiply sucht beim Start still auf GitHub nach einer neuen Version. Gibt es eine, erscheint links unten ein Feld:

- **Jetzt aktualisieren** lädt den Installer, prüft ihn, installiert und startet Chiply neu. Offene Projekte werden vorher gesichert und danach wieder geöffnet. Solange eine Maschine verbunden ist, wird nicht installiert.
- **Was ist neu?** zeigt die Änderungen.
- **Überspringen** meldet diese Version nicht mehr, **Später** schließt nur das Feld. Der Knopf „Update“ in der linken Leiste öffnet es wieder.

Von Hand suchen oder abschalten: Einstellungen > Updates. Dort steht auch der Versionsverlauf.

## grblHAL einrichten (Drehmaschine)

- Firmware mit **Lathe Mode** bauen (grblHAL Web-Builder) und `$32=2` setzen (Drehmodus).
- **Gewinde (G33) brauchen einen Spindel-Encoder** mit Indeximpuls und Impulsen pro Umdrehung, angeschlossen an einem Board, dessen Treiber Spindelsynchronisation unterstützt. Bis der Encoder dran ist, funktioniert alles außer Gewindeschneiden.
- Chiply schreibt `G18 G7` (XZ-Ebene, X als Durchmesser) und nur `G0/G1/G33`. Bögen werden in kurze Geraden zerlegt, damit es mit dem Durchmessermodus keine Missverständnisse gibt.
- Werkzeug vor der Drehmitte (zum Bediener): X+ zeigt von der Drehachse weg.

## Werkzeuge einmessen und korrigieren

- **Einmessen** (Reiter Steuerung > „Werkzeuge einmessen“): Mit dem Bezugswerkzeug wie gewohnt Z0 und X setzen. Jedes andere Werkzeug einsetzen, dieselbe Stirnfläche ankratzen > „Z übernehmen“, einen bekannten Ø ankratzen > „X übernehmen“. Die Werte gelten je Werkzeugplatz (T-Nummer) für alle Projekte.
- Beim Senden an die Maschine und beim G-Code-Export werden die Korrekturen eingerechnet. Ein eingemessenes Werkzeug muss nach dem Wechsel nicht neu angekratzt werden. Vorschau und Simulation zeigen das Programm ohne Korrekturen.
- **Nachmessen & korrigieren** (CAM, Schritt wählen, rechts): Soll-Ø (aus der Zeichnung wählbar) und Ist-Ø bzw. Soll/Ist-Länge eintragen > „Korrektur übernehmen“. Die Verschleißkorrektur des Werkzeugs gilt ab dem nächsten Programmstart.

## Pausen

- Werkzeugwechsel hält immer an. Der eingebaute Sender zeigt an, welches Werkzeug kommt und ob es eingemessen ist. In den Maschinendaten lässt sich der Wechsel als M0-Pause mit Text ausgeben (für ioSender, UGS & Co.).
- Schritt **„Pause / Halt“** mit Hinweistext (Messen, Rändeln, Reitstock …) und bei jedem Schritt „Danach anhalten (z. B. zum Messen)“. Die Spindel geht aus, das Werkzeug fährt frei, weiter mit „Weiter“.

## Weiteres

- **Werkstoff** (Rohteil): Baustahl (S235/S355), Automatenstahl, Vergütungsstahl, Edelstahl, Alu, Messing, Kunststoff usw. oder ein eigener Werkstoff (unter „…“).
- **Schnittwerte je Werkstoff** (Werkzeugbibliothek): Jedes Werkzeug hat eine Tabelle mit vc, f und ap pro Werkstoff. Chiply nimmt automatisch die Zeile zum Werkstoff des Rohteils. Fehlt sie, kommt eine **rote Meldung** und der Export ist gesperrt. „Fehlende aus Faktoren vorschlagen“ füllt sie mit Richtwerten.
- **Bohrtiefe automatisch**: Bei einer Durchgangsbohrung wird bis kurz über die Trennlinie bzw. durch gebohrt, bei einer Sacklochbohrung bis zum Grund. Mit „automatisch“ aus kann man die Tiefe selbst eingeben.
- **Hinweise ignorieren**: Gelbe Hinweise (z. B. Bohrtiefe) haben einen Knopf „Ignorieren“. Ignorierte Hinweise lassen sich wieder einblenden.
- **Gesamtbreite** bei Bohrstangen und Innengewindemeißeln: Ist sie größer als die Bohrung (minus 0,5 mm Luft), gibt es eine Fehlermeldung, weil das Werkzeug nicht hineinpasst.
- **Werkzeugdarstellung** mit Halter, Wendeplatte und Spannschraube in der Werkzeugbibliothek, in der CAM-Ansicht und in der Simulation.
- **Werkzeug-Editor** mit Reitern wie im CAM-Programm: Allgemein, Wendeplatte, Halter (bzw. Bohrstange) und Schnittdaten. Rechts siehst du Draufsicht und Seitenansicht der Platte sowie das ganze Werkzeug mit Maßen auf einem Raster.
  - **ISO-Bezeichnung eintippen** und auf „Übernehmen“ klicken. Platten: `CNMG 120408`, `VCMT 160404`, `DCMT 11T304`, `RCMT 10T3M0`, Gewindeplatten `16ER 1.5 ISO`, `16IR AG60`. Halter: `PCLNR 2020K12`, `SVJBR 2020K16`. Bohrstangen: `S20S-SCLCR09`. Form, Größe, Dicke, Freiwinkel, Eckenradius, Einstellwinkel, Ausführung, Schaftmaße und Länge werden übernommen.
- **Spindelleistung** (geschätzt): Pc = vc · ap · f · kc / 60 000, geteilt durch den Wirkungsgrad.
  - kc steht beim Werkstoff, Motorleistung und Wirkungsgrad in den Maschinendaten.
  - Jeder Schritt zeigt seine Leistung unter Schnittdaten. Ist sie zu hoch, kommt ein Hinweis mit der möglichen Zustellung.
  - Die Simulation zeigt den Verlauf aus dem tatsächlich abgetragenen Volumen und die Spitze im Programm.
- **Drehzahl aus vc**: Die Drehzahl wird immer aus der Schnittgeschwindigkeit am Rohteil-Ø berechnet. Dicke Rohteile laufen deshalb automatisch langsamer.
- **Drehzahl folgt dem Ø** (Vorgabe bei Drehen, Stechen und Freistich): Vor jedem Schnitt wird die Drehzahl an den aktuellen Durchmesser angepasst, damit vc gleich bleibt. Der Vorschub in mm/min wird mitgerechnet, sodass mm/U gleich bleibt. Abschalten geht beim Schritt unter Schnittdaten. Mit „G96“ in den Maschinendaten übernimmt das die Steuerung.
- Die **Leistungsanzeige** der Simulation rechnet mit einem genauen Höhenfeld statt mit einem Raster. Deshalb springt sie nicht mehr.
- **Kurze Rückzüge beim Schruppen**: Zwischen den Schnitten fährt der Meißel nur knapp über das noch vorhandene Material, nicht jedes Mal bis zum Rohteil-Ø.
- **STEP aus Onshape**: Gedrehte Splines werden als B-Spline-Fläche gespeichert und jetzt als echte Kurve übernommen.
- **Kanten brechen** (Rohteil): Alle scharfen Außenkanten bekommen eine 45°-Fase (Standard 0,3 mm).
- **Kegelige Gewinde** NPT und R (1:16) oder eigener Kegel. Die Fläche wird zum Kegel, das Gewinde wird als G33 mit X und Z ausgegeben. Vorher in der Luft testen, ob die Steuerung das kann.
- **Automatisch speichern** alle 30 s in die geöffnete Projektdatei und zusätzlich als Sicherung (Datei > „Automatisch gespeichertes Projekt öffnen“).

## Grenzen

- STEP: Getestet mit Dateien aus OpenCASCADE (analytisch, Spline-Rotation, reine NURBS). Andere CAD-Programme schreiben teils anders. Falls eine Datei nicht klappt, erscheint ein Fenster mit dem Grund; die Datei bitte an Claude schicken.
- Kein Hinterschnitt-Drehen mit Spezialwerkzeugen, kein Y-/C-Achsen-Fräsen.
- Der Sender wurde gegen einen **simulierten** grbl-Controller getestet, nicht an einer echten Maschine. Erste Programme deshalb mit Abstand testen und die Hand am Not-Halt haben.

Tests: `cargo test --release` (STEP-Import, Profilfläche, Kollisionsprüfung aller Werkzeugwege).

## Neu (25.11. abends)

- **Bohrtiefe automatisch**: Der Bohrer geht nur so tief, wie die Bohrung im Teil mindestens seinen Ø hat, und die Bohrerspitze bleibt in der Bohrung. Die Anzeige zeigt beide Tiefen, z. B. „23 mm (Spitze bis 26 mm)“. Mit „Spitze darf über den Grund“ bohrt er mit vollem Ø bis zum Grund, damit eine Bohrstange einen flachen Grund ganz ausdrehen kann.
- **Auswahlrahmen in der Skizze**: Mit gedrückter Maustaste einen Rahmen ziehen.
  - Nach rechts gezogen: Nur was ganz im Rahmen liegt, wird ausgewählt.
  - Nach links gezogen: Alles, was der Rahmen berührt, wird ausgewählt.
  - Umschalt + Klick nimmt Elemente dazu oder weg. Entf löscht die Auswahl. Einen ausgewählten Punkt ziehen verschiebt alle ausgewählten Punkte.
- **Abstand zweier Linien bemaßen**: Bemaßung → erste Linie → zweite parallele Linie. Dieselbe Linie nochmal oder ein Klick ins Leere ergibt wie bisher die Länge.
- **Override in der Steuerung**: Regler und Knöpfe für Vorschub und Drehzahl (10–200 %, ±1/±10, 100 %) sowie Eilgang 25/50/100 % – wirken sofort über die grblHAL-Echtzeitbefehle.

## Drehen und Fräsen in einem Programm (Arbeitstitel „SpanCAM“)

Ganz oben schaltest du wie in Fusion zwischen den Arbeitsbereichen um:
- **◎ DREHEN**: alles von Chiply.
- **▦ FRÄSEN**: das bisherige FräsCAM mit DXF, Kontur innen und außen, Tasche, Bohren, Gravur, Gewindefräsen, Haltestegen und Simulation.

Projekte bleiben getrennt: `.dcam` für Drehen, `.fcam` für Fräsen. Eine `.fcam`-Datei öffnet sich direkt im Bereich Fräsen.

**G-Code für Estlcam** (Fräsen → Einstellungen → Steuerprogramm „Estlcam“): Das Programm schreibt nur G00–G03 mit einem G-Wort je Zeile, Bögen mit I/J und Vollkreise als zwei Halbkreise. Dazu kommen M00/M03/M05/M06, jedes M-Wort in einer eigenen Zeile. Verweilzeiten fallen weg, die Spindel-Hochlaufzeit stellst du in Estlcam ein. Zum Ausprobieren gibt es `Testdateien/estlcam_lufttest.nc`. Z0 dafür ca. 20 mm über dem Tisch setzen, das Programm läuft komplett in der Luft.

**Fräsen sieht jetzt aus wie Drehen.** Oben ist das Ribbon mit großen Symbolen in den Gruppen Zeichnung, Auswahl, Fräsen, Bohren/Gewinde, Ansicht und Programm. Links steht der Bearbeitungsbaum mit Symbol, Werkzeug und Laufzeit, Entf löscht den gewählten Schritt. Rechts sind die Einstellungen des Schritts. Die Werkzeugbibliothek ist ein eigenes Fenster mit Liste und Zeichnung des Fräsers, die Einstellungen ebenfalls.

**Fräs-Skizze:** Im Fräsen oben „Skizze“ anklicken. Es öffnet sich derselbe Skizzen-Editor wie beim Drehen, nur ohne Drehachse und zusätzlich mit Kreis und Rechteck. Rundungen und Fasen werden mit übernommen. Mit „In CAM übernehmen“ wird jede geschlossene Kontur und jeder Kreis eine Fräskontur, offene Linienzüge eignen sich zum Gravieren. Bearbeitungen bleiben erhalten, wenn du die Skizze später änderst.

**Umzeichnen:** Geladene Konturen (DXF, STEP) lassen sich als Skizze öffnen: „Zeichnen“ › „Umzeichnen“, Rechtsklick auf eine Kontur › „In der Skizze umzeichnen“ oder auf der Seite „Skizze“ die Karte „Frästeil umzeichnen“. Sind Konturen gewählt, kommen nur diese in die Skizze, sonst alle. „In CAM übernehmen“ ersetzt die alten Konturen, die Bearbeitungen bleiben daran. Bei sehr großen Zeichnungen vorher die Konturen wählen, um die es geht.

**Bemaßung wie in Onshape/Fusion** (Drehen und Fräsen): „Bemaßung“ wählen, ein oder zwei Elemente anklicken, ins Leere klicken, Wert tippen (auch `40/2` oder `10+2,5`), Enter. Was angeklickt werden kann: Punkt, Linie, Kreis, Bogen, Nullpunkt (blauer Kreis) und die Achsen.
- Linie allein = Länge, Kreis allein = Ø, Bogen allein = Radius, beim Drehen Punkt allein = Ø.
- Punkt + Punkt: Maus über/unter den Punkten = waagrechter Abstand, links/rechts = senkrechter Abstand, schräg daneben = direkter Abstand. Die Vorschau zeigt vor dem Klick, welches Maß entsteht.
- Punkt + Nullpunkt oder Achse = X-/Y-Lage (Drehen: Z-Abstand oder Ø).
- Punkt + Linie = Abstand senkrecht zur Linie. Linie + Linie = Abstand (parallel) oder Winkel.
- Ein vorhandenes Maß anklicken öffnet es zum Ändern.

**Skizzen-Menü** in Arbeitsreihenfolge: Zeichnen (Auswahl, Linie, Rechteck, Kreis) → Ändern (Bogen, Rundung/Fase) → Beziehungen → Bemaßung. Rechteck und Kreis zeigen nach dem ersten Klick eine Vorschau mit Maßen.

**Simulation beim Fräsen** ist aufgebaut wie beim Drehen: oben Abspielen, Tempo und Zeitleiste, links die Achsanzeige (X, Y, Z, Vorschub, Spindel, Werkzeug, Bearbeitung, Satz), rechts der G-Code mit der aktuellen Zeile.

**Drehen – Verbesserungen (26.11. abends):**
- Bohrer: Die Simulation zeigt die Bohrerspitze mit ihrem Spitzenwinkel (Kegel im Bohrungsgrund).
- Bohrstange: Sie zieht nicht mehr über die Mitte zurück. Ihr Rücken würde sonst an die gegenüberliegende Bohrungswand stoßen. Zum Zurückziehen fährt sie mittig in die Bohrung und gerade heraus. Am Bohrungsgrund schlichtet sie nur so weit zur Mitte, wie sie Platz hat. Ein Hinweis nennt dann den erreichten Ø.
- Freistich + Schlichten: Ein Freistich, der in der Liste vor dem Schlichten steht, wird beim Schlichten mitgenommen. Neue Freistiche werden automatisch vor das Schlichten gesetzt.
- Innen-Freistich mit der Bohrstange: Radial eingestochen (Stechdrehen), danach wird der Grund vom Gewindeende zum Bund geschlichtet.
- Gewinde: Neben dem Anlaufweg ist jetzt auch der **Auslaufweg** einstellbar (automatisch oder von Hand, z. B. bei kurzem Freistich).
- Einstich von Hand: Breite, Ø im Grund und Lage werden beim Einstellen farbig im Teil angezeigt.
- Simulation: Ein Klick auf eine G-Code-Zeile springt an diese Stelle (Drehen und Fräsen).
- Schlichten, Reiter „Bereich“: „über die Trennlinie hinaus“ (zusammen mit „bis Länge“) und „Flächen ausnehmen“. Damit lässt sich eine Fläche, die von der Trennlinie geteilt würde, in einer Aufspannung ausnehmen und in der anderen in einem Zug schlichten. Die Ausspannlänge passt sich an.
- Schlichten außen, „Erweitert“: **max. Schnitttiefe** (Standard 1 mm). Wo der Schruppmeißel nicht hinkam, wird in Stufen parallel zur Kontur vorgeschlichtet.
- **Mehrere Flächen wählen:** Mit Strg (oder Umschalt) + Klick im Teil werden mehrere Flächen orange markiert. „+ N gewählte Flächen ausnehmen“ übernimmt sie in einem Schritt. „Flächen ausnehmen“ gibt es jetzt auch beim **Schruppen außen**: Dort bleibt das Material stehen, und der Schruppmeißel fährt darüber.

**Fräsen – Strategien wie in Estlcam** (rechts beim Schritt, Bereich „Strategie“):
- **Räumstrategie** bei Taschen: *Konturparallel* (Bahnen parallel zum Rand, von innen nach außen) oder *Zeilen (Zick-Zack)* mit frei wählbarem Zeilenwinkel. Bei Zeilen fährt das Werkzeug am Ende jeder Ebene einmal am Rand entlang. Dazu kommt die **Bahnüberlappung** in % vom Werkzeug-Ø.
- **Eintauchen:** senkrecht, Rampe (Winkel) oder bei Taschen **Helix** (Steigung und Helix-Ø in % vom Werkzeug). Passt die Helix nirgends hin, wird automatisch mit einer Rampe eingetaucht.
- **Wirbelfräsen (trochoidal)** bei Kontur außen/innen und „Auf Linie“: Das Werkzeug fährt kleine Kreise und schiebt sich dabei vorwärts. So entsteht eine breite Nut in voller Tiefe, und es ist immer nur wenig Schneide im Eingriff. Einstellbar sind Nutbreite und Vorschub je Kreis. Ohne eigene Zustellung wird die ganze Schneidenlänge in einem Durchgang genutzt. Bei „Auf Linie“ liegt die Nut mittig auf der Linie, offene Enden werden rund ausgefräst.
- **Schlichtbahn:** Erst wird mit einer Schlichtzugabe geschruppt. Danach wird die Wand in voller Tiefe in einem Durchgang geschlichtet, so tief die Schneide reicht.
- **Innenecken freistellen** („Dogbone“): In Innenecken fährt das Werkzeug bis in die Ecke, damit eckige Gegenstücke hineinpassen, z. B. bei Holzverbindungen.
- **Startpunkt:** „setzen“ anklicken und auf die Kontur klicken. Der Punkt rastet auf die Kontur ein und wird grün markiert. „auto“ setzt ihn zurück.
- **Haltestege rechteckig oder dreieckig (3D):** Bei dreieckigen Stegen fährt das Werkzeug schräg über den Steg.
- **Reihenfolge automatisch** (links über der Liste): Gravuren → Bohrungen → Gewinde innen → Taschen → Innenkonturen → Außengewinde → Außenkonturen. Die Außenkontur kommt zuletzt, damit das Teil bis zum Schluss fest ist. Innerhalb einer Gruppe wird nach Werkzeug sortiert.
- Beispiel: `Testdateien/fraesteil_strategien.fcam`.

**Weitere Fräsoperationen und Räumstrategien (wie Estlcam):**
- **Kreistasche** (Gruppe Bohren/Gewinde): für Löcher, die größer als der Fräser sind. Kleine Löcher (bis etwa 1,5 × Fräser-Ø) entstehen in einer durchgehenden Helix bis zum Grund. Größere werden je Ebene per Helix in der Mitte und dann in Kreisbahnen nach außen gefräst. Optional mit Schlichtbahn. Das ist schneller und schonender als Kontur innen + Tasche.
- **Fase** (Gruppe Fräsen): mit dem Fasenfräser oder Gravierstichel. Du trägst die Fasenbreite ein. Lage und Tiefe rechnet das Programm aus Spitzenwinkel und Spitzen-Ø. Außenkonturen werden außen angefast, Löcher und Taschen innen. „Spitze tiefer“ (Standard 0,2 mm) sorgt für eine saubere Kante. In der Werkzeugliste neuer Projekte steht ein Fasenfräser 90° als T10.
- Neue Räumstrategien bei Taschen:
  - **Zeilen einseitig:** Alle Zeilen laufen in derselben Richtung, also nur Gleich- oder nur Gegenlauf. Dazwischen hebt der Fräser kurz ab.
  - **Wirbelfräsen (trochoidal):** konturparallele Gänge aus kleinen Kreisen. Es arbeitet in der ganzen Schneidenlänge, mit wenig Umschlingung. Gut für Alu, Stahl und tiefe Taschen.
- **Restmaterial** (bei Taschen): Erst räumst du die Tasche mit einem großen Fräser. Dann wählst du bei einer zweiten Tasche mit kleinem Fräser „Restmaterial: nur was T… stehen ließ“. Der kleine Fräser fährt dann nur in die Ecken und engen Stellen.
- Zwischen Bahnen in einer Tasche hebt der Fräser nur noch kurz über die vorige Ebene ab statt ganz auf Sicherheitshöhe (wo keine Wand im Weg ist).

**Nullpunkt setzen (Drehen und Fräsen):** Knopf „Nullpunkt“ im Menüband.
- **Fräsen:** Standard ist **links vorne** am Teil (Rahmen um alle Konturen), Z0 an der Oberkante.
  - Im Fenster wählst du eine von 9 Lagen am Teil (Ecken, Kantenmitten, Mitte) per Klick, „wie Zeichnung“ (Ursprung der DXF/Skizze) oder „Punkt anklicken“. Der Punkt rastet auf Ecken und Kreismitten ein, z. B. die Mitte einer Bohrung.
  - Z0 kann auch an die Unterkante (Tisch/Opferplatte) gelegt werden, mit Materialstärke (0 = tiefste Bearbeitung).
  - Der Nullpunkt wird in der Ansicht mit dem Nullpunkt-Symbol und den Achsen gezeigt.
  - G-Code, Simulation (Achsanzeige), Koordinaten unten rechts, Startpunkte und die Arbeitsbereich-Prüfung beziehen sich darauf. Die Zeichnung selbst wird dabei nicht verschoben, Skizzenmaße zum Ursprung bleiben gültig.
- **Drehen:** Standard ist Z0 an der rechten Stirnfläche des Fertigteils, wie bisher. Wählbar sind auch die Stirnfläche des Rohteils (vor dem Plandrehen angekratzt), die Stirnseite der Futterbacken oder ein freier Abstand. Das gilt für beide Aufspannungen, jeweils von der eigenen Stirnfläche aus. X0 bleibt immer die Drehachse (X = Durchmesser). Einstellbar auch im Bereich „Rohteil · Aufspannungen · Futter“.

**Hell/Dunkel:** ganz oben rechts **⚙ Einstellungen → Ansicht → Hell / Dunkel**. Die Wahl gilt für Drehen und Fräsen und bleibt für den nächsten Start gespeichert. Im hellen Modus werden alle Farben umgerechnet: Flächen hell, Schrift dunkel, farbige Bahnen und Maße etwas dunkler, damit sie lesbar bleiben.

**Ecken räumen (Steckverbindungen):** bei Kontur innen/außen und Tasche, Haken bei „Ecken räumen“. Damit stört der Fräsradius in Innenecken nicht mehr. Es gibt vier Arten:
- **diagonal** (Dogbone): kleinste Ausbuchtung, in beiden Wänden.
- **seitlich in X** oder **seitlich in Y** (T-Bone): Die Ausbuchtung liegt nur in den Wänden quer zu dieser Richtung, wie im Bild mit den runden Freistichen an den Enden.
- **entlang der längeren Kante:** Die langen Seiten bleiben gerade.

**Grenzen im Werkzeug** (Werkzeugbibliothek → Reiter „Grenzen“): max. Eintauchwinkel (z. B. Planfräser 10°, Bohrer 90°), max. Zustellung, max. Vorschub und max. Drehzahl. Beim Berechnen werden alle Schritte auf diese Werte begrenzt, und es gibt einen Hinweis. Ein Tippfehler wie 30 mm Zustellung wird so abgefangen. Ein Schritt mit „senkrecht“ taucht bei einem Werkzeug mit z. B. 10° mit Rampe bzw. Helix ein. „Typische Werte vorschlagen“ trägt den Eintauchwinkel nach Werkzeugart ein und als Zustellung höchstens die Schneidenlänge. Rechts im Schritt steht gleich, was begrenzt wird.

**Werkzeugliste für alle Projekte** (wie in Estlcam): Jede Änderung in der Werkzeugbibliothek wird sofort gespeichert. Beim Öffnen eines Projekts werden Werkzeuge aus der Liste ergänzt, die im Projekt fehlen. Neu angelegte Fräser sind dadurch auch nach dem Öffnen eines anderen Projekts auswählbar. Eine schon vergebene Werkzeugnummer lässt sich nicht noch einmal vergeben. Beim Umnummerieren gehen die Schritte mit auf die neue Nummer.

**Arbeitsbereich der Fräse** (Einstellungen): Verfahrweg X/Y/Z und optional die Lage des Werkstück-Nullpunkts (ab linker und vorderer Kante). Der Bereich wird gestrichelt in der Ansicht gezeigt, rot wenn das Programm nicht passt. Dazu kommt ein Hinweis, z. B. „ragt 6 mm rechts (X+) hinaus“. Geprüft werden alle Bahnen samt Werkzeugradius und der Z-Weg. Blockiert wird nichts. Die Einstellung gilt für alle Projekte (Datei `maschine.json` neben `werkzeuge.json`).

**3D beim Fräsen:** Bohrungen und Wände sind jetzt rund statt treppig. Das Werkstück speichert die genaue Lage der Schnittkante, und die 3D-Ansicht setzt die Wände genau dorthin. Oben bei 3D gibt es **Feinheit** (grob/mittel/fein/sehr fein). Sie gilt für die 3D-Ansicht und die Simulation. „Fein“ zeigt kleine Gravuren genauer, braucht aber mehr Rechenzeit.

**Drehen – Einstich nach ausgenommener Fläche:** Einstiche (von Hand und automatisch) und Freistiche mit dem Stechmeißel richten sich nach dem Material, das wirklich noch da ist. Wurde eine Fläche beim Schruppen ausgenommen, fährt der Stechmeißel über dem Rohteil-Ø an und sticht von dort aus ein, statt im Eilgang ins Material zu fahren.

**Fräser-Werkzeugbibliothek** (oben „Werkzeuge“). Jedes Werkzeug lässt sich selbst zusammenstellen, in drei Reitern:
- **Werkzeug:** Nummer, Name und Typ. Zur Wahl stehen Schaftfräser, Kugelfräser, Torusfräser, Planfräser, Bohrer, Gravierstichel (V), Fasenfräser/Senker und Gewindefräser. Dazu Schneidstoff und eine Notiz, z. B. Hersteller oder Bestellnummer.
- **Geometrie:** Schneiden-Ø, Zähne, Schneidenlänge, Schaft-Ø und Ausspannlänge (0 = automatisch). Je nach Typ kommen Eckenradius, Spitzenwinkel, Spitzen-Ø oder Zahnreihen dazu.
- **Schnittdaten:** Mit vc und fz rechnet das Programm Drehzahl und Vorschub selbst aus (Drehzahl begrenzt auf 24 000 U/min). Mit 0 trägst du sie fest ein. „Richtwerte für …“ füllt vc, fz und Zustellung für Holz, MDF, Kunststoff, Alu, Messing, Stahl oder Edelstahl ein, passend zum Ø. HSS bekommt etwa 35 % der VHM-Schnittgeschwindigkeit. Die Richtwerte sind ein Startpunkt, kein Ersatz für die Herstellerangaben.
- Rechts siehst du eine bemaßte Zeichnung (Schneide gold, Schaft grau) und eine drehbare 3D-Ansicht des Werkzeugs.

**3D-Ansicht verfeinert:** Die Darstellung läuft jetzt über die Grafikkarte, mit Tiefenpuffer und Licht.
- **Feinheit** (oben bei 3D): 32 bis 512 Segmente. Damit sind Zylinder wirklich rund.
- Gewinde werden als echte Gewindegänge in Türkis gezeigt, beim Drehen im Teil und in der Simulation, sobald sie geschnitten sind.
- Werkzeuge sind 3D-Körper. Drehen: Wendeplatte mit Halter, Bohrer mit Spitze. Fräsen: Schneide, Schaft, Kugel- oder Eckenradius und Kegelspitze.
- Die Fräs-Simulation zeigt das Höhenfeld als geschlossenes Netz. Beim Eintauchen entsteht ein sauberes Loch statt der früheren Zacken.

**2D / 3D:** Oben neben „Steuerung“ schaltest du zwischen Zeichnung und 3D-Ansicht um, beim Drehen und beim Fräsen. Mit der linken Maustaste drehst du, mit rechts oder der Mitte verschiebst du, mit dem Rad zoomst du.
- Drehen: Das Teil wird als Rotationskörper mit Futter und Backen gezeigt, die Werkzeugwege liegen in der senkrechten Mittelebene. „Halbschnitt“ schneidet die vordere Hälfte weg, dann sind Bohrungen und Innenkonturen sichtbar. Die Simulation läuft auch in 3D (grau = Fertigteil, braun = Restmaterial).
- Fräsen: Das Werkstück wird so gezeigt, wie es nach allen Bearbeitungen aussieht, schon beim Programmieren. „Bahnen“ blendet die Fräsbahnen ein oder aus.

**Taschen mit Inseln:** Bei der Tasche „Insel“ einschalten und die Konturen anklicken, die stehen bleiben sollen. Ohne „Insel“ wird alles innerhalb der Kontur ausgeräumt.

**Beispielteile:** Im Ordner `Testdateien` liegen mehrere Dreh- und Frästeile zum Testen. Was jedes Teil prüft, steht in `Testdateien/LIESMICH.txt`.

Geplant: STEP-Frästeile aus Onshape, Schriften für Gravuren, Gravur links/rechts der Linie.

