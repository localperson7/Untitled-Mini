//! Optional user config at `$XDG_CONFIG_HOME/nexus-mini/config.toml`.
//! A missing file is normal; a broken file falls back to defaults with a warning.

use std::fs;
use std::path::{Path, PathBuf};

use serde::Deserialize;

use crate::launcher::{LauncherSpec, default_specs, find_in_path};
use crate::ollama;

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct FileConfig {
    #[serde(default)]
    ollama: OllamaSection,
    #[serde(default, rename = "launcher")]
    launchers: Vec<LauncherEntry>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct OllamaSection {
    url: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct LauncherEntry {
    id: String,
    name: Option<String>,
    description: Option<String>,
    program: String,
    #[serde(default)]
    args: Vec<String>,
    cwd: Option<String>,
    url: Option<String>,
    requires: Option<String>,
    category: Option<String>,
    icon: Option<String>,
}

#[derive(Debug, Clone)]
pub struct Config {
    pub ollama_url: String,
    pub launchers: Vec<LauncherSpec>,
    pub path: PathBuf,
    pub loaded_from_file: bool,
    pub warning: Option<String>,
}

pub struct Env {
    pub home: PathBuf,
    pub xdg_config: Option<PathBuf>,
    pub path_var: String,
}

impl Env {
    pub fn from_process() -> Self {
        let var = |k: &str| std::env::var(k).ok().filter(|v| !v.is_empty());
        Self {
            home: var("HOME")
                .or_else(|| var("USERPROFILE"))
                .map_or_else(|| PathBuf::from("."), PathBuf::from),
            xdg_config: var("XDG_CONFIG_HOME").map(PathBuf::from),
            path_var: var("PATH").unwrap_or_default(),
        }
    }

    pub fn config_path(&self) -> PathBuf {
        platform_config_base(&self.home, self.xdg_config.clone())
            .or_else(|| self.xdg_config.clone())
            .unwrap_or_else(|| self.home.join(".config"))
            .join("nexus-mini/config.toml")
    }
}

fn platform_config_base(home: &Path, _xdg: Option<PathBuf>) -> Option<PathBuf> {
    #[cfg(windows)]
    {
        std::env::var_os("APPDATA")
            .map(PathBuf::from)
            .or_else(|| Some(home.join("AppData/Roaming")))
    }
    #[cfg(target_os = "macos")]
    {
        Some(home.join("Library/Application Support"))
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        let _ = home;
        None
    }
}

pub fn state_dir(home: &Path) -> PathBuf {
    #[cfg(any(windows, target_os = "macos"))]
    {
        platform_config_base(home, None)
            .unwrap_or_else(|| home.to_path_buf())
            .join("nexus-mini")
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    std::env::var_os("XDG_STATE_HOME")
        .filter(|v| !v.is_empty())
        .map_or_else(|| home.join(".local/state"), PathBuf::from)
        .join("nexus-mini")
}

pub fn load(env: &Env) -> Config {
    let path = env.config_path();
    let text = fs::read_to_string(&path).ok();
    let mut config = from_str(text.as_deref().unwrap_or(""), env);
    config.loaded_from_file = text.is_some() && config.warning.is_none();
    config.path = path;
    config
}

/// Builds a config from TOML text (empty text = defaults).
pub fn from_str(text: &str, env: &Env) -> Config {
    let (file, mut warning) = match toml::from_str::<FileConfig>(text) {
        Ok(file) => (file, None),
        Err(e) => (
            FileConfig::default(),
            Some(format!("config ignored: {}", first_line(&e.to_string()))),
        ),
    };

    // v0.2 talks only to the local Ollama instance. A configured URL is
    // honoured only if it still points at this machine.
    let ollama_url = match file.ollama.url.as_deref().map(ollama::normalize_base_url) {
        Some(url) if ollama::is_loopback_url(&url) => url,
        Some(url) => {
            warning.get_or_insert(format!(
                "Ollama URL {url} ignored: use a local HTTP endpoint"
            ));
            ollama::DEFAULT_URL.to_string()
        }
        None => ollama::DEFAULT_URL.to_string(),
    };

    let mut launchers = default_specs(&env.home, &env.path_var);
    for entry in file.launchers {
        let mut spec = entry.into_spec(&env.home);
        if spec.program.components().count() == 1
            && let Some(name) = spec.program.to_str()
            && let Some(path) = find_in_path(name, &env.path_var)
        {
            spec.program = path;
        }
        match launchers.iter_mut().find(|l| l.id == spec.id) {
            Some(existing) => *existing = spec,
            None => launchers.push(spec),
        }
    }

    Config {
        ollama_url,
        launchers,
        path: PathBuf::new(),
        loaded_from_file: false,
        warning,
    }
}

impl LauncherEntry {
    fn into_spec(self, home: &Path) -> LauncherSpec {
        let name = self.name.unwrap_or_else(|| self.id.clone());
        let mut spec = LauncherSpec::new(&self.id, &name, expand_home(&self.program, home));
        spec.description = self.description.unwrap_or_else(|| "Custom shortcut".into());
        spec.category = self.category.unwrap_or_else(|| "custom".into());
        if let Some(icon) = self.icon.filter(|i| !i.trim().is_empty()) {
            spec.icon = icon.chars().take(1).collect();
        }
        spec.args = self.args;
        spec.cwd = self.cwd.as_deref().map(|c| expand_home(c, home));
        spec.url = self.url;
        spec.requires = self.requires.as_deref().map(|r| expand_home(r, home));
        spec
    }
}

pub fn expand_home(path: &str, home: &Path) -> PathBuf {
    match path.strip_prefix("~/") {
        Some(rest) => home.join(rest),
        None if path == "~" => home.to_path_buf(),
        None => PathBuf::from(path),
    }
}

fn first_line(text: &str) -> &str {
    text.lines().next().unwrap_or(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env() -> Env {
        Env {
            home: PathBuf::from("/nonexistent-home"),
            xdg_config: None,
            path_var: String::new(),
        }
    }

    #[cfg(not(windows))]
    #[test]
    fn empty_config_gives_defaults() {
        let cfg = from_str("", &env());
        assert_eq!(cfg.ollama_url, ollama::DEFAULT_URL);
        let ids: Vec<&str> = cfg.launchers.iter().map(|l| l.id.as_str()).collect();
        assert_eq!(ids, vec!["jne", "cubelab"]);
        assert!(cfg.warning.is_none());
    }

    #[test]
    fn remote_ollama_url_is_refused() {
        let cfg = from_str("[ollama]\nurl = \"http://gpu-box:11434\"", &env());
        assert_eq!(cfg.ollama_url, ollama::DEFAULT_URL);
        assert!(cfg.warning.unwrap().contains("local HTTP"));
    }

    #[test]
    fn local_ollama_url_is_accepted() {
        let cfg = from_str("[ollama]\nurl = \"localhost:11434\"", &env());
        assert_eq!(cfg.ollama_url, "http://localhost:11434");
        assert!(cfg.warning.is_none());
    }

    #[cfg(not(windows))]
    #[test]
    fn file_overrides_and_extends_launchers() {
        let toml = r#"
            [[launcher]]
            id = "jne"
            program = "~/apps/jne/run-ai"
            cwd = "~/apps/jne"

            [[launcher]]
            id = "btop"
            name = "btop"
            program = "/usr/bin/btop"
            category = "tools"
            icon = "▲x"
        "#;
        let cfg = from_str(toml, &env());
        assert_eq!(cfg.launchers.len(), 3);
        let jne = &cfg.launchers[0];
        assert_eq!(
            jne.program,
            PathBuf::from("/nonexistent-home/apps/jne/run-ai")
        );
        assert_eq!(jne.name, "jne");
        let btop = &cfg.launchers[2];
        assert_eq!(btop.id, "btop");
        assert_eq!(btop.category, "tools");
        assert_eq!(btop.icon, "▲");
    }

    #[cfg(not(windows))]
    #[test]
    fn broken_config_falls_back_with_warning() {
        let cfg = from_str("[[launcher]]\nid = 5", &env());
        assert!(cfg.warning.is_some());
        assert_eq!(cfg.launchers.len(), 2);
    }

    #[test]
    fn unknown_keys_are_reported() {
        let cfg = from_str("[ollama]\nadress = \"x\"", &env());
        assert!(cfg.warning.unwrap().contains("config ignored"));
    }

    #[test]
    fn expands_tilde_only_at_start() {
        let home = Path::new("/h");
        assert_eq!(expand_home("~/x", home), home.join("x"));
        assert_eq!(expand_home("~", home), PathBuf::from("/h"));
        assert_eq!(expand_home("/a/~/b", home), PathBuf::from("/a/~/b"));
    }
}

#[cfg(all(test, windows))]
mod windows_tests {
    use super::*;
    #[test]
    fn resolves_configured_executable_on_path() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("tool.exe");
        std::fs::write(&path, b"").unwrap();
        let env = Env {
            home: tmp.path().to_path_buf(),
            xdg_config: None,
            path_var: tmp.path().to_string_lossy().into_owned(),
        };
        let cfg = from_str("[[launcher]]\nid = 'test-tool'\nprogram = 'tool'", &env);
        assert_eq!(
            cfg.launchers
                .iter()
                .find(|s| s.id == "test-tool")
                .unwrap()
                .program,
            path
        );
    }
}
