//! Hands an update to its own installer. The installer waits until this program is gone, replaces it and opens it again.

use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;

use uma_engine::{EngineService, UpdateSource};

/// The folder of an installed copy. One that was unpacked by hand, or built from source, has no uninstaller.
fn installed_folder(program: &Path) -> Option<PathBuf> {
    program.parent().filter(|folder| folder.join(crate::UNINSTALLER).is_file()).map(Path::to_owned)
}

fn command(setup: &Path, folder: &Path) -> Command {
    let mut command = Command::new(setup);
    // Not the program folder: that one could not be replaced while the installer stands in it.
    command.current_dir(setup.parent().unwrap_or(folder)).args(["/S", "/RESTART"]);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // /D= takes the rest of the line and must not be quoted.
        command.raw_arg(format!("/D={}", folder.display()));
    }
    command
}

fn start(setup: &Path, folder: &Path) -> io::Result<()> {
    command(setup, folder).spawn().map(drop)
}

/// `close` ends the program.
pub(crate) fn offer(engine: &EngineService, close: impl Fn() + Send + Sync + 'static) {
    let Some(folder) = std::env::current_exe().ok().and_then(|program| installed_folder(&program)) else { return };
    engine.start_updates(UpdateSource::published(), Box::new(move |setup| {
        start(setup, &folder).map_err(|error| error.to_string())?;
        close();
        Ok(())
    }));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_an_installed_copy_updates_itself() {
        let root = std::env::temp_dir().join(format!("curren-update-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let program = root.join("CurrenStudio.exe");
        assert_eq!(installed_folder(&program), None);
        std::fs::write(root.join(crate::UNINSTALLER), b"").unwrap();
        assert_eq!(installed_folder(&program), Some(root.clone()));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[cfg(windows)]
    #[test]
    fn the_folder_ends_the_command_line_without_quotes() {
        let command = command(Path::new(r"D:\data\update\setup.exe"), Path::new(r"D:\My Programs\Curren Studio"));
        assert_eq!(command.get_current_dir(), Some(Path::new(r"D:\data\update")));
        assert!(format!("{command:?}").ends_with(r#""/S" "/RESTART" /D=D:\My Programs\Curren Studio"#), "{command:?}");
    }
}
