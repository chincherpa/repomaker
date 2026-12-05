mod gitignore;
mod runner;

use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter};

use gitignore::Kind;
use runner::{run, run_ok, Runner};

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct FolderInfo {
    name: String,
    path: String,
    is_git_repo: bool,
    has_remote: bool,
    has_package_json: bool,
    has_gitignore: bool,
    kinds: Vec<Kind>,
}

/// Listet alle direkten Unterordner von `root` auf (versteckte Ordner werden ausgelassen).
#[tauri::command]
fn list_folders(root: String) -> Result<Vec<FolderInfo>, String> {
    let root_path = PathBuf::from(&root);
    let entries = fs::read_dir(&root_path)
        .map_err(|e| format!("Ordner '{root}' kann nicht gelesen werden: {e}"))?;

    let mut folders: Vec<FolderInfo> = entries
        .filter_map(Result::ok)
        .filter(|e| e.file_type().map(|t| t.is_dir()).unwrap_or(false))
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().to_string();
            if name.starts_with('.') || name.starts_with('$') {
                return None;
            }
            let path = e.path();
            let is_git_repo = path.join(".git").exists();
            Some(FolderInfo {
                has_remote: is_git_repo && git_has_origin(&path),
                is_git_repo,
                has_package_json: path.join("package.json").is_file(),
                has_gitignore: path.join(".gitignore").is_file(),
                kinds: gitignore::detect(&path).kinds,
                path: path.to_string_lossy().to_string(),
                name,
            })
        })
        .collect();

    folders.sort_by_key(|f| f.name.to_lowercase());
    Ok(folders)
}

/// Liest .git/config direkt, damit das Auflisten schnell bleibt (kein git-Prozess pro Ordner).
fn git_has_origin(path: &Path) -> bool {
    fs::read_to_string(path.join(".git").join("config"))
        .map(|c| c.contains("[remote \"origin\"]"))
        .unwrap_or(false)
}

/// Erkennt Projekttypen anhand von Key-Files (Wurzel + direkte Unterordner).
#[tauri::command]
fn detect_project(path: String) -> gitignore::Detection {
    gitignore::detect(Path::new(&path))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct GitignorePreview {
    exists: bool,
    added: usize,
    content: String,
}

/// Zeigt, wie die .gitignore nach dem Veröffentlichen aussehen würde.
#[tauri::command]
fn preview_gitignore(path: String, kinds: Vec<Kind>) -> GitignorePreview {
    let dir = Path::new(&path);
    let template = gitignore::build(&kinds, &gitignore::detect(dir));
    let existing = fs::read_to_string(dir.join(".gitignore")).ok();
    let m = gitignore::merge(existing.as_deref(), &template);
    GitignorePreview { exists: existing.is_some(), added: m.added, content: m.content }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ToolStatus {
    git: Option<String>,
    gh: Option<String>,
    gh_user: Option<String>,
    pnpm: Option<String>,
    git_identity: Option<String>,
}

#[tauri::command]
async fn check_tools() -> ToolStatus {
    tauri::async_runtime::spawn_blocking(|| {
        let first_line = |s: String| s.lines().next().unwrap_or_default().trim().to_string();
        let cwd = std::env::temp_dir();

        let git = run_ok(&cwd, "git", &["--version"]).map(first_line);
        let gh = run_ok(&cwd, "gh", &["--version"]).map(first_line);
        let pnpm = run_ok(&cwd, "pnpm", &["--version"]).map(first_line);
        let gh_user = gh
            .as_ref()
            .and_then(|_| run_ok(&cwd, "gh", &["api", "user", "--jq", ".login"]))
            .map(first_line)
            .filter(|s| !s.is_empty());
        let git_identity = git.as_ref().and_then(|_| {
            let name = run_ok(&cwd, "git", &["config", "--global", "user.name"]).map(first_line)?;
            let email =
                run_ok(&cwd, "git", &["config", "--global", "user.email"]).map(first_line)?;
            (!name.is_empty() && !email.is_empty()).then(|| format!("{name} <{email}>"))
        });

        ToolStatus { git, gh, gh_user, pnpm, git_identity }
    })
    .await
    .unwrap_or(ToolStatus { git: None, gh: None, gh_user: None, pnpm: None, git_identity: None })
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PublishOptions {
    path: String,
    repo_name: String,
    description: String,
    private: bool,
    pnpm_init: bool,
    commit_message: String,
    kinds: Vec<Kind>,
}

#[derive(Clone, Serialize)]
struct LogLine {
    level: &'static str,
    message: String,
}

pub(crate) fn emit(app: &AppHandle, level: &'static str, message: impl Into<String>) {
    let _ = app.emit("publish-log", LogLine { level, message: message.into() });
}

/// Kompletter Ablauf: git init → .gitignore → (pnpm init) → Commit → GitHub-Repo anlegen → Push.
/// Gibt die URL des GitHub-Repos zurück.
#[tauri::command]
async fn publish(app: AppHandle, opts: PublishOptions) -> Result<String, String> {
    let app2 = app.clone();
    let result = tauri::async_runtime::spawn_blocking(move || publish_blocking(&app2, opts))
        .await
        .map_err(|e| e.to_string())?;
    if let Err(e) = &result {
        emit(&app, "error", e.clone());
    }
    result
}

fn publish_blocking(app: &AppHandle, opts: PublishOptions) -> Result<String, String> {
    let dir = PathBuf::from(&opts.path);
    if !dir.is_dir() {
        return Err(format!("'{}' ist kein Ordner", opts.path));
    }
    let repo_name = opts.repo_name.trim();
    if repo_name.is_empty()
        || !repo_name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
    {
        return Err(format!(
            "Ungültiger Repo-Name '{repo_name}' (erlaubt: A-Z, a-z, 0-9, '-', '_', '.')"
        ));
    }

    let r = Runner::new(app, &dir);

    // 1) git init
    if dir.join(".git").exists() {
        emit(app, "info", "Git-Repository existiert bereits – überspringe git init");
    } else {
        r.step("git", &["init", "-b", "main"])?;
    }

    // 2) .gitignore passend zu den gewählten Projekttypen
    let mut kinds = opts.kinds.clone();
    if opts.pnpm_init && !kinds.contains(&Kind::Node) {
        kinds.push(Kind::Node);
    }
    let detection = gitignore::detect(&dir);
    if !detection.evidence.is_empty() {
        emit(app, "info", format!("Erkannt: {}", detection.evidence.join(", ")));
    }
    let mut names = vec!["Allgemein".to_string()];
    names.extend(kinds.iter().map(|k| format!("{k:?}")));
    emit(app, "info", format!(".gitignore-Vorlagen: {}", names.join(", ")));
    let template = gitignore::build(&kinds, &detection);
    match gitignore::ensure(&dir.join(".gitignore"), &template) {
        Ok(gitignore::Outcome::Created) => emit(app, "ok", ".gitignore erstellt"),
        Ok(gitignore::Outcome::Extended(n)) => {
            emit(app, "ok", format!(".gitignore um {n} Einträge ergänzt"))
        }
        Ok(gitignore::Outcome::Unchanged) => {
            emit(app, "info", ".gitignore ist bereits vollständig")
        }
        Err(e) => return Err(format!(".gitignore konnte nicht geschrieben werden: {e}")),
    }

    // 3) optional: pnpm init
    if opts.pnpm_init {
        if dir.join("package.json").exists() {
            emit(app, "info", "package.json existiert bereits – überspringe pnpm init");
        } else {
            r.step("pnpm", &["init"])?;
        }
    }

    // 4) Commit (nur falls es etwas zu committen gibt bzw. noch kein Commit existiert)
    r.step("git", &["add", "-A"])?;
    let has_head = run(&dir, "git", &["rev-parse", "--verify", "HEAD"])
        .map(|o| o.success)
        .unwrap_or(false);
    let dirty = run(&dir, "git", &["status", "--porcelain"])
        .map(|o| !o.stdout.trim().is_empty())
        .unwrap_or(true);
    let message = if opts.commit_message.trim().is_empty() {
        "Initial commit"
    } else {
        opts.commit_message.trim()
    };
    if dirty {
        r.step("git", &["commit", "-m", message])?;
    } else if !has_head {
        r.step("git", &["commit", "--allow-empty", "-m", message])?;
    } else {
        emit(app, "info", "Keine Änderungen – kein neuer Commit nötig");
    }

    // 5) GitHub-Repo anlegen + pushen
    let has_origin = run(&dir, "git", &["remote", "get-url", "origin"])
        .map(|o| o.success)
        .unwrap_or(false);
    if has_origin {
        emit(app, "info", "Remote 'origin' existiert bereits – pushe dorthin");
        r.step("git", &["push", "-u", "origin", "HEAD"])?;
    } else {
        let visibility = if opts.private { "--private" } else { "--public" };
        let mut args = vec![
            "repo",
            "create",
            repo_name,
            visibility,
            "--source=.",
            "--remote=origin",
            "--push",
        ];
        let desc = opts.description.trim();
        if !desc.is_empty() {
            args.push("--description");
            args.push(desc);
        }
        r.step("gh", &args)?;
    }

    // 6) URL ermitteln
    let url = run_ok(&dir, "gh", &["repo", "view", "--json", "url", "--jq", ".url"])
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_default();
    emit(app, "ok", format!("Fertig! {url}"));
    Ok(url)
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run_app() {
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .invoke_handler(tauri::generate_handler![
            list_folders,
            check_tools,
            detect_project,
            preview_gitignore,
            publish
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
