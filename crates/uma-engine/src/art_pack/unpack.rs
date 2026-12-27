//! Installed packs, one folder per version. The mark is written last, so a folder without it does not count.

use std::io::Cursor;
use std::path::{Path, PathBuf};

use super::Failure;

const COMPLETE: &str = "complete";
/// Every entry of a pack is a picture in one of these folders, named after a number.
const FOLDERS: [(&str, &str); 3] = [("skill_icons", "png"), ("card_art/trainees", "webp"), ("card_art/supports", "webp")];

fn number(text: &str) -> Option<u32> {
    text.parse().ok().filter(|number: &u32| number.to_string() == text)
}

fn versions(root: &Path) -> Vec<u32> {
    let entries = std::fs::read_dir(root).into_iter().flatten().flatten();
    entries.filter_map(|entry| number(entry.file_name().to_str()?)).collect()
}

pub(super) fn folder(root: &Path, version: u32) -> PathBuf {
    root.join(version.to_string())
}

pub(super) fn installed(root: &Path) -> Option<u32> {
    versions(root).into_iter().filter(|&version| folder(root, version).join(COMPLETE).is_file()).max()
}

/// The folder and the file name of an entry, if it is one a pack may hold.
fn picture_name(name: &str) -> Option<(&'static str, &'static str, u32)> {
    let (folder, file) = name.rsplit_once('/')?;
    let (id, extension) = file.split_once('.')?;
    let &(folder, extension) = FOLDERS.iter().find(|known| **known == (folder, extension))?;
    Some((folder, extension, number(id)?))
}

/// The pack is the one this program names by its SHA-256. The fixed names keep every file inside the folder.
fn unpack(pack: &[u8], into: &Path) -> Result<(), Failure> {
    let wrong = |error: zip::result::ZipError| Failure::WrongFile(error.to_string());
    let mut archive = zip::ZipArchive::new(Cursor::new(pack)).map_err(wrong)?;
    for (folder, _) in FOLDERS {
        std::fs::create_dir_all(into.join(folder))?;
    }
    for index in 0..archive.len() {
        let mut entry = archive.by_index(index).map_err(wrong)?;
        let name = entry.name().map_err(wrong)?.into_owned();
        let Some((folder, extension, id)) = picture_name(&name) else {
            return Err(Failure::WrongFile(format!("unexpected entry {name:?}")));
        };
        let mut file = std::fs::File::create(into.join(folder).join(format!("{id}.{extension}")))?;
        std::io::copy(&mut entry, &mut file)?;
        // The mark must not outlive the pictures when the power goes.
        file.sync_all()?;
    }
    Ok(())
}

/// Until the mark is there, the pack before it stays the installed one.
pub(super) fn install(pack: &[u8], root: &Path, version: u32) -> Result<(), Failure> {
    let target = folder(root, version);
    if target.join(COMPLETE).is_file() {
        return Ok(());
    }
    if target.exists() {
        std::fs::remove_dir_all(&target)?;
    }
    let unpacked = unpack(pack, &target).and_then(|()| {
        uma_device::write_file_atomic(&target.join(COMPLETE), "").map_err(Failure::NotSaved)
    });
    if unpacked.is_err() {
        let _ = std::fs::remove_dir_all(&target);
        return unpacked;
    }
    // One that is still being read stays until the next pack.
    for old in versions(root).into_iter().filter(|&old| old != version) {
        let _ = std::fs::remove_dir_all(folder(root, old));
    }
    Ok(())
}
