use std::fs;
use std::io;
use std::path::Path;

/// Standard-.gitignore für pnpm/Node-Projekte (plus Editor-/OS-Dateien und Secrets).
pub const TEMPLATE: &str = r#"# Dependencies
node_modules/
.pnpm-store/

# Build output
dist/
dist-ssr/
build/
out/
.next/
.nuxt/
.svelte-kit/
.output/
.turbo/
.vercel/
coverage/
*.tsbuildinfo

# Logs
logs/
*.log
npm-debug.log*
yarn-debug.log*
yarn-error.log*
pnpm-debug.log*

# Environment / Secrets
.env
.env.*
!.env.example
*.local

# Caches
.cache/
.eslintcache
.parcel-cache/
.vite/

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

pub enum Outcome {
    Created,
    Extended(usize),
    Unchanged,
}

/// Legt die .gitignore an bzw. ergänzt fehlende Einträge einer bestehenden Datei.
pub fn ensure(path: &Path) -> io::Result<Outcome> {
    if !path.exists() {
        fs::write(path, TEMPLATE)?;
        return Ok(Outcome::Created);
    }
    let existing = fs::read_to_string(path)?;
    let present: std::collections::HashSet<&str> = existing.lines().map(str::trim).collect();
    let missing: Vec<&str> = TEMPLATE
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#') && !present.contains(l))
        .collect();
    if missing.is_empty() {
        return Ok(Outcome::Unchanged);
    }
    let mut content = existing;
    if !content.ends_with('\n') {
        content.push('\n');
    }
    content.push_str("\n# Ergänzt von RepoMaker\n");
    for l in &missing {
        content.push_str(l);
        content.push('\n');
    }
    fs::write(path, content)?;
    Ok(Outcome::Extended(missing.len()))
}
