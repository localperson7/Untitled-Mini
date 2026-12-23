//! Curated Windows executables in known install locations. No shell or disk-wide scan.
use super::spec::LauncherSpec;
#[cfg(test)]
use std::path::Path;
use std::path::PathBuf;

#[derive(Default)]
struct Roots {
    system: Option<PathBuf>,
    program_files: Vec<PathBuf>,
    local_app_data: Option<PathBuf>,
}

fn specs_for(roots: &Roots) -> Vec<LauncherSpec> {
    let mut entries: Vec<(&str, &str, Vec<PathBuf>)> = Vec::new();
    let mut exe = |id: &'static str, name: &'static str, rel: &str| {
        entries.push((
            id,
            name,
            roots
                .program_files
                .iter()
                .map(|root| root.join(rel))
                .collect(),
        ));
    };
    exe(
        "win-edge",
        "Microsoft Edge",
        "Microsoft/Edge/Application/msedge.exe",
    );
    exe(
        "win-chrome",
        "Google Chrome",
        "Google/Chrome/Application/chrome.exe",
    );
    exe(
        "win-firefox",
        "Mozilla Firefox",
        "Mozilla Firefox/firefox.exe",
    );
    exe("win-steam", "Steam", "Steam/steam.exe");
    exe("win-vlc", "VLC", "VideoLAN/VLC/vlc.exe");
    exe("win-7zip", "7-Zip", "7-Zip/7zFM.exe");
    if let Some(local) = &roots.local_app_data
        && let Some((_, _, candidates)) = entries.iter_mut().find(|(id, _, _)| *id == "win-chrome")
    {
        candidates.push(local.join("Google/Chrome/Application/chrome.exe"));
    }
    if let Some(system) = &roots.system {
        entries.push((
            "win-explorer",
            "File Explorer",
            vec![system.join("explorer.exe")],
        ));
        entries.push((
            "win-notepad",
            "Notepad",
            vec![system.join("System32/notepad.exe")],
        ));
    }
    entries
        .into_iter()
        .filter_map(|(id, name, paths)| {
            let path = paths.into_iter().find(|path| path.is_file())?;
            let mut spec = LauncherSpec::new(id, name, path);
            spec.description = "Detected in a known Windows location".into();
            spec.category = "windows".into();
            Some(spec)
        })
        .collect()
}

#[cfg(windows)]
pub(super) fn discover(path_var: &str) -> Vec<LauncherSpec> {
    let var = |key| {
        std::env::var_os(key)
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
    };
    let roots = Roots {
        system: var("SystemRoot"),
        program_files: [var("ProgramFiles"), var("ProgramFiles(x86)")]
            .into_iter()
            .flatten()
            .collect(),
        local_app_data: var("LOCALAPPDATA"),
    };
    let mut specs = specs_for(&roots);
    if let Some(path) = super::spec::find_in_path("wt.exe", path_var) {
        let mut spec = LauncherSpec::new("win-terminal", "Windows Terminal", path);
        spec.description = "Detected on PATH".into();
        spec.category = "windows".into();
        specs.push(spec);
    }
    specs
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    fn touch(path: &Path) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, b"").unwrap();
    }
    #[test]
    fn curated_discovery_keeps_unicode_paths_and_stable_ids() {
        let tmp = tempfile::tempdir().unwrap();
        let pf = tmp.path().join("Program Files 测试");
        let other = tmp.path().join("Program Files (x86)");
        let sys = tmp.path().join("Windows");
        touch(&pf.join("Mozilla Firefox/firefox.exe"));
        touch(&other.join("Mozilla Firefox/firefox.exe"));
        touch(&sys.join("explorer.exe"));
        let roots = Roots {
            system: Some(sys.clone()),
            program_files: vec![pf.clone(), other],
            local_app_data: None,
        };
        let specs = specs_for(&roots);
        assert_eq!(
            specs.iter().map(|s| s.id.as_str()).collect::<Vec<_>>(),
            vec!["win-firefox", "win-explorer"]
        );
        assert_eq!(specs[0].program, pf.join("Mozilla Firefox/firefox.exe"));
        assert_eq!(specs[1].program, sys.join("explorer.exe"));
    }
    #[test]
    fn ignores_missing_and_unrelated_executables() {
        let tmp = tempfile::tempdir().unwrap();
        touch(&tmp.path().join("random.exe"));
        assert!(
            specs_for(&Roots {
                program_files: vec![tmp.path().to_owned()],
                ..Roots::default()
            })
            .is_empty()
        );
    }
}
