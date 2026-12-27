import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { openUrl } from "@tauri-apps/plugin-opener";

type Kind = "python" | "node" | "rust" | "tauri";

const KIND_LABEL: Record<Kind, string> = { python: "Python", node: "pnpm", rust: "Rust", tauri: "Tauri" };

interface Detection {
  kinds: Kind[];
  evidence: string[];
}

interface GitignorePreview {
  exists: boolean;
  added: number;
  content: string;
}

interface FolderInfo {
  name: string;
  path: string;
  isGitRepo: boolean;
  hasRemote: boolean;
  hasPackageJson: boolean;
  hasGitignore: boolean;
  kinds: Kind[];
}

interface ToolStatus {
  git: string | null;
  gh: string | null;
  ghUser: string | null;
  pnpm: string | null;
  gitIdentity: string | null;
}

interface LogLine {
  level: "info" | "ok" | "error" | "cmd" | "out";
  message: string;
}

const DEFAULT_ROOT = "D:\\Projects";
const $ = <T extends HTMLElement>(id: string) => document.getElementById(id) as T;

const rootInput = $<HTMLInputElement>("root-input");
const filterInput = $<HTMLInputElement>("filter");
const list = $<HTMLUListElement>("folder-list");
const listStatus = $<HTMLParagraphElement>("list-status");
const form = $<HTMLFormElement>("publish-form");
const empty = $<HTMLDivElement>("empty");
const repoName = $<HTMLInputElement>("repo-name");
const repoDesc = $<HTMLInputElement>("repo-desc");
const commitMsg = $<HTMLInputElement>("commit-msg");
const privateBox = $<HTMLInputElement>("private");
const pnpmInit = $<HTMLInputElement>("pnpm-init");
const publishBtn = $<HTMLButtonElement>("publish-btn");
const logEl = $<HTMLPreElement>("log");
const kindBoxes = [...document.querySelectorAll<HTMLInputElement>('input[name="kind"]')];
const evidenceEl = $<HTMLParagraphElement>("evidence");
const giSummary = $<HTMLElement>("gi-summary");
const giPreview = $<HTMLPreElement>("gi-preview");

let folders: FolderInfo[] = [];
let selected: FolderInfo | null = null;
let busy = false;

/** GitHub erlaubt nur A-Z a-z 0-9 . - _ */
function toRepoName(name: string): string {
  return name
    .normalize("NFKD")
    .replace(/[\u0300-\u036f]/g, "")
    .replace(/ß/g, "ss")
    .replace(/\s+/g, "-")
    .replace(/[^A-Za-z0-9._-]/g, "")
    .replace(/-+/g, "-")
    .replace(/^[-.]+|[-.]+$/g, "");
}

function badge(text: string, cls: string): string {
  return `<span class="badge ${cls}">${text}</span>`;
}

function badgesFor(f: FolderInfo): string {
  return [
    f.hasRemote ? badge("auf GitHub", "green") : f.isGitRepo ? badge("git", "blue") : "",
    ...f.kinds.map((k) => badge(KIND_LABEL[k], `kind-${k}`)),
  ].join("");
}

function escapeHtml(s: string): string {
  return s.replace(/[&<>"]/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;" })[c]!);
}

function renderList() {
  const q = filterInput.value.trim().toLowerCase();
  const shown = folders.filter((f) => f.name.toLowerCase().includes(q));
  list.innerHTML = shown
    .map(
      (f) => `<li data-path="${escapeHtml(f.path)}" class="${selected?.path === f.path ? "active" : ""}">
        <span class="name">${escapeHtml(f.name)}</span><span class="badges">${badgesFor(f)}</span>
      </li>`,
    )
    .join("");
  const onGithub = folders.filter((f) => f.hasRemote).length;
  listStatus.textContent = `${shown.length} von ${folders.length} Ordnern · ${onGithub} bereits mit Remote`;
}

async function loadFolders() {
  const root = rootInput.value.trim() || DEFAULT_ROOT;
  localStorage.setItem("root", root);
  listStatus.textContent = "Lade…";
  try {
    folders = await invoke<FolderInfo[]>("list_folders", { root });
    if (selected) selected = folders.find((f) => f.path === selected!.path) ?? null;
  } catch (e) {
    folders = [];
    selected = null;
    log({ level: "error", message: String(e) });
  }
  renderList();
  renderDetail();
}

function renderDetail() {
  form.hidden = !selected;
  empty.hidden = !!selected;
  if (!selected) return;
  $("sel-name").textContent = selected.name;
  $("sel-path").textContent = selected.path;
  $("sel-badges").innerHTML =
    badgesFor(selected) + (selected.hasGitignore ? badge(".gitignore", "gray") : "");
  publishBtn.textContent = selected.hasRemote ? "Änderungen committen & pushen" : "Auf GitHub veröffentlichen";
  pnpmInit.disabled = selected.hasPackageJson;
}

function select(f: FolderInfo) {
  selected = f;
  repoName.value = toRepoName(f.name);
  repoDesc.value = "";
  pnpmInit.checked = false;
  renderList();
  renderDetail();
  detectKinds();
}

function chosenKinds(): Kind[] {
  const kinds = kindBoxes.filter((b) => b.checked).map((b) => b.value as Kind);
  if (pnpmInit.checked && !pnpmInit.disabled && !kinds.includes("node")) kinds.push("node");
  return kinds;
}

async function detectKinds() {
  if (!selected) return;
  const path = selected.path;
  const det = await invoke<Detection>("detect_project", { path });
  if (selected?.path !== path) return;
  for (const b of kindBoxes) b.checked = det.kinds.includes(b.value as Kind);
  evidenceEl.textContent = det.evidence.length
    ? `Erkannt anhand: ${det.evidence.join(", ")}`
    : "Keine Key-Files gefunden – nur allgemeine Regeln (Editor, OS, .env, Logs).";
  await updatePreview();
}

async function updatePreview() {
  if (!selected) return;
  const path = selected.path;
  const p = await invoke<GitignorePreview>("preview_gitignore", { path, kinds: chosenKinds() });
  if (selected?.path !== path) return;
  giSummary.textContent = !p.exists
    ? `Vorschau .gitignore (neu, ${p.added} Regeln)`
    : p.added
      ? `Vorschau .gitignore (bestehend, +${p.added} Regeln)`
      : "Vorschau .gitignore (bestehend, bereits vollständig)";
  giPreview.textContent = p.content;
}

function log(line: LogLine) {
  const div = document.createElement("div");
  div.className = `l-${line.level}`;
  div.textContent = line.message;
  logEl.appendChild(div);
  logEl.scrollTop = logEl.scrollHeight;
}

async function checkTools() {
  const el = $("tools");
  el.innerHTML = `<span class="muted">Prüfe git / gh / pnpm…</span>`;
  const t = await invoke<ToolStatus>("check_tools");
  const item = (ok: boolean, label: string, title: string) =>
    `<span class="tool ${ok ? "ok" : "bad"}" title="${escapeHtml(title)}">${ok ? "✔" : "✖"} ${escapeHtml(label)}</span>`;
  el.innerHTML = [
    item(!!t.git, "git", t.git ?? "git nicht gefunden – https://git-scm.com"),
    item(!!t.gitIdentity, "git user", t.gitIdentity ?? 'git config --global user.name "…" / user.email "…" fehlt'),
    item(!!t.gh, "gh", t.gh ?? "GitHub CLI nicht gefunden – winget install GitHub.cli"),
    item(!!t.ghUser, t.ghUser ? `@${t.ghUser}` : "gh login", t.ghUser ? "angemeldet" : "nicht angemeldet – gh auth login"),
    item(!!t.pnpm, "pnpm", t.pnpm ?? "pnpm nicht gefunden (nur für pnpm init nötig)"),
  ].join("");
}

list.addEventListener("click", (e) => {
  const li = (e.target as HTMLElement).closest("li");
  const f = folders.find((x) => x.path === li?.dataset.path);
  if (f && !busy) select(f);
});

filterInput.addEventListener("input", renderList);
for (const b of [...kindBoxes, pnpmInit]) b.addEventListener("change", updatePreview);

$("root-form").addEventListener("submit", (e) => {
  e.preventDefault();
  loadFolders();
});

$("clear-log").addEventListener("click", () => (logEl.innerHTML = ""));

form.addEventListener("submit", async (e) => {
  e.preventDefault();
  if (!selected || busy) return;
  const name = repoName.value.trim();
  const vis = privateBox.checked ? "privates" : "ÖFFENTLICHES";
  if (!selected.hasRemote && !confirm(`"${selected.name}" als ${vis} Repository "${name}" auf GitHub veröffentlichen?`)) return;

  busy = true;
  publishBtn.disabled = true;
  publishBtn.textContent = "Läuft…";
  log({ level: "info", message: `── ${selected.name} ──` });
  try {
    const url = await invoke<string>("publish", {
      opts: {
        path: selected.path,
        repoName: name,
        description: repoDesc.value,
        private: privateBox.checked,
        pnpmInit: pnpmInit.checked && !pnpmInit.disabled,
        commitMessage: commitMsg.value,
        kinds: chosenKinds(),
      },
    });
    if (url) {
      const a = document.createElement("a");
      a.href = "#";
      a.textContent = `→ ${url} im Browser öffnen`;
      a.onclick = (ev) => {
        ev.preventDefault();
        openUrl(url);
      };
      const div = document.createElement("div");
      div.appendChild(a);
      logEl.appendChild(div);
    }
  } catch {
    // Fehler wurde bereits vom Backend ins Log geschrieben
  } finally {
    busy = false;
    publishBtn.disabled = false;
    await loadFolders();
    await updatePreview();
  }
});

listen<LogLine>("publish-log", (e) => log(e.payload));

rootInput.value = localStorage.getItem("root") ?? DEFAULT_ROOT;
loadFolders();
checkTools();
