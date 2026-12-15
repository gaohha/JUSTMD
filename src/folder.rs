//! A folder's readable files, listed off the UI thread with bounded output.
//!
//! The listing is one flat run of rows: folders first, then files, each sorted by
//! name, with a `depth` that tells the sidebar how far to indent them. Every
//! non-hidden folder is listed, as a file browser shows it; only the files are
//! filtered to what the reader opens. A single dataset folder can hold thousands
//! of files, so files are capped per folder and in total while every folder is
//! still listed: the tree stays complete, only file rows can be cut.
//!
//! Folders are discovered breadth first and each folder lists a bounded number of
//! subfolders, so when a cap is reached the deepest or the surplus folders are the
//! ones left out, never a whole sibling branch behind a huge one. The rows still
//! come out depth first, as a tree.
use crate::i18n::tr;
use std::{
    cmp::Ordering,
    fs, io,
    path::{Path, PathBuf},
};

/// Files one folder lists at most; a dataset folder stops there instead of
/// crowding out every other folder.
pub const MAX_FILES_PER_FOLDER: usize = 2000;
/// Files the whole listing keeps. Folders are listed even when this is reached,
/// so the tree itself stays complete.
pub const MAX_FILES: usize = 8000;
/// Folders one listing keeps.
pub const MAX_FOLDERS: usize = 2000;
/// Subfolders one folder lists at most, so a folder of thousands of run folders
/// cannot use up the whole budget before its siblings' subfolders are read.
pub const MAX_FOLDERS_PER_FOLDER: usize = 1000;
/// How deep below the opened folder the listing walks.
pub const MAX_DEPTH: u8 = 12;
/// Characters kept from a name; longer names are cut with an ellipsis.
pub const MAX_NAME_CHARS: usize = 120;
/// Read as Markdown, text or a log, as the open dialog lists them.
const EXTENSIONS: [&str; 9] = [
    "md", "markdown", "mdown", "mkd", "mkdn", "mdwn", "txt", "text", "log",
];
/// Folders no one reads notes in, and that would crowd the tree and the folder
/// cap: package caches and the system's own folders on a drive's root.
const SKIPPED_FOLDERS: [&str; 4] = [
    "node_modules",
    "__pycache__",
    "$recycle.bin",
    "system volume information",
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub path: PathBuf,
    pub name: String,
    /// 0 for a file beside the opened folder, 1 for one in a subfolder, and so on.
    pub depth: u8,
    pub dir: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Listing {
    pub root: PathBuf,
    pub entries: Vec<Entry>,
    /// The folder holds more entries than the listing kept.
    pub limited: bool,
}

impl Listing {
    pub fn files(&self) -> usize {
        self.entries.iter().filter(|entry| !entry.dir).count()
    }
}

/// The rows a sidebar shows: every entry, or only the files matching all filter
/// words; a folded folder hides what is below it.
pub fn rows(listing: &Listing, folded: &[bool], filter: &[String]) -> Vec<usize> {
    let mut rows = Vec::new();
    if filter.is_empty() {
        let mut hidden: Option<u8> = None;
        for (index, entry) in listing.entries.iter().enumerate() {
            if let Some(depth) = hidden {
                if entry.depth > depth {
                    continue;
                }
                hidden = None;
            }
            rows.push(index);
            if entry.dir && folded.get(index).copied().unwrap_or(false) {
                hidden = Some(entry.depth);
            }
        }
        return rows;
    }
    for (index, entry) in listing.entries.iter().enumerate() {
        if entry.dir {
            continue;
        }
        let name = entry.name.to_lowercase();
        if filter.iter().all(|word| name.contains(word)) {
            rows.push(index);
        }
    }
    rows
}

/// Whether the reader opens this name: Markdown, plain text or a log.
pub fn readable(name: &str) -> bool {
    Path::new(name)
        .extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| {
            let extension = extension.to_ascii_lowercase();
            EXTENSIONS.contains(&extension.as_str())
        })
}

/// Names in the order a file browser shows them: letters without regard to case,
/// and a run of digits by its number, so `chapter2` comes before `chapter10`.
/// Names equal under those rules keep a fixed order by their bytes.
pub fn natural_cmp(a: &str, b: &str) -> Ordering {
    let (mut i, mut j) = (0, 0);
    while i < a.len() && j < b.len() {
        let (byte_a, byte_b) = (a.as_bytes()[i], b.as_bytes()[j]);
        if byte_a.is_ascii_digit() && byte_b.is_ascii_digit() {
            let (end_a, end_b) = (digits_end(a, i), digits_end(b, j));
            let number_a = a[i..end_a].trim_start_matches('0');
            let number_b = b[j..end_b].trim_start_matches('0');
            let order = number_a
                .len()
                .cmp(&number_b.len())
                .then_with(|| number_a.cmp(number_b));
            if order != Ordering::Equal {
                return order;
            }
            (i, j) = (end_a, end_b);
            continue;
        }
        // Both indices sit on character boundaries: digits are single bytes and
        // every step below moves by a whole character.
        let (char_a, char_b) = (first_char(&a[i..]), first_char(&b[j..]));
        let order = fold(char_a).cmp(&fold(char_b));
        if order != Ordering::Equal {
            return order;
        }
        i += char_a.len_utf8();
        j += char_b.len_utf8();
    }
    (a.len() - i).cmp(&(b.len() - j)).then_with(|| a.cmp(b))
}

fn digits_end(text: &str, from: usize) -> usize {
    from + text.as_bytes()[from..]
        .iter()
        .take_while(|byte| byte.is_ascii_digit())
        .count()
}

fn first_char(text: &str) -> char {
    text.chars().next().unwrap_or('\0')
}

fn fold(c: char) -> char {
    c.to_lowercase().next().unwrap_or(c)
}

/// A folder found while listing, with what was read from it.
struct Node {
    path: PathBuf,
    name: String,
    /// Depth of the entries inside it.
    depth: u8,
    children: Vec<usize>,
    files: Vec<String>,
}

/// Lists `root` and its subfolders; `Ok(None)` means the caller cancelled.
pub fn scan(root: &Path, cancelled: &dyn Fn() -> bool) -> io::Result<Option<Listing>> {
    if !root.is_dir() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            tr("请选择文件夹"),
        ));
    }
    let mut nodes = vec![Node {
        path: root.to_path_buf(),
        name: String::new(),
        depth: 0,
        children: Vec::new(),
        files: Vec::new(),
    }];
    let mut limited = false;
    let mut folders = 0usize;
    // File names kept so far; the listing never shows more than `MAX_FILES`.
    let mut kept_files = 0usize;
    let mut at = 0;
    while at < nodes.len() {
        if cancelled() {
            return Ok(None);
        }
        let (subfolders, mut files) = match read_sorted(&nodes[at].path) {
            Ok(found) => found,
            Err(error) if at == 0 => return Err(error),
            // A subfolder the reader cannot list is simply left out.
            Err(_) => (Vec::new(), Vec::new()),
        };
        let depth = nodes[at].depth;
        if files.len() > MAX_FILES_PER_FOLDER {
            files.truncate(MAX_FILES_PER_FOLDER);
            limited = true;
        }
        if kept_files + files.len() > MAX_FILES {
            files.truncate(MAX_FILES - kept_files);
            limited = true;
        }
        kept_files += files.len();
        nodes[at].files = files;
        if depth < MAX_DEPTH {
            for (kept, name) in subfolders.into_iter().enumerate() {
                if kept >= MAX_FOLDERS_PER_FOLDER || folders >= MAX_FOLDERS {
                    limited = true;
                    break;
                }
                folders += 1;
                let child = nodes.len();
                let path = nodes[at].path.join(&name);
                nodes.push(Node {
                    path,
                    name: short(&name),
                    depth: depth + 1,
                    children: Vec::new(),
                    files: Vec::new(),
                });
                nodes[at].children.push(child);
            }
        }
        at += 1;
    }
    let mut entries = Vec::with_capacity(folders + kept_files);
    emit(&nodes, 0, &mut entries);
    Ok(Some(Listing {
        root: root.to_path_buf(),
        entries,
        limited,
    }))
}

/// Rows of `nodes[at]`: its folders, each followed by what is below it, then its
/// files. Every folder is listed, as a file browser would show it; only the files
/// inside are filtered by what the reader can open.
fn emit(nodes: &[Node], at: usize, out: &mut Vec<Entry>) {
    let node = &nodes[at];
    for &child in &node.children {
        out.push(Entry {
            path: nodes[child].path.clone(),
            name: nodes[child].name.clone(),
            depth: node.depth,
            dir: true,
        });
        emit(nodes, child, out);
    }
    for name in &node.files {
        out.push(Entry {
            path: node.path.join(name),
            name: short(name),
            depth: node.depth,
            dir: false,
        });
    }
}

/// The folder names and readable file names of `dir`, each sorted.
fn read_sorted(dir: &Path) -> io::Result<(Vec<String>, Vec<String>)> {
    let mut folders = Vec::new();
    let mut files = Vec::new();
    for entry in fs::read_dir(dir)? {
        let Ok(entry) = entry else { continue };
        let name = entry.file_name();
        let Some(name) = name.to_str() else { continue };
        // Hidden entries, symlinks and junctions are never followed.
        if name.starts_with('.') || hidden(&entry) {
            continue;
        }
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        if kind.is_symlink() {
            continue;
        }
        if kind.is_dir() {
            if !SKIPPED_FOLDERS
                .iter()
                .any(|skipped| name.eq_ignore_ascii_case(skipped))
            {
                folders.push(name.to_owned());
            }
        } else if kind.is_file() && readable(name) {
            files.push(name.to_owned());
        }
    }
    folders.sort_by(|a, b| natural_cmp(a, b));
    files.sort_by(|a, b| natural_cmp(a, b));
    Ok((folders, files))
}

/// Marked hidden or as a system entry, which a file browser does not show by default.
#[cfg(windows)]
fn hidden(entry: &fs::DirEntry) -> bool {
    use std::os::windows::fs::MetadataExt;
    const HIDDEN: u32 = 0x2;
    const SYSTEM: u32 = 0x4;
    entry
        .metadata()
        .is_ok_and(|meta| meta.file_attributes() & (HIDDEN | SYSTEM) != 0)
}

#[cfg(not(windows))]
fn hidden(_entry: &fs::DirEntry) -> bool {
    false
}

/// A name kept short enough for one sidebar row.
fn short(name: &str) -> String {
    if name.chars().count() <= MAX_NAME_CHARS {
        name.to_owned()
    } else {
        name.chars().take(MAX_NAME_CHARS - 1).chain(['…']).collect()
    }
}
