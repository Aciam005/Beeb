use crate::models::JavaInstallation;
use crate::services::canonical_display_path;
use regex::Regex;
use std::collections::HashSet;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;
use walkdir::WalkDir;

#[derive(Debug, Clone, PartialEq, Eq)]
struct ParsedJava {
    version: String,
    major: u32,
    vendor: String,
}

pub fn discover_java() -> Vec<JavaInstallation> {
    let mut candidates: Vec<(PathBuf, String)> = Vec::new();
    collect_environment_candidates(&mut candidates);
    collect_platform_candidates(&mut candidates);

    let mut seen = HashSet::new();
    let mut installations = Vec::new();
    for (candidate, source) in candidates {
        let path = canonical_display_path(&candidate).unwrap_or(candidate);
        if !seen.insert(path.clone()) {
            continue;
        }
        let Some(parsed) = probe_java(&path) else {
            continue;
        };
        installations.push(JavaInstallation {
            path,
            version: parsed.version,
            major: parsed.major,
            vendor: parsed.vendor,
            source,
        });
    }

    installations.sort_by(|a, b| {
        b.major
            .cmp(&a.major)
            .then_with(|| a.vendor.cmp(&b.vendor))
            .then_with(|| a.path.cmp(&b.path))
    });
    installations
}

fn collect_environment_candidates(candidates: &mut Vec<(PathBuf, String)>) {
    let exe = java_exe_name();
    if let Some(path) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&path) {
            push_candidate(candidates, dir.join(exe), "PATH");
        }
    }
    if let Some(java_home) = std::env::var_os("JAVA_HOME") {
        push_candidate(
            candidates,
            PathBuf::from(java_home).join("bin").join(exe),
            "JAVA_HOME",
        );
    }
}

fn java_exe_name() -> &'static str {
    if cfg!(windows) {
        "java.exe"
    } else {
        "java"
    }
}

fn push_candidate(candidates: &mut Vec<(PathBuf, String)>, path: PathBuf, source: &str) {
    if path.is_file() {
        candidates.push((path, source.to_string()));
    }
}

fn scan_root(root: &Path, max_depth: usize, source: &str, candidates: &mut Vec<(PathBuf, String)>) {
    if !root.is_dir() {
        return;
    }
    let exe = OsStr::new(java_exe_name());
    for entry in WalkDir::new(root)
        .max_depth(max_depth)
        .follow_links(false)
        .into_iter()
        .filter_map(Result::ok)
    {
        if entry.file_type().is_file()
            && entry.file_name() == exe
            && entry.path().parent().and_then(Path::file_name) == Some(OsStr::new("bin"))
        {
            push_candidate(candidates, entry.into_path(), source);
        }
    }
}

#[cfg(target_os = "windows")]
fn collect_platform_candidates(candidates: &mut Vec<(PathBuf, String)>) {
    if let Some(program_files) = std::env::var_os("ProgramFiles") {
        let base = PathBuf::from(program_files);
        for folder in [
            "Java",
            "Eclipse Adoptium",
            "Microsoft",
            "Zulu",
            "BellSoft",
            "Amazon Corretto",
        ] {
            scan_root(&base.join(folder), 3, folder, candidates);
        }
    }

    let home = dirs::home_dir();
    if let Some(home) = &home {
        scan_root(&home.join(".jdks"), 3, ".jdks", candidates);
    }

    let mut scoop_roots = Vec::new();
    if let Some(home) = &home {
        scoop_roots.push(home.join("scoop").join("apps"));
    }
    if let Some(scoop) = std::env::var_os("SCOOP") {
        scoop_roots.push(PathBuf::from(scoop).join("apps"));
    }
    if let Some(scoop) = std::env::var_os("SCOOP_GLOBAL") {
        scoop_roots.push(PathBuf::from(scoop).join("apps"));
    }

    let exe = java_exe_name();
    for apps_root in scoop_roots {
        let Ok(apps) = std::fs::read_dir(&apps_root) else {
            continue;
        };
        for app in apps.filter_map(Result::ok) {
            let app_dir = app.path();
            push_candidate(
                candidates,
                app_dir.join("current").join("bin").join(exe),
                "Scoop",
            );
            scan_root(&app_dir, 3, "Scoop", candidates);
        }
    }
}

#[cfg(target_os = "macos")]
fn collect_platform_candidates(candidates: &mut Vec<(PathBuf, String)>) {
    scan_root(
        Path::new("/Library/Java/JavaVirtualMachines"),
        5,
        "macOS",
        candidates,
    );
    for opt in ["/opt/homebrew/opt", "/usr/local/opt"] {
        let Ok(entries) = std::fs::read_dir(opt) else {
            continue;
        };
        for entry in entries.filter_map(Result::ok) {
            if entry.file_name().to_string_lossy().starts_with("openjdk") {
                push_candidate(
                    candidates,
                    entry.path().join("bin").join("java"),
                    "Homebrew",
                );
            }
        }
    }
}

#[cfg(target_os = "linux")]
fn collect_platform_candidates(candidates: &mut Vec<(PathBuf, String)>) {
    scan_root(Path::new("/usr/lib/jvm"), 3, "Linux JVM", candidates);
    if let Some(home) = dirs::home_dir() {
        let sdkman = home.join(".sdkman").join("candidates").join("java");
        push_candidate(
            candidates,
            sdkman.join("current").join("bin").join("java"),
            "SDKMAN",
        );
        scan_root(&sdkman, 3, "SDKMAN", candidates);
    }
}

#[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "linux")))]
fn collect_platform_candidates(_candidates: &mut Vec<(PathBuf, String)>) {}

pub fn probe_java_at(path: &Path) -> Option<JavaInstallation> {
    let canonical = canonical_display_path(path).unwrap_or_else(|_| path.to_path_buf());
    if !canonical.is_file() {
        return None;
    }
    let parsed = probe_java(&canonical)?;
    Some(JavaInstallation {
        path: canonical,
        version: parsed.version,
        major: parsed.major,
        vendor: parsed.vendor,
        source: "Custom".to_string(),
    })
}

fn probe_java(path: &Path) -> Option<ParsedJava> {
    let mut command = Command::new(path);
    command.arg("-version");
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x08000000);
    }
    let output = command.output().ok()?;
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    let text = if stderr.trim().is_empty() {
        stdout.into_owned()
    } else {
        format!("{stderr}\n{stdout}")
    };
    parse_java_version(&text)
}

fn parse_java_version(output: &str) -> Option<ParsedJava> {
    static VERSION_RE: OnceLock<Regex> = OnceLock::new();
    let regex = VERSION_RE.get_or_init(|| {
        Regex::new(r#"(?i)version\s+"([^"]+)""#).expect("valid Java version regex")
    });
    let version = regex.captures(output)?.get(1)?.as_str().trim().to_string();
    let major = parse_major(&version)?;

    let lower = output.to_ascii_lowercase();
    let vendor = if lower.contains("temurin") || lower.contains("adoptium") {
        "Eclipse Temurin"
    } else if lower.contains("graalvm") {
        "GraalVM"
    } else if lower.contains("microsoft") {
        "Microsoft"
    } else if lower.contains("zulu") || lower.contains("azul") {
        "Azul Zulu"
    } else if lower.contains("bellsoft") || lower.contains("liberica") {
        "BellSoft Liberica"
    } else if lower.contains("corretto") || lower.contains("amazon") {
        "Amazon Corretto"
    } else if lower.contains("sapmachine") {
        "SAP SapMachine"
    } else if lower.contains("semeru") || lower.contains("ibm") {
        "IBM Semeru"
    } else if lower.contains("oracle") || lower.contains("java(tm)") {
        "Oracle"
    } else if lower.contains("openjdk") {
        "OpenJDK"
    } else {
        "Unknown"
    };

    Some(ParsedJava {
        version,
        major,
        vendor: vendor.to_string(),
    })
}

fn parse_major(version: &str) -> Option<u32> {
    let core = version.split(['-', '+']).next().unwrap_or(version);
    let major = if let Some(rest) = core.strip_prefix("1.") {
        rest.split('.').next()?
    } else {
        let digits: String = core.chars().take_while(char::is_ascii_digit).collect();
        return digits.parse::<u32>().ok().filter(|major| *major > 0);
    };
    major.parse::<u32>().ok().filter(|major| *major > 0)
}

pub fn recommended_java_major(mc_version: &str) -> Option<u32> {
    let (minor, patch) = parse_mc_version(mc_version)?;
    if (minor, patch) >= (20, 5) {
        Some(21)
    } else if (minor, patch) >= (18, 0) {
        Some(17)
    } else if minor == 17 {
        Some(16)
    } else {
        Some(8)
    }
}

pub fn java_mismatch_warning(mc_version: &str, java_major: u32) -> Option<String> {
    let recommended = recommended_java_major(mc_version)?;
    if recommended == java_major {
        None
    } else {
        Some(format!(
            "Minecraft {mc_version} recommends Java {recommended}, but Java {java_major} is selected."
        ))
    }
}

fn parse_mc_version(mc_version: &str) -> Option<(u32, u32)> {
    static MC_RE: OnceLock<Regex> = OnceLock::new();
    let regex = MC_RE.get_or_init(|| {
        Regex::new(r"^1\.(\d+)(?:\.(\d+))?").expect("valid Minecraft version regex")
    });
    let captures = regex.captures(mc_version.trim())?;
    let minor = captures.get(1)?.as_str().parse().ok()?;
    let patch = captures
        .get(2)
        .map_or(Some(0), |value| value.as_str().parse().ok())?;
    Some((minor, patch))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_java_8_oracle_output() {
        let output = "java version \"1.8.0_401\"\nJava(TM) SE Runtime Environment (build 1.8.0_401-b10)\nJava HotSpot(TM) 64-Bit Server VM (build 25.401-b10, mixed mode)";
        assert_eq!(
            parse_java_version(output),
            Some(ParsedJava {
                version: "1.8.0_401".to_string(),
                major: 8,
                vendor: "Oracle".to_string(),
            })
        );
    }

    #[test]
    fn parses_newer_vendors() {
        let temurin = "openjdk version \"21.0.5\" 2024-10-15 LTS\nOpenJDK Runtime Environment Temurin-21.0.5+11 (build 21.0.5+11-LTS)";
        assert_eq!(parse_java_version(temurin).unwrap().major, 21);
        assert_eq!(
            parse_java_version(temurin).unwrap().vendor,
            "Eclipse Temurin"
        );

        let microsoft = "openjdk version \"17.0.10\" 2024-01-16 LTS\nOpenJDK Runtime Environment Microsoft-1234567 (build 17.0.10+7-LTS)";
        assert_eq!(parse_java_version(microsoft).unwrap().major, 17);
        assert_eq!(parse_java_version(microsoft).unwrap().vendor, "Microsoft");

        let graal = "openjdk version \"21.0.2\" 2024-01-16\nOpenJDK Runtime Environment GraalVM CE 21.0.2+13.1 (build 21.0.2+13-jvmci-23.1-b30)";
        assert_eq!(parse_java_version(graal).unwrap().vendor, "GraalVM");

        let zulu = "openjdk version \"17.0.9\" 2023-10-17 LTS\nOpenJDK Runtime Environment Zulu17.46+19-CA (build 17.0.9+8-LTS)";
        assert_eq!(parse_java_version(zulu).unwrap().vendor, "Azul Zulu");
    }

    #[test]
    fn rejects_output_without_a_version() {
        assert_eq!(parse_java_version("not a java runtime"), None);
        assert_eq!(parse_java_version("java version \"\"\n"), None);
    }

    #[test]
    fn recommends_java_major_by_minecraft_version() {
        assert_eq!(recommended_java_major("1.7.10"), Some(8));
        assert_eq!(recommended_java_major("1.16.5"), Some(8));
        assert_eq!(recommended_java_major("1.17"), Some(16));
        assert_eq!(recommended_java_major("1.17.1"), Some(16));
        assert_eq!(recommended_java_major("1.18"), Some(17));
        assert_eq!(recommended_java_major("1.20.4"), Some(17));
        assert_eq!(recommended_java_major("1.20.5"), Some(21));
        assert_eq!(recommended_java_major("1.20.5-pre1"), Some(21));
        assert_eq!(recommended_java_major("1.21.1"), Some(21));
        assert_eq!(recommended_java_major("24w14a"), None);
    }

    #[test]
    fn discovery_returns_unique_installations_sorted_by_major() {
        let installations = discover_java();
        let unique: HashSet<PathBuf> = installations.iter().map(|item| item.path.clone()).collect();
        assert_eq!(unique.len(), installations.len());
        assert!(installations
            .windows(2)
            .all(|pair| pair[0].major >= pair[1].major));
    }

    #[test]
    fn warns_only_on_a_mismatch() {
        assert_eq!(java_mismatch_warning("1.21.1", 21), None);
        assert!(java_mismatch_warning("1.21.1", 17)
            .unwrap()
            .contains("Java 21"));
        assert_eq!(java_mismatch_warning("1.17.1", 16), None);
        assert_eq!(java_mismatch_warning("24w14a", 21), None);
    }
}
