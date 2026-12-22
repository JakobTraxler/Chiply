(SpanCAM - Lufttest fuer das Estlcam-Steuerprogramm)
(Z0 ca. 20 mm UEBER dem Tisch setzen - alles laeuft in der Luft bei Z+5 bis Z+10)
(Prueft: G00, G01, G02/G03 mit I/J, Halbkreise, M03 S, M06, M00, M05)
M03 S8000
G00 Z10
G00 X0 Y0
G01 Z5 F300
(Quadrat 40 x 40)
G01 X40 Y0 F800
G01 X40 Y40
G01 X0 Y40
G01 X0 Y0
(Kreis D20 um X20 Y20 als zwei Halbkreise im Uhrzeigersinn)
G00 Z10
G00 X10 Y20
G01 Z5 F300
G02 X30 Y20 I10 J0 F800
G02 X10 Y20 I-10 J0
(Helix: ein Halbkreis gegen den Uhrzeigersinn mit Z-Bewegung)
G03 X30 Y20 Z7 I10 J0
G00 Z10
(Werkzeugwechsel - Estlcam sollte hier anhalten)
M05
M06
M03 S8000
G00 X0 Y0
G01 Z5 F300
(Pause - Estlcam sollte hier anhalten, dann weiter)
M00
G01 X20 Y0 F800
G00 Z10
M05
