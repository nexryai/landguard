use anyhow::{Context, Result, bail, ensure};
use landlock::{
    ABI, Access, AccessFs, CompatLevel, Compatible, PathBeneath, Ruleset, RulesetAttr,
    RulesetCreatedAttr, RulesetStatus,
};
use rustix::fs::{FileType, Mode, OFlags, fstat, mkdirat, open, openat};
use rustix::io::Errno;
use serde::Deserialize;
use std::collections::BTreeMap;
use std::env;
use std::ffi::OsString;
use std::fs::File;
use std::os::fd::OwnedFd;
use std::os::unix::{fs::MetadataExt, process::CommandExt};
use std::path::{Component, Path, PathBuf};
use std::process::Command;

const PROFILE_DIR: &str = "/etc/landguard/rules.d";

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
struct Profile {
    version: u32,
    command: PathBuf,
    #[serde(default)]
    args: Vec<String>,
    #[serde(default)]
    environment_paths: BTreeMap<String, PathBuf>,
    filesystem: Vec<Rule>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
struct Rule {
    path: PathBuf,
    access: Vec<FileAccess>,
    #[serde(default)]
    missing: Missing,
    #[serde(default)]
    follow_symlinks: bool,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "kebab-case")]
enum FileAccess {
    Read,
    List,
    ReadFile,
    Execute,
    WriteFile,
    Truncate,
    CreateFile,
    CreateDirectory,
    CreateSocket,
    CreateSymlink,
    RemoveFile,
    RemoveDirectory,
    Refer,
    ReadWrite,
    DeviceIoctl,
}

#[derive(Clone, Copy, Default, Deserialize, PartialEq)]
#[serde(rename_all = "kebab-case")]
enum Missing {
    #[default]
    Error,
    Skip,
    CreateDirectory,
}

fn main() {
    if let Err(error) = run() {
        eprintln!("landguard: {error:#}");
        std::process::exit(1);
    }
}

fn run() -> Result<()> {
    let mut args = env::args_os().skip(1);
    let id = args
        .next()
        .context("usage: landguard APP_ID [--] [ARG ...]")?;
    let id = id.to_str().context("AppId must be ASCII")?;
    ensure!(
        !id.is_empty()
            && id.len() <= 255
            && id.split('.').all(|part| !part.is_empty())
            && id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"_.-".contains(&b)),
        "invalid AppId"
    );

    let profile_path = Path::new(PROFILE_DIR).join(format!("{id}.yaml"));
    let fd = open_path(&profile_path, false, false)
        .with_context(|| format!("open {}", profile_path.display()))?;
    let file = File::from(fd);
    let metadata = file.metadata()?;
    ensure!(
        metadata.is_file() && metadata.uid() == 0 && metadata.mode() & 0o022 == 0,
        "profile must be a root-owned regular file without group or other write access"
    );
    let profile: Profile = serde_yaml_ng::from_reader(file)?;
    ensure!(
        profile.version == 1,
        "unsupported profile version {}",
        profile.version
    );
    ensure!(profile.command.is_absolute(), "command must be absolute");

    let environment = profile
        .environment_paths
        .into_iter()
        .map(|(key, path)| Ok((key, expand_path(&path)?)))
        .collect::<Result<Vec<_>>>()?;
    let abi = filesystem_abi()?;
    let handled = AccessFs::from_all(abi);
    let mut ruleset = Ruleset::default()
        .set_compatibility(CompatLevel::HardRequirement)
        .handle_access(handled)?
        .create()?;

    for rule in profile.filesystem {
        let path = expand_path(&rule.path)?;
        ensure!(
            !rule.access.is_empty(),
            "no access rights for {}",
            path.display()
        );
        ensure!(
            !(rule.follow_symlinks && rule.missing == Missing::CreateDirectory),
            "cannot create a directory through symlinks: {}",
            path.display()
        );
        let fd = match open_rule(&path, &rule) {
            Ok(fd) => fd,
            Err(Errno::NOENT) if rule.missing == Missing::Skip => continue,
            Err(error) => {
                return Err(error).with_context(|| format!("open rule {}", path.display()));
            }
        };
        let directory = FileType::from_raw_mode(fstat(&fd)?.st_mode) == FileType::Directory;
        let mut rights = landlock::BitFlags::empty();
        for access in rule.access {
            // Older kernels already allow device ioctls, since they cannot mediate them.
            if matches!(access, FileAccess::DeviceIoctl) && !handled.contains(AccessFs::IoctlDev) {
                continue;
            }
            rights |= access.rights(directory);
        }
        ensure!(
            !rights.is_empty() && handled.contains(rights),
            "invalid or unsupported rights for {}",
            path.display()
        );
        ruleset = ruleset
            .add_rule(PathBeneath::new(fd, rights))
            .with_context(|| format!("assign rights to {}", path.display()))?;
    }

    let status = ruleset.restrict_self()?;
    ensure!(
        status.ruleset == RulesetStatus::FullyEnforced && status.no_new_privs,
        "the kernel did not fully enforce the Landlock ruleset"
    );
    close_inherited_descriptors()?;

    let args: Vec<_> = args.collect();
    let args = args.strip_prefix(&[OsString::from("--")]).unwrap_or(&args);
    let error = Command::new(&profile.command)
        .args(profile.args)
        .args(args)
        .envs(environment)
        .exec();
    Err(error).with_context(|| format!("launch {}", profile.command.display()))
}

fn filesystem_abi() -> Result<ABI> {
    // A version query takes a null attribute, zero size, and the version flag.
    let version = unsafe { libc::syscall(libc::SYS_landlock_create_ruleset, 0, 0, 1) };
    if version >= 5 {
        Ok(ABI::V5)
    } else if version >= 3 {
        Ok(ABI::V3)
    } else {
        bail!("Landlock ABI 3 or later is required (filesystem truncation must be mediated)")
    }
}

fn close_inherited_descriptors() -> Result<()> {
    // Mark inherited descriptors beyond stdin, stdout and stderr close-on-exec.
    let result = unsafe {
        libc::syscall(
            libc::SYS_close_range,
            3u32,
            u32::MAX,
            libc::CLOSE_RANGE_CLOEXEC,
        )
    };
    if result != 0 {
        return Err(std::io::Error::last_os_error()).context("close inherited file descriptors");
    }
    Ok(())
}

fn expand_path(path: &Path) -> Result<PathBuf> {
    let mut components = path.components();
    let first = components.next().context("empty rule path")?;
    let mut expanded = match first {
        Component::RootDir => PathBuf::from("/"),
        Component::Normal(variable) => {
            let base = match variable.to_str().unwrap_or_default() {
                "~" | "$HOME" | "${HOME}" => required_env("HOME")?,
                "$XDG_CONFIG_HOME" | "${XDG_CONFIG_HOME}" => {
                    xdg_home("XDG_CONFIG_HOME", ".config")?
                }
                "$XDG_CACHE_HOME" | "${XDG_CACHE_HOME}" => xdg_home("XDG_CACHE_HOME", ".cache")?,
                "$XDG_DATA_HOME" | "${XDG_DATA_HOME}" => xdg_home("XDG_DATA_HOME", ".local/share")?,
                "$XDG_STATE_HOME" | "${XDG_STATE_HOME}" => {
                    xdg_home("XDG_STATE_HOME", ".local/state")?
                }
                "$XDG_RUNTIME_DIR" | "${XDG_RUNTIME_DIR}" => env::var_os("XDG_RUNTIME_DIR")
                    .filter(|value| !value.is_empty())
                    .map_or_else(
                        || {
                            PathBuf::from(format!(
                                "/run/user/{}",
                                rustix::process::getuid().as_raw()
                            ))
                        },
                        PathBuf::from,
                    ),
                _ => bail!(
                    "expected an absolute path or supported home variable: {}",
                    path.display()
                ),
            };
            ensure!(
                base.is_absolute(),
                "path variable must be absolute: {}",
                path.display()
            );
            base
        }
        _ => bail!("invalid rule path: {}", path.display()),
    };
    for component in components {
        ensure!(
            matches!(component, Component::Normal(_)),
            "invalid path component: {}",
            path.display()
        );
        expanded.push(component);
    }
    ensure!(
        !expanded
            .components()
            .any(|component| component == Component::ParentDir),
        "parent traversal in expanded rule: {}",
        expanded.display()
    );
    Ok(expanded)
}

fn required_env(name: &str) -> Result<PathBuf> {
    env::var_os(name)
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .with_context(|| format!("{name} is unset"))
}

fn xdg_home(name: &str, fallback: &str) -> Result<PathBuf> {
    if let Some(path) = env::var_os(name)
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
    {
        return Ok(path);
    }
    Ok(required_env("HOME")?.join(fallback))
}

fn open_rule(path: &Path, rule: &Rule) -> rustix::io::Result<OwnedFd> {
    if rule.follow_symlinks {
        open(path, OFlags::PATH | OFlags::CLOEXEC, Mode::empty())
    } else {
        open_path(path, rule.missing == Missing::CreateDirectory, true)
    }
}

fn open_path(path: &Path, create: bool, path_only: bool) -> rustix::io::Result<OwnedFd> {
    let directory = OFlags::PATH | OFlags::NOFOLLOW | OFlags::CLOEXEC | OFlags::DIRECTORY;
    let mut fd = open("/", directory, Mode::empty())?;
    let mut components = path.components().skip(1).peekable();
    while let Some(component) = components.next() {
        let Component::Normal(name) = component else {
            return Err(Errno::INVAL);
        };
        let flags = if create || components.peek().is_some() {
            directory
        } else if path_only {
            OFlags::PATH | OFlags::NOFOLLOW | OFlags::CLOEXEC
        } else {
            OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::CLOEXEC | OFlags::NONBLOCK
        };
        fd = match openat(&fd, name, flags, Mode::empty()) {
            Err(Errno::NOENT) if create => {
                match mkdirat(&fd, name, Mode::from_raw_mode(0o700)) {
                    Ok(()) | Err(Errno::EXIST) => (),
                    Err(error) => return Err(error),
                }
                openat(&fd, name, flags, Mode::empty())?
            }
            other => other?,
        };
    }
    if FileType::from_raw_mode(fstat(&fd)?.st_mode) == FileType::Symlink {
        return Err(Errno::LOOP);
    }
    Ok(fd)
}

impl FileAccess {
    fn rights(self, directory: bool) -> landlock::BitFlags<AccessFs> {
        use AccessFs::*;
        match self {
            Self::Read if directory => ReadFile | ReadDir,
            Self::Read | Self::ReadFile => ReadFile.into(),
            Self::List => ReadDir.into(),
            Self::Execute => Execute.into(),
            Self::WriteFile => WriteFile.into(),
            Self::Truncate => Truncate.into(),
            Self::CreateFile => MakeReg.into(),
            Self::CreateDirectory => MakeDir.into(),
            Self::CreateSocket => MakeSock.into(),
            Self::CreateSymlink => MakeSym.into(),
            Self::RemoveFile => RemoveFile.into(),
            Self::RemoveDirectory => RemoveDir.into(),
            Self::Refer => Refer.into(),
            Self::DeviceIoctl => IoctlDev.into(),
            Self::ReadWrite if directory => {
                ReadFile
                    | ReadDir
                    | WriteFile
                    | Truncate
                    | MakeReg
                    | MakeDir
                    | MakeSym
                    | MakeSock
                    | RemoveFile
                    | RemoveDir
                    | Refer
            }
            Self::ReadWrite => ReadFile | WriteFile | Truncate,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_desktop_profile_fields() {
        let profile: Profile = serde_yaml_ng::from_str(
            r#"
version: 1
command: /usr/bin/example
args: [--ozone-platform=auto]
environment-paths:
  TMPDIR: ${XDG_CACHE_HOME}/Example/tmp
filesystem:
  - path: /usr/lib64
    access: [read, execute]
    missing: skip
    follow-symlinks: true
"#,
        )
        .unwrap();

        assert_eq!(profile.command, Path::new("/usr/bin/example"));
        assert_eq!(profile.args, ["--ozone-platform=auto"]);
        assert_eq!(
            profile.environment_paths["TMPDIR"],
            Path::new("${XDG_CACHE_HOME}/Example/tmp")
        );
        assert!(profile.filesystem[0].follow_symlinks);
    }
}
