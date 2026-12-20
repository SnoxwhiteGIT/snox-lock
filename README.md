# snox-lock

Windows-Vollbild-Sperre mit Countdown, die der ESP32-Payload per PowerShell
nachgeladen wird. Legt topmost schwarze Overlays auf alle Monitore und zeigt
auf dem Primary die Restzeit `MM:SS` plus "Bildschirmzeit gesperrt".

## Bauen

```powershell
cd snox-lock
cargo build --release
```

Ergebnis: `target\release\snox-lock.exe` (~120 KB). Keine Signatur, keine
Abhaengigkeiten ausser `user32`/`gdi32` (schon auf jedem Windows).

## Release-Upload

1. GitHub-Repo `SnoxwhiteGIT/snox-lock` anlegen (kann leer bleiben, nur fuer
   Releases).
2. Neues Release mit Tag z.B. `v1` erstellen.
3. `target\release\snox-lock.exe` als Asset hochladen.

Die Payload laedt immer von
`releases/latest/download/snox-lock.exe`, also reicht beim Update ein neues
Release mit demselben Asset-Namen -- der ESP32 muss nicht neu geflasht werden.

## Avira / Defender

Unsignierte EXEs werden auf dem Kinder-PC fast sicher als Fund erkannt und
aus `%TEMP%` geloescht, bevor sie starten. Zwei Wege:

- Ausnahme fuer `%TEMP%\snox-lock.exe` in Avira setzen (Pfadregel reicht), oder
- EXE mit einem Code-Signing-Zertifikat signieren (z.B. ueber signtool) und
  dann im Release hochladen.

## Testen

```powershell
.\target\release\snox-lock.exe --minutes 1
```

Schwarze Overlays kommen sofort, 1 Minute Countdown, dann sauberer Exit.
Beendet sich selber -- kein Kill noetig. Nur Ctrl+Alt+Del geht durch
(SAS -- user-mode kann das nicht blocken).
