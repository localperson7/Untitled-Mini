//! Launch targets: what to run, where, and whether it is ready.
//! Nothing here executes anything — it only reads the filesystem.

#[cfg(not(windows))]
use std::fs;
#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
#[cfg(not(windows))]
use std::time::SystemTime;

#[derive(Debug, Clone, PartialEq)]
pub struct LauncherSpec {
    pub id: String,
    pub name: String,
    pub description: String,
    pub category: String,
    /// One display glyph for the tile.
    pub icon: String,
    pub program: PathBuf,
    pub args: Vec<String>,
    pub cwd: Option<PathBuf>,
    /// Open this URL in the default browser once it answers.
    pub url: Option<String>,
    /// A file that must exist first, e.g. a production build.
    pub requires: Option<PathBuf>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Availability {
    Ready,
    Missing(String),
}

impl LauncherSpec {
    pub fn new(id: &str, name: &str, program: PathBuf) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            description: String::new(),
            category: "app".into(),
            icon: "◆".into(),
            program,
            args: Vec::new(),
            cwd: None,
            url: None,
            requires: None,
        }
    }

    #[cfg(not(windows))]
    fn with(mut self, category: &str, icon: &str, description: &str) -> Self {
        self.category = category.into();
        self.icon = icon.into();
        self.description = description.into();
        self
    }

    pub fn availability(&self) -> Availability {
        if self.program.as_os_str().is_empty() {
            return Availability::Missing("program not configured".into());
        }
        if !is_executable(&self.program) {
            return Availability::Missing(format!(
                "not found or not executable: {}",
                self.program.display()
            ));
        }
        if let Some(cwd) = &self.cwd
            && !cwd.is_dir()
        {
            return Availability::Missing(format!("folder missing: {}", cwd.display()));
        }
        if let Some(req) = &self.requires
            && !req.exists()
        {
            return Availability::Missing(format!("missing {}", req.display()));
        }
        Availability::Ready
    }

    /// Human-readable command line (display only — never passed to a shell).
    pub fn command_line(&self) -> String {
        std::iter::once(self.program.display().to_string())
            .chain(self.args.iter().cloned())
            .collect::<Vec<_>>()
            .join(" ")
    }
}

pub fn is_executable(path: &Path) -> bool {
    #[cfg(unix)]
    {
        fs::metadata(path).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
    }
    #[cfg(windows)]
    {
        path.is_file()
            && path
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| e.eq_ignore_ascii_case("exe") || e.eq_ignore_ascii_case("com"))
    }
    #[cfg(not(any(unix, windows)))]
    {
        path.is_file()
    }
}

/// Resolves a bare program name against a `PATH`-style string.
pub fn find_in_path(program: &str, path_var: &str) -> Option<PathBuf> {
    std::env::split_paths(path_var)
        .filter(|dir| !dir.as_os_str().is_empty())
        .flat_map(|dir| {
            #[allow(unused_mut)]
            let mut candidates = vec![dir.join(program)];
            #[cfg(windows)]
            if Path::new(program).extension().is_none() {
                for ext in ["exe", "com"] {
                    candidates.push(dir.join(format!("{program}.{ext}")));
                }
            }
            candidates
        })
        .find(|candidate| is_executable(candidate))
}

/// First of `names` found on `PATH`.
#[cfg(not(windows))]
fn first_in_path(names: &[&str], path_var: &str) -> Option<(String, PathBuf)> {
    names
        .iter()
        .find_map(|n| find_in_path(n, path_var).map(|p| ((*n).to_string(), p)))
}

/// Newest `javohir-jne-*` folder in `projects` that has both a `run-preview`
/// script and a compiled `build-release/javohir` binary.
#[cfg(not(windows))]
pub fn discover_jne(projects: &Path) -> Option<PathBuf> {
    let entries = fs::read_dir(projects).ok()?;
    entries
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.starts_with("javohir-jne-"))
        })
        .filter(|p| is_executable(&p.join("run-preview")))
        .filter_map(|p| {
            let built = fs::metadata(p.join("build-release/javohir"))
                .and_then(|m| m.modified())
                .ok()?;
            Some((built, p))
        })
        .max_by_key(|(built, _): &(SystemTime, PathBuf)| *built)
        .map(|(_, p)| p)
}

/// Reads the `Exec=` line of a `.desktop` file into program + args.
/// Only simple, unquoted command lines are accepted; field codes (`%U`…) are
/// dropped. Anything fancier is rejected rather than guessed.
#[cfg(not(windows))]
pub fn parse_desktop_exec(content: &str, path_var: &str) -> Option<(PathBuf, Vec<String>)> {
    let mut in_entry = false;
    for line in content.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            in_entry = line == "[Desktop Entry]";
            continue;
        }
        let Some(exec) = line.strip_prefix("Exec=").filter(|_| in_entry) else {
            continue;
        };
        if exec.contains(['"', '\'', '`', '$', '\\', ';', '|', '&', '<', '>']) {
            return None;
        }
        let mut parts = exec
            .split_whitespace()
            .filter(|p| !(p.starts_with('%') && p.len() == 2));
        let first = parts.next()?;
        let program = if first.starts_with('/') {
            PathBuf::from(first)
        } else {
            find_in_path(first, path_var)?
        };
        if !is_executable(&program) {
            return None;
        }
        return Some((program, parts.map(String::from).collect()));
    }
    None
}

/// Built-in shortcuts. JNE and CubeLab are always listed (with a reason when
/// unavailable); everything else is registered only when actually installed.
#[cfg(windows)]
pub fn default_specs(_home: &Path, path_var: &str) -> Vec<LauncherSpec> {
    super::windows::discover(path_var)
}

#[cfg(not(windows))]
pub fn default_specs(home: &Path, path_var: &str) -> Vec<LauncherSpec> {
    let projects = home.join("Projects");
    let mut specs = vec![jne_spec(&projects), cubelab_spec(&projects, path_var)];
    specs.extend(openclaw_spec(home, path_var));

    if let Some(steam) = find_in_path("steam", path_var) {
        specs.push(LauncherSpec::new("steam", "Steam", steam).with(
            "games",
            "▶",
            "Steam client and game library",
        ));
    }
    let browsers = [
        "google-chrome-stable",
        "firefox",
        "chromium",
        "brave",
        "zen-browser",
    ];
    if let Some((name, path)) = first_in_path(&browsers, path_var) {
        specs.push(LauncherSpec::new("browser", "Browser", path).with(
            "web",
            "◎",
            &format!("Web browser · {name}"),
        ));
    }
    let file_managers = [
        "dolphin",
        "thunar",
        "nautilus",
        "nemo",
        "pcmanfm-qt",
        "pcmanfm",
    ];
    if let Some((name, path)) = first_in_path(&file_managers, path_var) {
        let mut spec = LauncherSpec::new("files", "Files", path).with(
            "system",
            "▤",
            &format!("File manager · {name} · opens your home folder"),
        );
        spec.args = vec![home.display().to_string()];
        specs.push(spec);
    }
    let terminals = ["kitty", "alacritty", "foot", "wezterm", "konsole"];
    if let Some((name, path)) = first_in_path(&terminals, path_var) {
        let mut spec = LauncherSpec::new("terminal", "Terminal", path).with(
            "system",
            "❯",
            &format!("New terminal window · {name}"),
        );
        spec.cwd = Some(home.to_path_buf());
        specs.push(spec);
    }
    specs
}

#[cfg(not(windows))]
fn jne_spec(projects: &Path) -> LauncherSpec {
    match discover_jne(projects) {
        Some(dir) => {
            let folder = dir
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned();
            let mut spec = LauncherSpec::new("jne", "JNE", dir.join("run-preview")).with(
                "nexus",
                "◆",
                &format!("JNE desktop preview · {folder}"),
            );
            spec.cwd = Some(dir);
            spec
        }
        None => LauncherSpec::new("jne", "JNE", PathBuf::new()).with(
            "nexus",
            "◆",
            "No built javohir-jne-* folder found in ~/Projects",
        ),
    }
}

#[cfg(not(windows))]
fn cubelab_spec(projects: &Path, path_var: &str) -> LauncherSpec {
    let dir = projects.join("CubeLab");
    let npm = find_in_path("npm", path_var).unwrap_or_else(|| PathBuf::from("npm"));
    let mut spec = LauncherSpec::new("cubelab", "CubeLab", npm).with(
        "nexus",
        "▣",
        "Speedcubing studio · local preview on :4175, opens in your browser",
    );
    spec.args = ["run", "preview", "--", "--port", "4175", "--strictPort"]
        .map(String::from)
        .to_vec();
    spec.requires = Some(dir.join("dist/index.html"));
    spec.cwd = Some(dir);
    spec.url = Some("http://127.0.0.1:4175/".into());
    spec
}

#[cfg(not(windows))]
fn openclaw_spec(home: &Path, path_var: &str) -> Option<LauncherSpec> {
    let desktop = home.join(".local/share/applications/openclaw.desktop");
    let (program, args) = fs::read_to_string(desktop)
        .ok()
        .and_then(|c| parse_desktop_exec(&c, path_var))
        .or_else(|| {
            let image = home.join(".local/opt/openclaw/OpenClaw.AppImage");
            is_executable(&image).then(|| (image, Vec::new()))
        })?;
    let mut spec = LauncherSpec::new("openclaw", "OpenClaw", program).with(
        "ai",
        "✂",
        "OpenClaw AI agent desktop · yes, the crab",
    );
    spec.args = args;
    Some(spec)
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::fs::File;

    fn make_exec(path: &Path) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        File::create(path).unwrap();
        fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
    }

    fn spec(program: PathBuf) -> LauncherSpec {
        let mut s = LauncherSpec::new("t", "T", program);
        s.args = vec!["--flag".into()];
        s
    }

    #[test]
    fn finds_programs_on_path() {
        let tmp = tempfile::tempdir().unwrap();
        make_exec(&tmp.path().join("bin/tool"));
        let path_var = format!("/nope::{}", tmp.path().join("bin").display());
        assert_eq!(
            find_in_path("tool", &path_var),
            Some(tmp.path().join("bin/tool"))
        );
        assert_eq!(find_in_path("absent", &path_var), None);
    }

    #[test]
    fn non_executable_file_is_not_ready() {
        let tmp = tempfile::tempdir().unwrap();
        let plain = tmp.path().join("plain");
        File::create(&plain).unwrap();
        assert!(matches!(
            spec(plain).availability(),
            Availability::Missing(_)
        ));
    }

    #[test]
    fn requires_file_gates_availability() {
        let tmp = tempfile::tempdir().unwrap();
        let prog = tmp.path().join("run");
        make_exec(&prog);
        let mut s = spec(prog);
        assert_eq!(s.availability(), Availability::Ready);
        s.requires = Some(tmp.path().join("dist/index.html"));
        assert!(matches!(s.availability(), Availability::Missing(m) if m.contains("dist")));
    }

    #[test]
    fn empty_program_is_reported() {
        assert_eq!(
            spec(PathBuf::new()).availability(),
            Availability::Missing("program not configured".into())
        );
    }

    #[test]
    fn discovers_only_built_jne_folders() {
        let tmp = tempfile::tempdir().unwrap();
        let p = tmp.path();
        make_exec(&p.join("javohir-jne-a/run-preview"));
        make_exec(&p.join("javohir-jne-a/build-release/javohir"));
        make_exec(&p.join("javohir-jne-z/run-preview"));
        make_exec(&p.join("other/run-preview"));
        make_exec(&p.join("other/build-release/javohir"));
        assert_eq!(discover_jne(p), Some(p.join("javohir-jne-a")));
    }

    #[test]
    fn command_line_is_for_display() {
        assert_eq!(
            spec(PathBuf::from("/bin/x")).command_line(),
            "/bin/x --flag"
        );
    }

    #[test]
    fn desktop_exec_simple_and_field_codes() {
        let tmp = tempfile::tempdir().unwrap();
        let app = tmp.path().join("App.AppImage");
        make_exec(&app);
        let content = format!(
            "[Desktop Entry]\nName=X\nExec={} --flag %U\n[Desktop Action new]\nExec=/bin/evil\n",
            app.display()
        );
        let (prog, args) = parse_desktop_exec(&content, "").unwrap();
        assert_eq!(prog, app);
        assert_eq!(args, vec!["--flag"]);
    }

    #[test]
    fn desktop_exec_rejects_shell_syntax_and_missing_programs() {
        let quoted = "[Desktop Entry]\nExec=sh -c \"echo hi\"\n";
        assert!(parse_desktop_exec(quoted, "/usr/bin").is_none());
        assert!(parse_desktop_exec("[Desktop Entry]\nExec=/bin/a; /bin/b\n", "").is_none());
        assert!(parse_desktop_exec("[Desktop Entry]\nExec=/no/such/app\n", "").is_none());
        assert!(parse_desktop_exec("[Other]\nExec=/bin/true\n", "").is_none());
    }

    #[test]
    fn optional_apps_only_registered_when_installed() {
        let tmp = tempfile::tempdir().unwrap();
        let bin = tmp.path().join("bin");
        make_exec(&bin.join("steam"));
        make_exec(&bin.join("thunar"));
        let specs = default_specs(tmp.path(), &bin.display().to_string());
        let ids: Vec<&str> = specs.iter().map(|s| s.id.as_str()).collect();
        assert_eq!(ids, vec!["jne", "cubelab", "steam", "files"]);
        let files = specs.iter().find(|s| s.id == "files").unwrap();
        assert_eq!(files.args, vec![tmp.path().display().to_string()]);
    }

    #[test]
    fn openclaw_detected_from_desktop_file() {
        let tmp = tempfile::tempdir().unwrap();
        let image = tmp.path().join(".local/opt/openclaw/OpenClaw.AppImage");
        make_exec(&image);
        let apps = tmp.path().join(".local/share/applications");
        fs::create_dir_all(&apps).unwrap();
        fs::write(
            apps.join("openclaw.desktop"),
            format!("[Desktop Entry]\nExec={}\n", image.display()),
        )
        .unwrap();
        let specs = default_specs(tmp.path(), "");
        let claw = specs.iter().find(|s| s.id == "openclaw").unwrap();
        assert_eq!(claw.program, image);
        assert_eq!(claw.availability(), Availability::Ready);
    }
}
