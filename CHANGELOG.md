# Versionen

Der Abschnitt zur aktuellen Version erscheint auf GitHub und in Chiply unter „Was ist neu?“.

## 0.19.1 (28.12.2026)

- **Behoben: Estlcam andocken.** Der Reiter „Maschine“ blieb leer und das Estlcam-Fenster kam nie hinein.
- Das Estlcam-Fenster schließt jetzt ohne Lücke an die Fläche an und bleibt vorne, wenn du in Chiply klickst.

## 0.19.0 (28.12.2026)

- **Layout selbst einrichten:** Gruppen im Menüband mit der Maus verschieben. Baum und Einstellungen am Griff oben auf die andere Seite ziehen, an der Kante breiter oder schmäler machen. Zurücksetzen geht unter „Ansicht“.
- **Menü links** zum Ausklappen: Startseite, Fräsen, Drehen, Laser, Werkzeugliste, Sicherung und Einstellungen.
- **Sicherung mit allem:** Werkzeuge, Maschinen, Werkstoffe, Laser-Materialien, Layout und die Projekte aus allen offenen Tabs. Nach dem Wiederherstellen startet Chiply neu und öffnet die Projekte wieder, auch auf einem neuen Rechner.
- **Automatische Sicherung** beim Beenden, wenn sich etwas geändert hat. Gibt es OneDrive, liegt sie dort, sonst in Dokumente. Ordner ändern oder abschalten: Einstellungen › Sicherung.
- **Behoben:** Wiederhergestellte Daten konnten beim Neustart gleich wieder überschrieben werden. Gesichert und nach einem Update geöffnet wurde nur das Projekt im sichtbaren Tab.
- **Estlcam im Reiter „Maschine“ (Fräsen):** Das Estlcam-CNC-Fenster liegt genau in diesem Reiter und wandert mit. Estlcam bleibt ein eigenes Programm und läuft weiter, wenn Chiply geschlossen wird. Noch in Erprobung. Umschalten auf den eingebauten Sender mit „Chiply (grblHAL)“.
- **Laser, Nullpunkt im Kamerabild:** Punkt anklicken, alle Teile wandern dorthin. „Schief ausrichten“: Ecke und einen zweiten Punkt auf der Kante anklicken, Teile und G-Code drehen sich mit. „Rahmen abfahren“ folgt der schrägen Lage.
- **Laser, Live-Bild** der Webcam im Reiter „Maschine“, auch ohne Einmessen.
- **Laser, Spiegel einstellen:** Schritt für Schritt mit Bild. Der Kopf fährt an die Prüfstellen, dort löst du einen Puls aus.
- **Laser freigeben und Testpuls** stehen jetzt oben im Reiter „Maschine“.
- Weiterhin gilt: Der Laser-Bereich ist noch nicht an einem echten Laser getestet. Mit kleiner Leistung und einem Reststück anfangen.

## 0.18.0 (28.12.2026)

- **Neue Oberfläche:** Oben stehen große Reiter (Datei, Skizze, CAM, Simulation, Maschine, Ansicht), darunter die Knöpfe in benannten Gruppen. Links zeigt ein Baum das Teil und alle Bearbeitungen, rechts stehen Werkzeuge und Einstellungen der Auswahl. Die beiden alten Leisten links und die Leiste unten sind weg.
- **Baum:** Ziehen ändert die Reihenfolge, das Auge überspringt einen Schritt, Rechtsklick kopiert oder löscht. Beim Fräsen ist er nach Werkzeug geordnet, beim Drehen nach Aufspannung. Schritte lassen sich in die andere Aufspannung ziehen.
- **Startseite und Tabs:** Drehteile, Frästeile, Laseraufträge und Skizzen liegen als Tabs nebeneinander. „+“ legt etwas Neues an. Bei einer DXF fragt Chiply, ob gefräst, gedreht oder gelasert wird.
- **Neu: Laser.** Ausschneiden und Gravieren aus DXF, SVG und eigener Skizze, Fotos und Zeichnungen gravieren. Gedacht für CO2-Laser wie den K40 mit GRBL-Board, zum Beispiel MKS DLC32.
- **Laser, Material:** Liste mit Leistung und Geschwindigkeit je Material und Stärke, Testlaserung mit Raster zum Anklicken, Schnittfuge messen und ausgleichen.
- **Laser, Maschine:** direkt aus Chiply verbinden, Referenzfahrt, von Hand fahren, eigene G-Code-Befehle und Knöpfe, Rahmen abfahren, Testpuls, Brennpunkt-Test, Tempo und Leistung während des Laserns ändern. Optional motorischer Tisch, Wächter für Kühlwasser und Webcam von oben zum Ausrichten.
- **Noch nicht an einem echten Laser getestet.** Bitte mit kleiner Leistung und einem Reststück anfangen. STOPP in Chiply ersetzt keinen Not-Aus-Schalter.
- **Bild nachzeichnen (Fräsen):** PNG, JPG, BMP, GIF und WebP lassen sich wie eine Zeichnung öffnen, zum Beispiel vom iPad. Aus jedem Stiftstrich wird eine einzige Linie, nicht zwei Kanten. Kleine Lücken werden geschlossen.
- **Vorschau vor dem Übernehmen:** mit Zoom, Breite und Höhe in mm, Schwelle zwischen Hell und Dunkel, Glätten, Flecken und Lücken. Auf Wunsch nur der Außenrand oder gefüllte Flächen. Das Ergebnis lässt sich auch als DXF speichern.
- **Bleibt der Umriss offen,** kommt nur ein Hinweis. Die Linien lassen sich trotzdem übernehmen oder gleich in der Skizze öffnen und dort schließen.
- **Umzeichnen von Freihandformen:** Aus gezeichneten Bildern werden wenige Linien und Bögen statt hunderter kurzer Stücke.
- **Wichtig, behoben: Einstechen.** Der Stechmeißel konnte im Eilgang in einen dünnen Materialrest fahren, der am Rand eines Bereichs stehen geblieben war. Betroffen war das automatische Einstechen bei abgelängtem Rohteil. Programme mit diesem Schritt bitte neu erzeugen.
- **„G-Code automatisch“ beim Drehen** ist bei langen Teilen mit vielen Konturstücken viel schneller. Ein Teil mit 434 Stücken brauchte über eine halbe Stunde, jetzt rund drei Minuten auf zwei Prozessorkernen. Mit mehr Kernen geht es schneller.
- **Testbilder** liegen im Ordner Testdateien/Bilder.

## 0.17.1 (27.12.2026)

- **DXF mit altem Mac-Zeilenende** lassen sich jetzt öffnen. Bisher kam „Keine gültige DXF-Datei“, und das stand nur klein in der Statuszeile.
- **Öffnen:** Im Dateifenster sind gleich alle Dateien zu sehen, die Chiply lesen kann, ohne den Dateityp umzustellen. Beim Fräsen DXF, SVG, STEP, STL, Projekte und G-Code, beim Drehen STEP, DXF, Projekte und G-Code. Einzelne Typen lassen sich weiterhin auswählen.
- Lässt sich beim Fräsen eine Zeichnung nicht laden, erscheint ein Fenster mit dem Grund.

## 0.17.0 (27.12.2026)

- **Gewinde erkennen (Drehen):** Ist in der STEP ein Gewinde ausmodelliert, erkennt Chiply Durchmesser, Steigung und Flankenwinkel und schlägt zum Beispiel „M20 × 2,5“ vor. Ein Klick übernimmt es als richtiges Gewinde. Das geht mit einzelnen Rillen und mit echten Gewindegängen, außen und innen, auch links, mehrgängig und Trapez. In „G-Code automatisch“ ist es gleich angehakt.
- **STEP mit echten Gewindegängen** ließ sich beim Drehen bisher nicht öffnen, jetzt schon.
- **Umzeichnen (Fräsen):** Geladene Konturen aus DXF oder STEP als Skizze öffnen, mit echten Linien, Bögen, Rundungen und Kreisen. Zu finden unter „Zeichnen“ › „Umzeichnen“, im Rechtsklick-Menü und auf der Seite „Skizze“. Die Bearbeitungen bleiben danach an der geänderten Kontur.
- **Skizze:** Rundungen und Fasen werden so gezeichnet, wie sie gefräst oder gedreht werden. Große Skizzen reagieren flüssig.
- **Automatik beim Drehen:** Ein Innengewinde wird nur geplant, wenn die Bohrung vorher auf das Kernloch kommt. Sonst steht der Grund im Bericht.
- Behoben: Doppelt vorhandene Umrisse in STEP-Teilen wurden zweimal geladen.
- Behoben: Nach einer Fräs-Skizze konnte Strg+Z Teile davon ins Drehteil holen.

## 0.16.1 (27.12.2026)

- **Wirbelfräsen in Taschen:** Ein Bereich wird fertig geräumt, bevor es zum nächsten geht, und die Reste werden auf kurzem Weg abgefahren. An einer Tasche mit 63 Inseln sind die Leerwege von 16,2 auf 3,5 m gesunken.

## 0.16.0 (27.12.2026)

- **Wichtig, behoben: zu tiefe Zustellung.** Bei großen Taschen mit zackigem Umriss und beim 3D-Schruppen konnte auf einer Ebene ein ganzes Stück fehlen. Die nächste Ebene ging dort zwei- bis dreimal so tief ins Volle. Programme aus älteren Versionen mit 3D-Schruppen bitte neu erzeugen.
- **Gemeinsame Tabs:** Eine Leiste ganz oben für alles. Jeder Tab ist ein Frästeil, ein Drehteil oder eine Skizze. Offene Skizzen bleiben beim Wechseln liegen, wie sie sind.
- **3D-Ansicht zeigt das Original:** Bei Teilen aus STEP oder STL steht zuerst das echte Teil da. Oben zwischen „Original“ und „Gefräst“ umschalten.
- **Fortschritt beim Rechnen:** Prozent, welche Bearbeitung gerade läuft, und „Abbrechen“.
- **Inseln automatisch erkennen** bei der Tasche: Alle Konturen darin bleiben stehen, Kreise nicht (Bohrungen). Bei 3D-Teilen zählt, was im Modell wirklich stehen bleibt. Gilt eingeschaltet auch für jede neue Tasche.
- **Genauigkeit beim 3D-Schlichten:** grob, mittel, fein, sehr fein oder Bahnabstand in mm. Darunter steht, wie hoch die Rillen werden.
- **3D-Schlichten:** Zwischen den Bahnen hebt der Fräser nur noch so weit ab wie nötig. An einem großen Freiformfeld sind die Leerwege von 69 auf 29 m gesunken.
- **Gewicht:** Unter den Werkzeugen stehen Rohteil, Teil, Späne und Verschnitt, passend zum Material. Beim Fräsen und beim Drehen.
- **Simulation:** Mit „Bahnen“ lassen sich die Fräsbahnen ausblenden.
- **Große 3D-Teile:** Das Programm bleibt beim Öffnen und Ansehen bedienbar. Vorher stand es mehrere Sekunden still und ruckelte danach.
- **Drehen:** Ausspannung und Längen bis 20 m, vorher war bei 2 m Schluss.
- Sehr große STL-Dateien (über 80 MB) sind weiterhin langsam, Chiply weist beim Laden darauf hin. Die STEP vom selben Teil geht viel schneller.

## 0.15.0 (26.12.2026)

- **3D-Flächen fräsen:** Rundungen, Schrägen und Freiformen aus STEP oder STL. „3D Schruppen“ räumt Ebene für Ebene aus, „3D Schlichten“ fährt die Fläche mit dem Kugelfräser glatt ab, flache Bereiche in Zeilen, steile in Höhenlinien. Mit „Nur Reste“ holt ein kleinerer Fräser die engen Stellen.
- **Automatik mit 3D:** Wo Taschen und Bohrungen etwas stehen lassen, kommen 3D-Bahnen dazu.
- **Reliefs ohne ebene Oberseite:** Im 3D-Fenster lässt sich eine Fläche als Auflage wählen („liegt unten“).
- **Material wählen:** Unter der Werkzeugtabelle zwischen Holz, Kunststoff, Alu, Stahl und mehr umschalten. Jeder Fräser merkt sich seine Werte je Material, deine bisherigen bleiben als „eigene Werte“.
- **Große STEP-Dateien** laden viel schneller. Ein Teil mit 5600 Flächen hing bisher minutenlang.
- **Drehen:** STEP-Teile mit bauchiger Bohrung lassen sich öffnen („Profil konnte nicht geschlossen werden“).
- **Behoben:** Hatten mehrere Taschen genau denselben Außenrand, ging die Insel darin verloren und wurde weggefräst.
- **Behoben:** Bei sehr fein gezackten Umrissen aus 3D-Teilen konnte eine Bahn fehlen, zum Beispiel beim Planen.
- Noch langsam: Automatik mit 3D bei sehr großen Teilen mit vielen Freiformflächen.

## 0.14.0 (26.12.2026)

- **Haltestege direkt einstellbar:** Anzahl, Breite, Höhe und Form stehen rechts, sobald Haltestege eingeschaltet sind. Ebenso die Werte für Schlichten, Ecken räumen und Wirbeln und die Fräsrichtung bei Konturen.
- **Fenster rechts unten:** Höhe mit der Maus verstellbar, mit dem Pfeil einklappbar. Chiply merkt sich die Einstellung.
- **Teil für Teil fräsen:** Bei mehreren gleichen Teilen wählst du unten neben „Reihenfolge“ oder beim Verteilen auf der Platte, ob jedes Teil fertig gefräst wird, bevor das nächste kommt. Das gilt für Bearbeitungen, die nacheinander mit demselben Werkzeug laufen, zusätzliche Werkzeugwechsel gibt es dadurch nie.
- **Ausrichten auf der Platte:** Teile, die vorher übereinander lagen, wurden als ein Teil behandelt und blieben übereinander. Behoben. Außerdem werden jetzt alle langen Kanten als Drehlage probiert, und die Teile von links und von unten her gelegt; es gewinnt, was das größere Reststück lässt.
- **Ausrichten legt dichter:** neue Suche mit deutlich mehr Versuchen in gleicher Zeit. Teile werden auch so gedreht, dass Kante genau an Kante liegt.
- **Automatik, große Kreise:** Ein Kreis über Ø20 ohne passenden Bohrer wird eine Tasche oder, wenn er durchgeht, ein Durchbruch. Weite Durchbrüche werden nur umfahren und von Haltestegen gehalten.
- **Automatik, Zapfen in runden Taschen** bleiben stehen. Vorher wurden sie weggefräst.

## 0.13.0 (26.12.2026)

- **Oberfläche aufgeräumt, beim Fräsen und Drehen gleich:** Links steht, was man macht, in der Reihenfolge, in der man arbeitet. Rechts steht, was gewählt ist, mit allen Aktionen dazu. Unten nur der Ablauf, oben das ganze Projekt. Die schwebende Leiste unten ist weg, der Rechtsklick ist nur noch eine Abkürzung.
- **Tabs:** mehrere Projekte gleichzeitig offen, im Fräsen und im Drehen.
- **Dateien dazuladen:** mehrere DXF, SVG, STEP und STL auf einmal auswählen oder hineinziehen. Ist schon etwas da, fragt Chiply: dazuladen, neuer Tab oder ersetzen.
- **G-Code automatisch ohne 3D-Teil:** geht jetzt auch mit einer Zeichnung. Für jedes Loch und jede Tasche gibst du die Tiefe an, den Rest macht die Automatik. Der Knopf „Automatik“ steht links.
- **3D-Teil in Zeichnung umwandeln:** Linien auf allen Ebenen kommen mit, auch Ränder von Fasen, Senkungen und Rundungen. Orange Linien zeigen vorher, was übernommen wird.
- **Auf Platte verteilen:** Fräserdurchmesser wählbar, der Abstand richtet sich danach. Beim Ausrichten rücken Teile auch in Lücken anderer Teile, wenn der Fräser rundherum Platz hat. Es wird angezeigt, wie viele Bearbeitungen jede Kopie mitbekommt.
- **Bearbeitungen übertragen:** an einem Teil anlegen und mit einem Klick auf alle gleichen Teile übernehmen.
- **Warnung,** wenn der Fräser einer Außenkontur ins Nachbarteil schneiden würde.
- **Haltestege** sind gelb in der Zeichnung und lassen sich mit der Maus verschieben. Rechtsklick entfernt einen oder setzt einen neuen.
- **Runde Taschen schälen:** eine durchgehende Spirale bis zur Wand mit ganzem Kreis am Schluss, ohne Abheben.
- **Simulation großer Platten** rechnet so fein, dass auch kleine Fräser saubere Kanten zeigen.
- **Auswahl deutlicher:** Die gewählte Bearbeitung leuchtet, die anderen treten zurück. Auch der aktive Bereich links ist klar zu erkennen.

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
