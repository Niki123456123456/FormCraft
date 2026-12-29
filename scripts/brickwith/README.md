# Brickwith-Export

Benötigt Node.js ab Version 20 und curl. Im Projektverzeichnis ausführen.

```sh
npm ci --prefix scripts/brickwith
node scripts/brickwith/export-all.mjs
node scripts/brickwith/verify.mjs
```

Der Export liest den [Teilekatalog](https://www.brickwith.com/en/parts/all?orderKey=item_no&orderDirection=desc) und speichert jedes Modell einmal als `bricks/<Teilenummer>.glb`. Fehlt die LDraw-Nummer, dient der Brickwith-Artikelcode als Dateiname. Die Modelle verwenden Meter und ein einheitliches weißes Material. Die Kantenglättung entfällt bei Modellen mit mindestens 500 LDraw-Verweisen.

`catalog.json` enthält Teilenummern, Produktseiten, Modellquellen, Status und Fehler. Wenn einem Modell Geometrie fehlt, versucht das Skript die referenzierten Dateien aus der LDraw-Bibliothek zu ergänzen. Es bevorzugt offizielle Dateien und dokumentiert zusätzliche Quellen unter `dependencies` sowie in den GLB-Metadaten. Falls der Download mit HTTP 404 scheitert oder die MPD nur auf eine externe Datei verweist, sucht das Skript nach der LDraw-Nummer aus dem Katalog. Für die Pumpe 19482 verwendet es die eingefahrene Variante 19482-f1. Bei 11010 stellt die Bibliothek einen einzelnen Ring bereit. Die GLBs übernehmen die Autoren- und Lizenzangaben aus den Quelldateien.

Ein erneuter Aufruf überspringt vorhandene GLBs und versucht fehlende erneut. Mit `--rebuild` werden auch vorhandene Katalogmodelle aus den zwischengespeicherten Quelldateien neu erzeugt. Die Zwischendateien liegen in `scripts/brickwith/.cache/`.

Der Export meldet einen Fehlerstatus, wenn einzelne Artikel fehlen. Die Prüfung lädt alle GLBs aus dem Katalog erneut und zählt fehlende oder ungültige Dateien. Für den einzelnen Pin 3673 steht weiterhin `node scripts/brickwith/export.mjs` zur Verfügung.

## Stückpreise

Im Katalog ist `price` der niedrigste Stückpreis über alle Farbvarianten und `maxPrice` der höchste. Beide Werte sind in Euro angegeben (`currency` ist `EUR`). Das Skript verwendet den USD/EUR-Kurs aus dem Brickwith-Katalog und rundet wie der Shop auf volle Cent ab. Bei einem einheitlichen Preis sind beide Werte gleich. Mit `node scripts/brickwith/update-prices.mjs` lassen sich die Preise der vorhandenen Artikel ohne erneuten Modellexport aktualisieren.

## Viele fehlende Modelle lokal ergänzen

Nach dem ersten Export können die [offizielle Bibliothek](https://library.ldraw.org/library/updates/complete.zip) und die [inoffizielle Bibliothek](https://library.ldraw.org/library/unofficial/ldrawunf.zip) als `.cache/complete.zip` und `.cache/ldrawunf.zip` neben den Skripten abgelegt werden. Mit Python ab 3.9 lassen sich die benötigten Dateien aus beiden Archiven einlesen. Diese Befehle im Projektverzeichnis bearbeiten nur fehlgeschlagene Artikel mit LDraw-Nummer und verwenden keine Netzwerkverbindung.

```sh
python3 scripts/brickwith/cache-ldraw.py
node scripts/brickwith/export-all.mjs --from-cache
node scripts/brickwith/verify.mjs
```

## Anschlusspunkte

Der Generator verwendet Python mit NumPy, die MPD-Dateien des Exports, beide LDraw-ZIP-Archive in `.cache` und das [ZIP der LDCad Shadow Library](https://github.com/RolandMelkert/LDCadShadowLibrary/archive/9b1131fb1991f8c0bfc072325e4e12f6271aba35.zip). Aus dem FormCraft-Verzeichnis ausführen.

```sh
python3 scripts/brickwith/connectors.py ../BrickLib/bricks /pfad/zur/shadow.zip /tmp/bricklib-export
```

Der Befehl erzeugt `/tmp/bricklib-export/catalog.json` und aktualisiert den lokalen Stand in `assets/bricklib/connectors.json`. Prüfe vor dem Übernehmen die Anschlusspunkte neuer Modelle. In BrickLib gehören der erzeugte Katalog sowie `assets/bricklib/stud-types.json` und `assets/bricklib/connections.json` zusammen in den Ordner `bricks`. Die Typdatei enthält den Herkunfts- und Lizenzhinweis zu den Anschlussdaten.
