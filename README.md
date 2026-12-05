# RepoMaker

Kleine Tauri-2-App für Windows: zeigt alle Ordner in `D:\Projects` an und veröffentlicht einen
ausgewählten Ordner mit einem Klick als GitHub-Repository.

## Was beim Klick auf „Auf GitHub veröffentlichen“ passiert

1. `git init -b main` – nur falls der Ordner noch kein Git-Repo ist
2. `.gitignore` für pnpm-/Node-Projekte anlegen; existiert schon eine, werden nur fehlende Einträge ergänzt
3. optional `pnpm init`, falls keine `package.json` vorhanden ist
4. `git add -A` und `git commit -m "<Nachricht>"`
5. `gh repo create <name> --private|--public --source=. --remote=origin --push`
   (gibt es schon einen Remote `origin`, wird stattdessen nur `git push -u origin HEAD` ausgeführt)

Alle Befehle und ihre Ausgaben erscheinen im Protokoll unten rechts.

## Voraussetzungen (einmalig)

```powershell
winget install Git.Git GitHub.cli
gh auth login                       # GitHub-Konto verbinden
git config --global user.name  "Dein Name"
git config --global user.email "du@example.com"
```

Für die Entwicklung zusätzlich: [Rust](https://rustup.rs), Node.js, pnpm und die
[Tauri-Voraussetzungen](https://tauri.app/start/prerequisites/) (MSVC Build Tools, WebView2).

Die Statusleiste oben rechts zeigt, ob git, gh (inkl. Login), Git-Identität und pnpm gefunden wurden.

## Starten / Bauen

```powershell
pnpm install
pnpm tauri dev      # Entwicklung
pnpm tauri build    # Installer unter src-tauri\target\release\bundle\
```

Der Stammordner (Standard `D:\Projects`) lässt sich oben in der App ändern und wird gespeichert.

## Aufbau

- `src-tauri/src/lib.rs` – Tauri-Commands `list_folders`, `check_tools`, `publish`
- `src-tauri/src/runner.rs` – Prozessaufrufe (unter Windows ohne Konsolenfenster)
- `src-tauri/src/gitignore.rs` – `.gitignore`-Vorlage
- `src/main.ts`, `index.html`, `src/styles.css` – Oberfläche (Vanilla TS + Vite)
