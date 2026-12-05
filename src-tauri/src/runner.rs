use std::path::Path;
use std::process::{Command, Stdio};

use tauri::AppHandle;

use crate::emit;

pub struct Output {
    pub success: bool,
    pub stdout: String,
    pub stderr: String,
}

/// Baut einen Prozess. Unter Windows werden `.cmd`-Shims (z. B. pnpm) über `cmd /C`
/// gestartet und es wird kein Konsolenfenster geöffnet.
fn command(program: &str, args: &[&str]) -> Command {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let mut c = if program == "pnpm" {
            let mut c = Command::new("cmd");
            c.arg("/C").arg(program);
            c
        } else {
            Command::new(program)
        };
        c.args(args).creation_flags(CREATE_NO_WINDOW);
        c
    }
    #[cfg(not(windows))]
    {
        let mut c = Command::new(program);
        c.args(args);
        c
    }
}

pub fn run(dir: &Path, program: &str, args: &[&str]) -> std::io::Result<Output> {
    let out = command(program, args)
        .current_dir(dir)
        .stdin(Stdio::null())
        // gh soll nie interaktiv nachfragen
        .env("GH_PROMPT_DISABLED", "1")
        .env("GIT_TERMINAL_PROMPT", "0")
        .output()?;
    Ok(Output {
        success: out.status.success(),
        stdout: String::from_utf8_lossy(&out.stdout).to_string(),
        stderr: String::from_utf8_lossy(&out.stderr).to_string(),
    })
}

/// stdout bei Erfolg, sonst None.
pub fn run_ok(dir: &Path, program: &str, args: &[&str]) -> Option<String> {
    run(dir, program, args).ok().filter(|o| o.success).map(|o| o.stdout)
}

/// Führt Befehle aus und protokolliert sie im UI-Log.
pub struct Runner<'a> {
    app: &'a AppHandle,
    dir: &'a Path,
}

impl<'a> Runner<'a> {
    pub fn new(app: &'a AppHandle, dir: &'a Path) -> Self {
        Self { app, dir }
    }

    pub fn step(&self, program: &str, args: &[&str]) -> Result<String, String> {
        emit(self.app, "cmd", format!("> {program} {}", args.join(" ")));
        let out = run(self.dir, program, args).map_err(|e| {
            format!("'{program}' konnte nicht gestartet werden ({e}). Ist es installiert und im PATH?")
        })?;
        for line in out.stdout.lines().chain(out.stderr.lines()) {
            if !line.trim().is_empty() {
                emit(self.app, "out", line.to_string());
            }
        }
        if out.success {
            Ok(out.stdout)
        } else {
            Err(format!("'{program} {}' ist fehlgeschlagen", args.join(" ")))
        }
    }
}
