---
lang: de
title: Datenschutzerklärung
description: Informationen zur Datenverarbeitung auf openbikecomputer.com.
---

# Datenschutzerklärung

Englische Übersetzung: [Privacy notice](../privacy/).

## 1. Verantwortlicher

Verantwortlicher im Sinne des Art. 4 Nr. 7 DSGVO ist:

<address>
  Timo Hüser<br>
  Scharnhorststraße 32<br>
  79331 Teningen<br>
  Deutschland<br>
  E-Mail: <a href="mailto:openbikecomputer@proton.me">openbikecomputer@proton.me</a>
</address>

## 2. Überblick

Die Startseite, Dokumentation und der Blog sind statische Seiten. Sie setzen keine
Cookies ein und verwenden keine Analysedienste, Zählpixel, Werbung, extern geladenen
Schriftarten, Social-Media-Plugins oder Fehler-Tracker. Beim Abruf entstehen lediglich
die für die Auslieferung und Sicherheit erforderlichen Verbindungsdaten beim Hoster. Die
Kontaktseite sendet ihr Formular erst beim Klick auf „Send“ (Abschnitt 11).

Der Routenplaner unter `/plan/` lädt zusätzlich Kartenkacheln und Kartendaten, prüft
nach dem Anschluss eines Geräts auf neue Firmware und verarbeitet ausgewählte Dateien
sowie Gerätedaten lokal im Browser. Er sendet Suchanfragen und Routen an einen eigenen
Server. Einzelheiten stehen in den Abschnitten 6 bis 9.

## 3. Hosting bei Cloudflare

Die Website wird von einem **Cloudflare Worker** der Cloudflare, Inc., 101 Townsend St., San
Francisco, CA 94107, USA (Abschnitt 4), ausgeliefert. Der Worker sendet nur die Dateien der
Website.

Beim Seitenabruf erhält Cloudflare die IP-Adresse, die angefragte Datei und die übrigen Daten,
die der Browser überträgt, etwa die Browserkennung (User-Agent).

Zweck ist die technische Bereitstellung sowie die Sicherheit und Stabilität der
Website. Rechtsgrundlage ist Art. 6 Abs. 1 lit. f DSGVO; das berechtigte Interesse liegt
in einem funktionsfähigen und gegen Angriffe geschützten Webangebot. Ohne Übermittlung
der IP-Adresse kann die Website nicht abgerufen werden.

Der Worker schreibt keine Zugriffsdaten: Seine Protokolle und Traces bei Cloudflare sind
ausgeschaltet. Der Verantwortliche wertet keine Zugriffsprotokolle von Cloudflare aus und erhält
keine Besucherauswertungen.

## 4. Übermittlungen in die USA

Cloudflare, Inc. hat ihren Sitz in den USA und ist nach dem
**EU-U.S. Data Privacy Framework** zertifiziert. Für zertifizierte Unternehmen hat die
Europäische Kommission ein angemessenes Datenschutzniveau festgestellt. Soweit die in
dieser Erklärung beschriebenen Daten in die USA übermittelt werden, beruht dies auf
Art. 45 Abs. 1 DSGVO. Die Zertifizierung kann über die
[Teilnehmerliste des Data Privacy Framework](https://www.dataprivacyframework.gov/list)
geprüft werden. Fällt der Angemessenheitsbeschluss weg, gelten die Standardvertragsklauseln
nach Art. 46 Abs. 2 lit. c DSGVO aus der Datenverarbeitungsvereinbarung von Cloudflare. Für die
Fotos von Wikimedia Commons gilt Abschnitt 7.3.

## 5. Verschlüsselung

Die Website wird ausschließlich über TLS-verschlüsselte Verbindungen (HTTPS)
ausgeliefert.

## 6. Verbindungen für die Gerätekarte

Bei den folgenden Abrufen wird die IP-Adresse an den jeweiligen Server übertragen.
Das ist technisch erforderlich, damit der Server die angeforderten Daten an den
Browser zurücksenden kann. Rechtsgrundlage ist jeweils Art. 6 Abs. 1 lit. f DSGVO.

### 6.1 Kartenkacheln

Die Seite für den Kartenbereich im Routenplaner lädt Teile von Kartendateien von
`maps.openbikecomputer.com`. Cloudflare erhält die IP-Adresse, die angefragte Datei und
den Bytebereich. Daraus kann Cloudflare den Kartenausschnitt erkennen.
Die Streckendaten selbst werden nicht übertragen. Schriften und Symbole der Karte kommen
vom selben Host. Die aktive Version liest der Routenplaner aus dem Katalog auf
`maps.openbikecomputer.com` (Abschnitt 6.3). Die Kacheln laden beim Öffnen
einer Karte. Das berechtigte Interesse liegt in der Anzeige der Karte für die Regionsauswahl
und die Ansicht von Strecken oder aufgezeichneten Fahrten.

### 6.2 Prüfung auf neue Firmware

Nach dem Anschluss eines OpenBikeComputer ruft der Routenplaner einmalig die aktuelle
Firmware-Beschreibung unter `updates.openbikecomputer.com` ab. Die Auslieferung erfolgt
über **Cloudflare R2** der Cloudflare, Inc., 101 Townsend St., San Francisco,
CA 94107, USA. Nach Betätigung von „Update“ auf der Seite „Device“ lädt der Routenplaner
auch das Aktualisierungspaket von der Adresse, die die Firmware-Beschreibung nennt. Für die
aktuellen Versionen ist das derselbe Host. Zum Schutz vor Missbrauch zählt Cloudflare die
Anfragen jeder IP-Adresse und speichert eine gesperrte Anfrage wie in Abschnitt 7.1.

Die Anfrage enthält weder Seriennummer noch installierte Firmware-Version. Der
Vergleich findet lokal im Browser statt. Ohne angeschlossenes Gerät wird die Datei
nicht abgerufen. Das berechtigte Interesse liegt darin, auf verfügbare, insbesondere
sicherheitsrelevante Aktualisierungen hinzuweisen.

### 6.3 Kartendaten über Cloudflare R2

Die Kataloge, Vorschauen, Zellverzeichnisse und Kartenzellen werden unter
`maps.openbikecomputer.com` ebenfalls über Cloudflare R2 ausgeliefert. Der Planerkatalog
nennt die aktive Version. Er wird beim Öffnen einer Seite des Routenplaners geladen, die
eine Karte oder das Gerät zeigt. Der Gerätekatalog wird beim Öffnen der Seite für den
Kartenbereich geladen und wenn die Seite „Device“ eine wartende Karte zeigt oder sendet;
weitere Dateien werden entsprechend der Auswahl angefordert. Aus den angefragten Zellen
kann Cloudflare den ungefähren gewählten Kartenbereich erkennen.

Derselbe Host liefert das Bild der Seite „Home“ des Routenplaners sowie die Titelbilder
ausgeschilderter Routen auf der Seite „Explore“ und auf der Seite einer ausgeschilderten
Route. Das Bild der Seite „Home“ wird beim Öffnen dieser Seite geladen. Ein Titelbild wird
für eine Route geladen, die eine Liste oder eine Seite zeigt. Aus den Titelbildern kann
Cloudflare das ungefähre Gebiet dieser Routen erkennen.

Der verwendete R2-Bucket besitzt **keine EU-Jurisdiktionsbeschränkung**. Cloudflare
wird damit keine ausschließlich auf die EU begrenzte Speicherung oder Verarbeitung
vorgegeben. Für Übermittlungen in die USA gilt Abschnitt 4.

Der Verantwortliche hat für R2 **kein Logpush** aktiviert, exportiert oder analysiert
also keine R2-Zugriffsprotokolle. In R2 nutzt er nur zusammengefasste Betriebsmetriken
wie Anzahl und Datenmenge der Anfragen. **Network Error Logging** ist ebenfalls
deaktiviert; der Browser sendet keine entsprechenden Fehlerberichte an Cloudflare.
Unabhängig davon kann Cloudflare technische Daten in dem Umfang verarbeiten, der für
Auslieferung, Sicherheit und Betrieb des Dienstes erforderlich ist.

Das berechtigte Interesse liegt darin, die unabhängig aktualisierten und für eine
Einbindung in die Website zu großen Kartendaten bereitzustellen.

## 7. Routenplaner

Der Routenplaner unter `/plan/` ist eine eigene Anwendung. Für die Routenplanung
verbindet er sich mit `releases.openbikecomputer.com` (Abschnitt 7.1) sowie
`maps.openbikecomputer.com` für die Karten, die Kataloge und die Bilder (Abschnitt 6.3). Rechtsgrundlage ist Art. 6 Abs. 1 lit. f DSGVO; das
berechtigte Interesse liegt in der Bereitstellung des angefragten Planers. Beim Standort gilt
Abschnitt 7.2. Mit `commons.wikimedia.org` und `upload.wikimedia.org` verbindet sich der
Planer erst, nachdem ein Foto angefordert wurde (Abschnitt 7.3).

### 7.1 Kacheln, Suche und Routenberechnung

**Kartenkacheln.** Karten- und Geländekacheln, Schriften und Symbole der Karte, die
Kartenebenen, die Dateien der 3D-Ansicht TrailView und die Dateien der ausgeschilderten
Routen kommen von `maps.openbikecomputer.com` über Cloudflare R2 (Abschnitt 4). Cloudflare erhält
die IP-Adresse, die angefragte Datei und bei Teildownloads den Bytebereich und kann daraus den Kartenausschnitt erkennen. Um
einen Punkt nach dem nächsten Ort zu benennen, lädt der Routenplaner auch die Kartenkacheln
im Umkreis von 3 km um den Punkt und liest daraus die Namen der Orte. Das geschieht für den höchsten
Punkt jedes Anstiegs einer geöffneten Route oder Fahrt, für den Start einer Fahrt und für
einen Start oder ein Ziel, das auf der Karte gesetzt wird. Eine solche Kachel deckt ein
Gebiet von 10 bis 20 km ab.

Der Verantwortliche wertet keine Zugriffsprotokolle von Cloudflare aus. Zum
Schutz vor Missbrauch zählt Cloudflare die Anfragen jeder IP-Adresse an
`maps.openbikecomputer.com` für bis zu 60 Sekunden. Zu einer
Anfrage, die Cloudflare sperrt, speichert Cloudflare die IP-Adresse, die angefragte Adresse, die
Browserkennung, das Land und das Netz der IP-Adresse 31 Tage lang in einem
Sicherheitsprotokoll, das der Verantwortliche einsehen kann.

**Suche und Routenberechnung.** Suche und Routenberechnung laufen auf einem eigenen
Server unter `releases.openbikecomputer.com`. Der Server steht bei der **Contabo GmbH**,
Aschauer Straße 32a, 81549 München, Deutschland, als Auftragsverarbeiter nach Art. 28
DSGVO. Außer im Fall des nächsten Absatzes findet keine Übermittlung in ein Drittland statt.
Der Server ruft keine externen Such- oder Routingdienste auf.

Solange ein Angriff den Server überlastet, kann der Verantwortliche die Verbindungen zu
`releases.openbikecomputer.com` über Cloudflare (Abschnitt 4) leiten, die als
Auftragsverarbeiter nach Art. 28 DSGVO tätig ist, und schaltet das nach dem Angriff wieder ab.
Cloudflare erhält dann jede der unten genannten Anfragen mit ihrem Inhalt und der IP-Adresse,
auch den Standort nach Abschnitt 7.2, gibt sie an den Server weiter, gibt die Antwort zurück und
zählt die Anfragen jeder IP-Adresse und speichert eine gesperrte Anfrage wie bei den
Kartenkacheln. Für die Übermittlung in die USA gilt Abschnitt 4. Das berechtigte Interesse liegt darin, den Planer während des
Angriffs verfügbar zu halten.

Der Server erhält:

- für Ortsvorschläge im Routenplaner nach einer kurzen Eingabepause den Text des
  möglichen Ortsnamens oder der Adresse und die nach außen auf Hundertstelgrad
  gerundeten Grenzen des sichtbaren Kartenausschnitts. Die geplante Route, Reisedaten,
  der Gerätestandort und frühere Suchanfragen werden dabei nicht mitgesendet.
  Kategorien schlägt der Routenplaner direkt im Browser vor.
- bei der Suche den eingegebenen Text, einen Kartenausschnitt, das Startdatum und die
  geplante Route mit Wegpunkten, Tagesetappen und Bezeichnungen. Der Kartenausschnitt ist
  die sichtbare Karte, auf der Seite „Home“ das Gebiet der neuesten Route. Die Suchfelder
  der Seiten „Home“, „Routes“ und „Explore“ senden den Text schon während der Eingabe. Auf
  Wunsch kommt der Standort nach Abschnitt 7.2 hinzu.
- ohne Suchfeld: Der Routenplaner fragt die Suche nach dem Namen eines gesetzten Punkts,
  nach den Einzelheiten eines Ortes, dessen Infofenster geöffnet wird, und nach
  Übernachtungsorten entlang einer geplanten Route über mehrere Tage. Jede Anfrage enthält
  die Position dieses Punkts oder Ortes oder die geplante Route.
- bei der Routenberechnung die Wegpunkte und das Profil. Wird eine GPX-Datei importiert und
  „Plan it on roads“ gewählt, die Positionen der Linie der Datei (Abschnitt 9).
- bei jeder Anfrage die IP-Adresse.

Die Anwendung führt kein Protokoll der Anfragen. Damit jeder Client einen fairen Anteil am
Server erhält, ordnet sie die wartenden Anfragen im Arbeitsspeicher nach IP-Adresse, solange
sie warten. Dafür zählt sie im Arbeitsspeicher auch, wie lange die Anfragen jeder IP-Adresse den
Server genutzt haben, und vergisst die Zeit einer Anfrage eine Minute nach ihrem Ende. Der
Webserver Caddy führt kein Zugriffsprotokoll. Drei Fälle schreiben in das
Systemprotokoll, jeweils ohne IP-Adresse. Wenn ein Dienst hinter Caddy nicht antwortet, zum
Beispiel bei einer Aktualisierung, schreibt Caddy Zeitpunkt und Fehlermeldung, ohne
angefragte Adresse. Scheitert ein Dienst an einer Anfrage, schreibt er den Fehler. Liest die
Suche einen Satz als eine Anfrage, die sie nicht unterstützt, schreibt sie die aus dem Satz
gelesenen Teile, etwa den Namen eines Ortes. Das Systemprotokoll löscht seine Einträge nach
sieben Tagen.

### 7.2 Standort

Die Standortfunktion des Browsers wird nur ausgelöst, wenn die Nutzerin oder der Nutzer
den eigenen Standort anfordert und der Browser nachfragt. Im Planer ist das eine Suche, die
den Standort braucht, etwa „Near me“, oder eine Route zu einem Ort, solange der Plan keinen
Start hat. Auf der Seite „Explore“ ist das „My location“ als Start. Das ist die Einwilligung
nach Art. 6 Abs. 1 lit. a DSGVO und § 25 Abs. 1 TDDDG. Die Einwilligung kann jederzeit durch
die Browsereinstellung für Standortfreigaben mit Wirkung für die Zukunft widerrufen werden.

Im Planer wird der Standort mit jeder Suche der nächsten fünf Minuten an den Server nach
Abschnitt 7.1 gesendet, um Ergebnisse in der Nähe zu ordnen oder vom Standort aus zu routen.
Er wird nicht gespeichert.

Auf der Seite „Explore“ wird der Standort zum Startpunkt der Suche. Er wird nicht an den
Server nach Abschnitt 7.1 gesendet. Die Routendateien rund um den Startpunkt lädt der
Routenplaner von `maps.openbikecomputer.com` (Abschnitt 7.1), sodass Cloudflare das
ungefähre Gebiet erkennen kann. Der Startpunkt bleibt mit den letzten Suchen in diesem
Browser (Abschnitt 8) und in der Adresse der Seite, bis er entfernt wird.

### 7.3 Fotos von Orten

Das Infofenster eines Ortes kann ein Foto von Wikimedia Commons anbieten. Der Routenplaner
lädt das Foto erst nach einem Klick auf „Show photo“ im Infofenster oder nachdem dort
„Always show photos“ gewählt wurde. Vorher wird nichts an Wikimedia gesendet.

Wird ein Foto geladen, fragt der Routenplaner bei `commons.wikimedia.org` nach, ob das Foto
unverändert ist. Die Anfrage enthält die Seitennummer des Fotos auf Wikimedia Commons. Ist
das Foto unverändert, lädt der Browser es von `upload.wikimedia.org`, mit dem Dateinamen des
Fotos in der Adresse. Beide Server betreibt die Wikimedia Foundation, Inc., 1 Sansome Street,
Suite 1895, San Francisco, CA 94104, USA. Sie erhalten die IP-Adresse, die angefragte Adresse
und die üblichen Anfragedaten des Browsers, etwa die Browserkennung (User-Agent). Die
Wikimedia Foundation entscheidet selbst, wie sie diese Daten verwendet. Es gilt die
[Datenschutzrichtlinie der Wikimedia Foundation](https://foundation.wikimedia.org/wiki/Policy:Privacy_policy).

Rechtsgrundlage ist die Einwilligung (Art. 6 Abs. 1 lit. a DSGVO). Für diese Übermittlung in
die USA stützt sich der Verantwortliche auf keinen Angemessenheitsbeschluss und auf keine
geeigneten Garantien. Die Übermittlung beruht auf der ausdrücklichen Einwilligung nach
Art. 49 Abs. 1 lit. a DSGVO. Das Risiko besteht darin, dass Behörden in den USA nach dem
dortigen Recht auf die Daten zugreifen können und dass Betroffenenrechte dort nicht so
durchgesetzt werden können wie in der Europäischen Union.

„Show photo“ gilt für ein Foto. „Always show photos“ gilt für jedes Foto bis zum Widerruf:
In der Zeile „Place photos“ auf der Seite „Settings“ des Routenplaners „Ask first“ wählen.
Danach fragt der Planer wieder vor jedem Foto. Abschnitt 8 nennt, wo die Wahl gespeichert
wird.

## 8. Speicherung auf dem Endgerät

Der Hell-Dunkel-Schalter der Website sowie die Zeile „Look“ auf
der Seite „Settings“ des Routenplaners speichern die gewählte Darstellung lokal unter
`obc-theme` in `localStorage`. Ohne Auswahl gilt die Browsereinstellung. Der
Wert wird nicht an einen Server gesendet. Er bleibt gespeichert, bis die Websitedaten
im Browser gelöscht werden.

Die Webanwendung verwendet lokalen Gerätespeicher. Der Routenplaner nutzt
`localStorage`, `sessionStorage`, die Browser-Datenbank *IndexedDB*, das *Origin Private File System*
(OPFS) und den *Cache Storage* des Browsers. Diese Daten bleiben auf dem verwendeten Gerät, außer
wenn die Tabelle unten angibt, dass sie den Browser verlassen.

| Daten | Zweck und Dauer |
| --- | --- |
| Selbst gespeicherte Skins mit Namen und Farben | Nur nach Betätigung von „Save“ im Farbeditor der Seite für den Kartenbereich; bis zur Löschung über die vorhandene Löschfunktion oder durch Löschen der Website-Daten. |
| Daten der 3D-Ansicht TrailView (Cache Storage `trailview-*`): Geländezellen, Hausdaten und Stempel, die TrailView aus den Kartenkacheln berechnet, die Geländekacheln, die es herunterlädt, sowie die Dateien der Bäume, Pflanzen, Tiere und kleinen Objekte, die es mit der Website herunterlädt | Gespeichert, wenn TrailView eine Region darstellt, auch für das Titelbild einer Route oder Fahrt, damit TrailView sie bei einem späteren Besuch nicht erneut berechnet oder herunterlädt. Jede Art hat eine Größengrenze, zusammen 296 MiB; darüber werden die am längsten nicht genutzten Einträge gelöscht. Die Daten einer anderen Kartenversion oder einer anderen Version von TrailView werden gelöscht, wenn TrailView seinen Speicher öffnet; die Geländekacheln und die Dateien der Modelle bleiben, bis die Größengrenze sie löscht. Bis dahin oder bis zum Löschen der Website-Daten. |
| Kartenzellen und Arbeitsdateien im OPFS | Für große Karten während Download und Zusammensetzen erforderlich. Die Zellen und die zusammengesetzte Karte werden nach dem Lauf gelöscht. Sortierdateien werden am Laufende entfernt; Dateien eines abgebrochenen Laufs spätestens beim Beginn des nächsten Laufs. |
| Bibliothek des Routenplaners (IndexedDB `obc-library`): Routen, nicht gespeicherte Änderungen einer Route, Fahrten mit ihren Dateien und Fotos sowie Titelbilder | Der Routenplaner speichert eine Route, wenn „Save“ gewählt wird, und eine Fahrt beim Hinzufügen, damit die Bibliothek in diesem Browser bleibt. Nicht gespeicherte Änderungen einer Route behält er als Entwurf in diesem Browser, bis die Route gespeichert, ihre Änderungen verworfen oder die Route gelöscht wird; auch das Speichern derselben Route in einem anderen Tab löscht den Entwurf. Eine Sicherungsdatei enthält keine Entwürfe. Im `sessionStorage` unter `obc-draft` behält ein Tab die Kennung der Route, deren Entwurf er schreibt, damit ein Neuladen die Änderungen fortsetzt; der Browser löscht sie mit dem Tab. Zu einem Foto, das einer Fahrt hinzugefügt wird, speichert er eine verkleinerte Kopie mit der Aufnahmezeit oder, wenn die Zeit keinen Ort auf der Fahrt ergibt, mit dem GPS-Ort des Fotos; die Originaldatei speichert er nicht. Eine selbst gespeicherte Sicherungsdatei enthält diese Kopien. Gespeichert bis zum Löschen, bis „Delete all“ auf der Seite „Settings“ gewählt wird oder bis die Website-Daten gelöscht werden. Zu jeder Route und Fahrt, die von einem Gerät kam oder an eines ging, speichert die Bibliothek auch die Kennung der Speicherkarte des Geräts. Sie speichert außerdem, welche Route geöffnet ist, den für das Gerät gewählten Kartenbereich und was die Synchronisation noch senden oder löschen muss. Sie verlässt den Browser nur in einer selbst gespeicherten Sicherungsdatei, als Anfrage nach den Abschnitten 7.1 und 9 und bei der Synchronisation: Der Routenplaner sendet Routen über USB an das verbundene Gerät (Abschnitt 9), und bevor er eine Route sendet, sendet er ihre Wegpunkte an die Routenberechnung nach Abschnitt 7.1. |
| Gemerktes Gerät (`obc-device`): Seriennummer des Geräts, Kennung seiner Speicherkarte, Zeitpunkt der letzten Synchronisation, Name, Objektkennung und Bereich der Karte auf der Speicherkarte, Kennungen und Versionen der Farben (Kartenstile) einer von diesem Browser gesendeten Karte, Anzahl der Routen und belegte Bytes auf der Speicherkarte, Größe und freier Platz der Speicherkarte, Anzahl der am selben Tag übernommenen Fahrten sowie die Kennungen der Fahrten auf dem Gerät, die die Bibliothek nicht übernimmt | Erst nach Betätigung von „Connect“ auf der Seite „Device“, damit die Synchronisation bei einem späteren Besuch mit diesem Gerät arbeitet. Jede Synchronisation aktualisiert die Angaben. Gespeichert, bis „Connect“ mit einem anderen Gerät betätigt wird oder eine Synchronisation eine andere Speicherkarte findet, die sie ersetzt, oder bis die Website-Daten gelöscht werden. „Delete all“ auf der Seite „Settings“ löscht sie nicht. |
| Fahrten auf einem Rollentrainer (IndexedDB `obc-indoor`): jede Fahrt mit ihrer Datei, die Zeit, Ort auf der Route, Geschwindigkeit, Leistung, Trittfrequenz und mit einem Herzfrequenzsensor die Herzfrequenz enthält; ein Bild der 3D-Ansicht am Ende der Fahrt und Titelbilder; sowie eine Kopie jeder gefahrenen Route | Der Routenplaner speichert die Kopie, wenn eine Route für eine Fahrt auf dem Trainer geöffnet wird, und die Fahrt, während sie läuft, damit sie bei einem späteren Besuch weitergehen kann. Eine Fahrt von weniger als 20 Sekunden speichert er nicht. Eine Fahrt bleibt gespeichert, bis sie gelöscht wird. Die Kopie einer Route bleibt, wenn die Route oder ihre Fahrten gelöscht werden. „Delete all“ auf der Seite „Settings“ und das Löschen der Website-Daten löschen die Fahrten und die Kopien. Sie gehen nicht in eine Sicherungsdatei ein. Den Browser verlassen sie nur als Anfrage nach Abschnitt 7.1: Wird eine Route für eine Fahrt geöffnet, gehen ihre Wegpunkte an die Routenberechnung. |
| Einstellungen der Fahrten auf einem Rollentrainer (`obc-ride-mass`, `obc-ride-workout`): das eigene Gewicht mit Rad und Gepäck sowie das gewählte Training mit seiner Dauer, seinen Werten und der Angabe, ob ein Fahrer vorausfährt | Erst nach einer Änderung, damit die nächste Fahrt mit ihnen beginnt; bis zur nächsten Änderung oder zum Löschen der Website-Daten. „Delete all“ auf der Seite „Settings“ löscht sie nicht. Sie werden nicht an einen Server gesendet und gehen nicht in eine Sicherungsdatei ein. |
| Einstellungen des Routenplaners (`obc-settings`): Einheiten, maximale Herzfrequenz, Schwellenleistung und ob Fotos von Orten ohne Nachfrage geladen werden (Abschnitt 7.3) | Damit die gewählten Einstellungen bei einem späteren Besuch erhalten bleiben. Die Synchronisation schreibt auch die maximale Herzfrequenz und die Schwellenleistung, die eine Fahrt vom Gerät mitbringt, wenn kein Wert gesetzt ist oder der gesetzte Wert älter als die Fahrt ist; bis zur nächsten Änderung oder zum Löschen der Website-Daten. Die Werte gehen in eine selbst gespeicherte Sicherungsdatei ein. |
| Orte der Planerkarte (`obc-planner-places`): die Arten von Orten, die die Karte zeigt, und die hervorgehobene Art | Erst nach einer Änderung einer Art oder der Hervorhebung im Bedienelement für die Arten von Orten auf der Planerkarte, damit die Karte bei einem späteren Besuch dieselben Orte zeigt; bis zur nächsten Änderung oder zum Löschen der Website-Daten. Sie gehen nicht in eine Sicherungsdatei ein. |
| Suchen der Seite „Explore“ (`explore-day-query`, `explore-searches`): die letzte Suche und die letzten drei ausgeführten Suchen, jeweils mit Tag, Startpunkt, Anreisearten, Länge, Anstieg, Form, Schwierigkeit und Wünschen. Der Startpunkt kann der eigene Standort sein (Abschnitt 7.2) | Die letzte Suche wird beim Öffnen der Seite „Explore“ und bei jeder Änderung gespeichert, damit die Seite bei einem späteren Besuch mit ihr öffnet. Eine ausgeführte Suche wird gespeichert, damit das Suchfeld sie wieder anbietet; bis eine neuere Suche sie ersetzt oder bis zum Löschen der Website-Daten. „Delete all“ auf der Seite „Settings“ löscht sie nicht. Sie werden nicht an einen Server gesendet und gehen nicht in eine Sicherungsdatei ein. |

Das kurzfristige Speichern und Auslesen der Arbeitsdaten, das Speichern der Bibliothek
des Routenplaners, der Fahrten auf einem Rollentrainer, des gemerkten Geräts, der
TrailView-Daten, der Suchen der Seite „Explore“ und gewählter Einstellungen sowie das Speichern eines vom
Nutzer ausdrücklich gesicherten Skins sind für die
jeweils angeforderte Funktion erforderlich (§ 25 Abs. 2 Nr. 2 TDDDG). Für diese Vorgänge
ist keine Einwilligung erforderlich.

## 9. Lokale Verarbeitung von Dateien und Gerätedaten

Die Gerätedemo, die Umwandlung ausgewählter Routendateien und das Zusammensetzen der
Karte laufen lokal im Browser. Ausgewählte oder in das Fenster gezogene Dateien werden
nicht hochgeladen. Das gilt insbesondere für Routendateien und Fahrten, die Positionsdaten
enthalten. Nur diese Positionen daraus gehen an den Server nach Abschnitt 7.1:

- Wird eine GPX-Datei importiert und „Plan it on roads“ gewählt, gehen die Positionen ihrer
  Linie an die Routenberechnung. Sie enthalten keine Zeitangaben.
- Eine Route, die geplant oder geändert wird, wird auf dem Server berechnet.

Eine WebUSB-Verbindung entsteht erst, nachdem ein Gerät im Auswahldialog des Browsers
bestätigt wurde. Die Daten fließen unmittelbar zwischen Browser und Gerät.

Für eine Fahrt auf einem Rollentrainer verbindet sich der Browser über Bluetooth mit dem Trainer
und dem Herzfrequenzsensor, jeweils erst, nachdem das Gerät im Auswahldialog des Browsers
bestätigt wurde. Die Daten fließen unmittelbar zwischen Browser und diesen Geräten.

## 10. Externe Links

Links zum Quelltext-Repository, zu OpenStreetMap und zu technischen Referenzen werden
erst nach einem Klick aufgerufen. Es findet kein Vorabruf statt. Nach dem Anklicken gilt
die Datenschutzerklärung des jeweiligen Anbieters. Beiträge zu GitHub-Issues oder
Pull Requests können entsprechend den dortigen Einstellungen öffentlich sein.

## 11. Kontakt per E-Mail und Kontaktformular

Bei einer Nachricht an `openbikecomputer@proton.me` oder über das
[Kontaktformular](../contact/) werden Absenderadresse, Name, Inhalt und freiwillig
mitgeteilte Angaben zur Bearbeitung der Anfrage verarbeitet. Rechtsgrundlage ist Art. 6
Abs. 1 lit. f DSGVO; das berechtigte Interesse liegt in der Beantwortung von Anfragen. Soweit
eine Anfrage auf die Vorbereitung eines Vertrags gerichtet ist, gilt zusätzlich Art. 6 Abs. 1
lit. b DSGVO.

Das Postfach wird über **Proton Mail** der Proton AG, Route de la Galaise 32,
1228 Plan-les-Ouates, Genf, Schweiz, betrieben. Für die Schweiz besteht ein
Angemessenheitsbeschluss der Europäischen Kommission nach Art. 45 DSGVO. Ergänzend gilt
die [Datenschutzerklärung von Proton](https://proton.me/legal/privacy).

**Kontaktformular.** Beim Klick auf „Send“ sendet der Browser Name, E-Mail-Adresse und
Nachricht an `contact.openbikecomputer.com`. Das ist ein Cloudflare Worker der Cloudflare,
Inc. (Abschnitt 4), die als Auftragsverarbeiter nach Art. 28 DSGVO tätig ist. Cloudflare
erhält mit dem Formular die IP-Adresse. Der Worker prüft das Formular und lässt es von
Cloudflare als E-Mail an den Verantwortlichen senden. Cloudflare Email Routing leitet diese
E-Mail an ein **Gmail**-Postfach der Google Ireland Limited, Gordon House, Barrow Street,
Dublin 4, Irland, weiter. Google kann die Daten bei der Google LLC in den USA verarbeiten,
die nach dem EU-U.S. Data Privacy Framework zertifiziert ist (Abschnitt 4). Ergänzend gilt
die [Datenschutzerklärung von Google](https://policies.google.com/privacy). Der Worker
speichert nichts, und seine
Protokolle und Traces bei Cloudflare sind ausgeschaltet. Zum Schutz vor Missbrauch zählt
Cloudflare die Anfragen jeder IP-Adresse an `contact.openbikecomputer.com` für bis zu
60 Sekunden und speichert eine gesperrte Anfrage wie in Abschnitt 7.1. Das Formular setzt kein Cookie und speichert nichts auf dem Endgerät.

Offensichtlicher Spam wird unverzüglich gelöscht. Sonstige Nachrichten werden spätestens
sechs Monate nach abschließender Bearbeitung gelöscht, sofern keine gesetzlichen
Aufbewahrungspflichten oder die Geltendmachung, Ausübung oder Verteidigung von
Rechtsansprüchen eine längere Speicherung erfordern.

## 12. Rechte betroffener Personen

Soweit die gesetzlichen Voraussetzungen vorliegen, bestehen die Rechte auf Auskunft
(Art. 15 DSGVO), Berichtigung (Art. 16 DSGVO), Löschung (Art. 17 DSGVO), Einschränkung
der Verarbeitung (Art. 18 DSGVO) und Datenübertragbarkeit (Art. 20 DSGVO).

Bei Verarbeitungen auf Grundlage von Art. 6 Abs. 1 lit. f DSGVO besteht nach Art. 21
DSGVO das Recht, aus Gründen, die sich aus der besonderen Situation der betroffenen
Person ergeben, Widerspruch einzulegen. Eine formlose Nachricht an die in Abschnitt 1
genannte Adresse genügt.

Eine erteilte Einwilligung kann nach Art. 7 Abs. 3 DSGVO jederzeit mit Wirkung für die
Zukunft widerrufen werden. Die Rechtmäßigkeit der bisherigen Verarbeitung bleibt
unberührt.

Unabhängig davon besteht nach Art. 77 DSGVO das Recht, sich bei einer
Datenschutz-Aufsichtsbehörde zu beschweren, insbesondere am Aufenthaltsort, Arbeitsplatz
oder Ort des mutmaßlichen Verstoßes. Für den Verantwortlichen zuständig ist der
Landesbeauftragte für den Datenschutz und die Informationsfreiheit Baden-Württemberg,
Lautenschlagerstraße 20, 70173 Stuttgart.

## 13. Automatisierte Entscheidungen

Eine automatisierte Entscheidungsfindung einschließlich Profiling nach Art. 22 DSGVO
findet nicht statt.

## 14. Änderungen

Diese Erklärung wird angepasst, wenn sich die Website, ihre Anbieter oder die
beschriebenen Verarbeitungen ändern.

---

*Stand: 1. Januar 2027*
