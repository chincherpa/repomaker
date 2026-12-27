//! Erkennt Projekttypen anhand von Key-Files und baut daraus eine passende .gitignore.

use std::collections::HashSet;
use std::fs;
use std::io;
use std::path::Path;

use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Hash, Debug)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Python,
    Node,
    Rust,
    Tauri,
}

#[derive(Serialize, Default, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Detection {
    /// Erkannte Typen (sortiert, ohne Duplikate)
    pub kinds: Vec<Kind>,
    /// Gefundene Key-Files relativ zum Projektordner, z. B. "src-tauri/tauri.conf.json"
    pub evidence: Vec<String>,
    /// Relative Ordner mit Cargo.toml ("" = Projektwurzel)
    #[serde(skip)]
    rust_dirs: Vec<String>,
    /// Relative Ordner mit tauri.conf.json
    #[serde(skip)]
    tauri_dirs: Vec<String>,
}

const PYTHON_FILES: &[&str] = &[
    "pyproject.toml",
    "requirements.txt",
    "setup.py",
    "setup.cfg",
    "Pipfile",
    "uv.lock",
    "poetry.lock",
    "environment.yml",
];
const NODE_FILES: &[&str] = &["package.json", "pnpm-lock.yaml", "pnpm-workspace.yaml"];
const TAURI_FILES: &[&str] = &["tauri.conf.json", "tauri.conf.json5", "Tauri.toml"];

/// Unterordner, die bei der Suche nach Key-Files nicht betrachtet werden.
const SKIP_DIRS: &[&str] = &[
    "node_modules",
    "target",
    "dist",
    "build",
    "venv",
    "env",
    "__pycache__",
    "site-packages",
];

/// Durchsucht den Projektordner und seine direkten Unterordner nach Key-Files.
pub fn detect(dir: &Path) -> Detection {
    let mut d = Detection::default();
    let mut kinds = HashSet::new();

    let mut dirs = vec![(dir.to_path_buf(), String::new())];
    if let Ok(entries) = fs::read_dir(dir) {
        let mut children: Vec<_> = entries
            .filter_map(Result::ok)
            .filter(|e| e.file_type().map(|t| t.is_dir()).unwrap_or(false))
            .map(|e| (e.path(), e.file_name().to_string_lossy().to_string()))
            .filter(|(_, n)| !n.starts_with('.') && !SKIP_DIRS.contains(&n.as_str()))
            .collect();
        children.sort_by(|a, b| a.1.cmp(&b.1));
        dirs.extend(children);
    }

    for (path, rel) in &dirs {
        let rel_file = |f: &str| if rel.is_empty() { f.to_string() } else { format!("{rel}/{f}") };
        let mut hit = |kind: Kind, file: &str, d: &mut Detection| {
            kinds.insert(kind);
            d.evidence.push(rel_file(file));
        };

        if path.join("Cargo.toml").is_file() {
            hit(Kind::Rust, "Cargo.toml", &mut d);
            d.rust_dirs.push(rel.clone());
        }
        if let Some(f) = TAURI_FILES.iter().find(|f| path.join(f).is_file()) {
            hit(Kind::Tauri, f, &mut d);
            d.tauri_dirs.push(rel.clone());
        }
        if let Some(f) = NODE_FILES.iter().find(|f| path.join(f).is_file()) {
            hit(Kind::Node, f, &mut d);
        }
        if let Some(f) = PYTHON_FILES.iter().find(|f| path.join(f).is_file()) {
            hit(Kind::Python, f, &mut d);
        } else if rel.is_empty() && has_py_files(path) {
            hit(Kind::Python, "*.py", &mut d);
        }
    }

    // Ein Cargo-Workspace in der Wurzel baut alles nach /target – Unterordner-Targets dann weglassen.
    if d.rust_dirs.iter().any(String::is_empty) {
        d.rust_dirs.retain(String::is_empty);
    }

    d.kinds = kinds.into_iter().collect();
    d.kinds.sort_by_key(|k| *k as u8);
    d
}

fn has_py_files(dir: &Path) -> bool {
    fs::read_dir(dir)
        .map(|it| {
            it.filter_map(Result::ok)
                .any(|e| e.path().extension().is_some_and(|x| x == "py"))
        })
        .unwrap_or(false)
}

const COMMON: &str = r#"# Logs
logs/
*.log

# Environment / Secrets
.env
.env.*
!.env.example
*.local

# Editor
.vscode/*
!.vscode/extensions.json
!.vscode/settings.json
.idea/
*.suo
*.sw?

# OS
.DS_Store
Thumbs.db
desktop.ini
"#;

const NODE: &str = r#"# Node / pnpm
node_modules/
.pnpm-store/
npm-debug.log*
yarn-debug.log*
yarn-error.log*
pnpm-debug.log*
dist/
dist-ssr/
.next/
.nuxt/
.svelte-kit/
.output/
.turbo/
.vercel/
.vite/
.cache/
.parcel-cache/
.eslintcache
coverage/
*.tsbuildinfo
"#;

const PYTHON: &str = r#"# Python
__pycache__/
*.py[cod]
*$py.class
.venv/
venv/
*.egg-info/
.eggs/
build/
dist/
.pytest_cache/
.mypy_cache/
.ruff_cache/
.tox/
.nox/
.coverage
.coverage.*
htmlcov/
.ipynb_checkpoints/
"#;

/// Baut den Inhalt der .gitignore für die gewählten Typen.
/// Die Verzeichnisse für Rust/Tauri kommen aus der Erkennung (Fallback: Wurzel bzw. src-tauri).
pub fn build(kinds: &[Kind], det: &Detection) -> String {
    let has = |k| kinds.contains(&k);
    let mut sections: Vec<String> = Vec::new();

    if has(Kind::Node) {
        sections.push(NODE.to_string());
    }
    if has(Kind::Python) {
        sections.push(PYTHON.to_string());
    }

    let tauri_dirs: Vec<String> = match (has(Kind::Tauri), det.tauri_dirs.is_empty()) {
        (false, _) => vec![],
        (true, false) => det.tauri_dirs.clone(),
        (true, true) => vec!["src-tauri".into()],
    };
    let mut rust_dirs: Vec<String> = if has(Kind::Rust) {
        if det.rust_dirs.is_empty() { vec![String::new()] } else { det.rust_dirs.clone() }
    } else {
        vec![]
    };
    // Tauri bringt immer ein Rust-Backend mit
    for t in &tauri_dirs {
        if !rust_dirs.contains(t) && !rust_dirs.iter().any(String::is_empty) {
            rust_dirs.push(t.clone());
        }
    }
    let anchored = |rel: &str, sub: &str| {
        if rel.is_empty() { format!("/{sub}") } else { format!("/{rel}/{sub}") }
    };

    if !rust_dirs.is_empty() {
        let mut s = String::from("# Rust\n");
        for d in &rust_dirs {
            s += &anchored(d, "target/\n");
        }
        s += "**/*.rs.bk\n";
        sections.push(s);
    }
    if !tauri_dirs.is_empty() {
        let mut s = String::from("# Tauri\n");
        for d in &tauri_dirs {
            s += &anchored(d, "gen/schemas\n");
        }
        sections.push(s);
    }
    sections.push(COMMON.to_string());

    // Zeilen, die in mehreren Abschnitten vorkommen (z. B. dist/), nur einmal behalten
    let mut seen = HashSet::new();
    let mut out = String::new();
    for s in sections {
        let mut block = String::new();
        let mut has_rule = false;
        for line in s.lines() {
            if line.starts_with('#') || line.trim().is_empty() {
                block += line;
                block.push('\n');
            } else if seen.insert(line.to_string()) {
                block += line;
                block.push('\n');
                has_rule = true;
            }
        }
        if has_rule {
            block = block.trim_end().to_string() + "\n";
            if !out.is_empty() {
                out.push('\n');
            }
            out += &block;
        }
    }
    out
}

/// Ergebnis des Zusammenführens mit einer evtl. vorhandenen .gitignore.
pub struct Merge {
    pub content: String,
    pub added: usize,
}

/// Fehlende Regeln der Vorlage an eine bestehende .gitignore anhängen (mit Abschnittsüberschriften).
pub fn merge(existing: Option<&str>, template: &str) -> Merge {
    let Some(existing) = existing else {
        let added = template.lines().filter(|l| is_rule(l)).count();
        return Merge { content: template.to_string(), added };
    };
    let present: HashSet<&str> = existing.lines().map(str::trim).collect();

    let mut appended = String::new();
    let mut header: Option<&str> = None;
    let mut added = 0;
    for line in template.lines() {
        if line.starts_with('#') {
            header = Some(line);
        } else if is_rule(line) && !present.contains(line.trim()) {
            if let Some(h) = header.take() {
                appended += "\n";
                appended += h;
                appended += " (ergänzt von RepoMaker)\n";
            }
            appended += line;
            appended.push('\n');
            added += 1;
        }
    }

    let mut content = existing.to_string();
    if added > 0 {
        if !content.is_empty() && !content.ends_with('\n') {
            content.push('\n');
        }
        content += &appended;
    }
    Merge { content, added }
}

fn is_rule(line: &str) -> bool {
    let l = line.trim();
    !l.is_empty() && !l.starts_with('#')
}

pub enum Outcome {
    Created,
    Extended(usize),
    Unchanged,
}

/// Legt die .gitignore an bzw. ergänzt fehlende Einträge einer bestehenden Datei.
pub fn ensure(path: &Path, template: &str) -> io::Result<Outcome> {
    let existing = if path.exists() { Some(fs::read_to_string(path)?) } else { None };
    let m = merge(existing.as_deref(), template);
    match (existing.is_some(), m.added) {
        (true, 0) => Ok(Outcome::Unchanged),
        (true, n) => {
            fs::write(path, m.content)?;
            Ok(Outcome::Extended(n))
        }
        (false, _) => {
            fs::write(path, m.content)?;
            Ok(Outcome::Created)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> std::path::PathBuf {
        let p = std::env::temp_dir().join(format!("repomaker-test-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&p);
        fs::create_dir_all(&p).unwrap();
        p
    }

    fn touch(dir: &Path, rel: &str) {
        let p = dir.join(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, "").unwrap();
    }

    #[test]
    fn detects_tauri_project() {
        let d = tmp("tauri");
        touch(&d, "package.json");
        touch(&d, "pnpm-lock.yaml");
        touch(&d, "src-tauri/Cargo.toml");
        touch(&d, "src-tauri/tauri.conf.json");
        touch(&d, "node_modules/foo/Cargo.toml"); // muss ignoriert werden

        let det = detect(&d);
        assert_eq!(det.kinds, vec![Kind::Node, Kind::Rust, Kind::Tauri]);
        let gi = build(&det.kinds, &det);
        assert!(gi.contains("node_modules/\n"));
        assert!(gi.contains("/src-tauri/target/\n"));
        assert!(gi.contains("/src-tauri/gen/schemas\n"));
        assert!(!gi.contains("\n/target/\n"));
        assert!(!gi.contains("__pycache__"));
        assert!(gi.contains("*.local\n\n# Editor\n"));
        assert!(!gi.contains("\n\n\n"));
        fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn detects_python_by_py_files_and_dedupes() {
        let d = tmp("py");
        touch(&d, "main.py");
        let det = detect(&d);
        assert_eq!(det.kinds, vec![Kind::Python]);
        assert_eq!(det.evidence, vec!["*.py"]);

        let gi = build(&[Kind::Node, Kind::Python], &det);
        assert_eq!(gi.matches("\ndist/\n").count(), 1);
        assert!(gi.contains("__pycache__/"));
        fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn rust_workspace_root_wins() {
        let d = tmp("rust");
        touch(&d, "Cargo.toml");
        touch(&d, "crate-a/Cargo.toml");
        let det = detect(&d);
        let gi = build(&det.kinds, &det);
        assert!(gi.contains("/target/\n"));
        assert!(!gi.contains("crate-a"));
        fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn tauri_without_detection_falls_back() {
        let gi = build(&[Kind::Tauri], &Detection::default());
        assert!(gi.contains("/src-tauri/target/\n"));
        assert!(gi.contains("/src-tauri/gen/schemas\n"));
    }

    #[test]
    fn merge_appends_only_missing_with_headers() {
        let template = "# A\nfoo/\nbar/\n\n# B\nbaz\n";
        let m = merge(Some("foo/\nbaz"), template);
        assert_eq!(m.added, 1);
        assert_eq!(m.content, "foo/\nbaz\n\n# A (ergänzt von RepoMaker)\nbar/\n");

        let m = merge(Some("foo/\nbar/\nbaz\n"), template);
        assert_eq!(m.added, 0);
        assert_eq!(m.content, "foo/\nbar/\nbaz\n");
    }
}
