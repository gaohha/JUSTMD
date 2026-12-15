//! Folder listings: what is read, how deep, and in what order.
use feathermd::folder::{self, MAX_DEPTH};
use std::{fs, path::PathBuf};

fn scratch(name: &str) -> PathBuf {
    let dir =
        std::env::temp_dir().join(format!("feathermd-folder-{}-{}", name, std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn lists_folders_then_readable_files_with_their_depth() {
    let root = scratch("layout");
    fs::create_dir_all(root.join("b-sub/deeper")).unwrap();
    fs::create_dir_all(root.join("empty")).unwrap();
    fs::create_dir_all(root.join(".git")).unwrap();
    fs::write(root.join("z.md"), "# z").unwrap();
    fs::write(root.join("A.txt"), "a").unwrap();
    fs::write(root.join("skip.png"), "x").unwrap();
    fs::write(root.join(".hidden.md"), "x").unwrap();
    fs::write(root.join("b-sub/one.log"), "log").unwrap();
    fs::write(root.join("b-sub/deeper/two.markdown"), "x").unwrap();
    // A folder with nothing to open is listed like a file browser would show it.
    fs::write(root.join("empty/notes.rtf"), "x").unwrap();
    fs::write(root.join(".git/config.txt"), "x").unwrap();

    let listing = folder::scan(&root, &|| false).unwrap().unwrap();
    let rows: Vec<(&str, u8, bool)> = listing
        .entries
        .iter()
        .map(|entry| (entry.name.as_str(), entry.depth, entry.dir))
        .collect();
    assert_eq!(
        rows,
        vec![
            ("b-sub", 0, true),
            ("deeper", 1, true),
            ("two.markdown", 2, false),
            ("one.log", 1, false),
            ("empty", 0, true),
            ("A.txt", 0, false),
            ("z.md", 0, false),
        ]
    );
    assert_eq!(listing.files(), 4);
    assert!(!listing.limited);
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn stops_at_the_depth_limit_and_when_cancelled() {
    let root = scratch("depth");
    let mut deep = root.clone();
    for step in 0..=MAX_DEPTH {
        deep = deep.join(format!("d{step}"));
    }
    fs::create_dir_all(&deep).unwrap();
    fs::write(deep.join("bottom.md"), "x").unwrap();
    fs::write(root.join("top.md"), "x").unwrap();

    let listing = folder::scan(&root, &|| false).unwrap().unwrap();
    assert!(listing.entries.iter().all(|entry| entry.depth <= MAX_DEPTH));
    assert!(
        listing
            .entries
            .iter()
            .all(|entry| entry.name != "bottom.md")
    );
    assert!(listing.entries.iter().any(|entry| entry.name == "top.md"));

    assert_eq!(folder::scan(&root, &|| true).unwrap(), None);
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn refuses_a_path_that_is_not_a_folder() {
    let root = scratch("refuse");
    let file = root.join("a.md");
    fs::write(&file, "x").unwrap();
    assert_eq!(
        folder::scan(&file, &|| false).unwrap_err().kind(),
        std::io::ErrorKind::InvalidInput
    );
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn folding_hides_a_folders_contents_and_filtering_lists_matching_files() {
    let root = scratch("rows");
    fs::create_dir_all(root.join("docs/sub")).unwrap();
    fs::write(root.join("readme.md"), "x").unwrap();
    fs::write(root.join("docs/one.md"), "x").unwrap();
    fs::write(root.join("docs/sub/two.md"), "x").unwrap();
    let listing = folder::scan(&root, &|| false).unwrap().unwrap();
    let names = |rows: &[usize]| -> Vec<String> {
        rows.iter()
            .map(|&index| listing.entries[index].name.clone())
            .collect()
    };

    let open = vec![false; listing.entries.len()];
    assert_eq!(
        names(&folder::rows(&listing, &open, &[])),
        ["docs", "sub", "two.md", "one.md", "readme.md"]
    );

    let docs = listing
        .entries
        .iter()
        .position(|entry| entry.name == "docs")
        .unwrap();
    let mut folded = open.clone();
    folded[docs] = true;
    assert_eq!(
        names(&folder::rows(&listing, &folded, &[])),
        ["docs", "readme.md"]
    );

    assert_eq!(
        names(&folder::rows(&listing, &folded, &["two".to_string()])),
        ["two.md"]
    );
    assert!(folder::rows(&listing, &folded, &["two".to_string(), "zzz".to_string()]).is_empty());
    // Filtering lists files only, never the folders above them.
    assert!(folder::rows(&listing, &open, &["docs".to_string()]).is_empty());
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn reads_markdown_text_and_log_names_only() {
    for name in [
        "a.md",
        "a.MD",
        "a.markdown",
        "a.mdown",
        "a.mkd",
        "a.mkdn",
        "a.mdwn",
        "a.txt",
        "a.text",
        "a.log",
        "笔记.TXT",
    ] {
        assert!(folder::readable(name), "{name}");
    }
    for name in ["a.png", "a.pdf", "a", "a.md.bak", "a.rst", "a.html"] {
        assert!(!folder::readable(name), "{name}");
    }
}

fn names(listing: &folder::Listing) -> Vec<&str> {
    listing
        .entries
        .iter()
        .map(|entry| entry.name.as_str())
        .collect()
}

#[test]
fn dependency_and_system_folders_are_left_out() {
    let root = scratch("junk");
    for dir in [
        "node_modules/pkg",
        "__pycache__",
        "$RECYCLE.BIN",
        "System Volume Information",
        "notes",
    ] {
        fs::create_dir_all(root.join(dir)).unwrap();
    }
    fs::write(root.join("node_modules/pkg/README.md"), "x").unwrap();
    fs::write(root.join("notes/a.md"), "x").unwrap();
    let listing = folder::scan(&root, &|| false).unwrap().unwrap();
    assert_eq!(names(&listing), ["notes", "a.md"]);
    let _ = fs::remove_dir_all(&root);
}

#[cfg(windows)]
#[test]
fn entries_marked_hidden_or_system_are_left_out() {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::{
        FILE_ATTRIBUTE_HIDDEN, FILE_ATTRIBUTE_SYSTEM, SetFileAttributesW,
    };
    let root = scratch("attrs");
    fs::create_dir_all(root.join("secret")).unwrap();
    fs::create_dir_all(root.join("visible")).unwrap();
    fs::write(root.join("secret/a.md"), "x").unwrap();
    fs::write(root.join("hidden.md"), "x").unwrap();
    fs::write(root.join("system.md"), "x").unwrap();
    fs::write(root.join("shown.md"), "x").unwrap();
    for (name, attribute) in [
        ("secret", FILE_ATTRIBUTE_HIDDEN),
        ("hidden.md", FILE_ATTRIBUTE_HIDDEN),
        ("system.md", FILE_ATTRIBUTE_SYSTEM),
    ] {
        let wide: Vec<u16> = root
            .join(name)
            .as_os_str()
            .encode_wide()
            .chain(Some(0))
            .collect();
        assert_ne!(unsafe { SetFileAttributesW(wide.as_ptr(), attribute) }, 0);
    }
    let listing = folder::scan(&root, &|| false).unwrap().unwrap();
    assert_eq!(names(&listing), ["visible", "shown.md"]);
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn numbered_names_sort_by_number_not_by_digit() {
    let root = scratch("natural");
    for name in [
        "chapter10.md",
        "chapter2.md",
        "Chapter1.md",
        "chapter02b.md",
        "第10章.txt",
        "第2章.txt",
        "notes.md",
    ] {
        fs::write(root.join(name), "x").unwrap();
    }
    for dir in ["part10", "part9", "Part1"] {
        fs::create_dir_all(root.join(dir)).unwrap();
    }
    let listing = folder::scan(&root, &|| false).unwrap().unwrap();
    assert_eq!(
        names(&listing),
        [
            "Part1",
            "part9",
            "part10",
            "Chapter1.md",
            "chapter2.md",
            "chapter02b.md",
            "chapter10.md",
            "notes.md",
            "第2章.txt",
            "第10章.txt",
        ]
    );
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn a_huge_folder_does_not_crowd_out_its_siblings() {
    let root = scratch("fair");
    // `a_data` sorts first and holds more folders than one folder may list.
    for n in 0..folder::MAX_FOLDERS_PER_FOLDER + 100 {
        fs::create_dir_all(root.join("a_data").join(format!("run{n:05}"))).unwrap();
    }
    fs::create_dir_all(root.join("z_notes/deeper")).unwrap();
    fs::write(root.join("z_notes/readme.md"), "x").unwrap();
    fs::write(root.join("z_notes/deeper/more.md"), "x").unwrap();
    let listing = folder::scan(&root, &|| false).unwrap().unwrap();
    let folders = listing.entries.iter().filter(|entry| entry.dir).count();
    // a_data, its first thousand folders, z_notes and deeper.
    assert_eq!(folders, 1 + folder::MAX_FOLDERS_PER_FOLDER + 2);
    assert!(listing.limited);
    for name in ["z_notes", "deeper", "readme.md", "more.md"] {
        assert!(names(&listing).contains(&name), "{name} was dropped");
    }
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn the_folder_total_is_capped() {
    let root = scratch("total");
    for parent in ["a", "b", "c"] {
        for n in 0..900 {
            fs::create_dir_all(root.join(parent).join(format!("run{n:04}"))).unwrap();
        }
    }
    let listing = folder::scan(&root, &|| false).unwrap().unwrap();
    let folders = listing.entries.iter().filter(|entry| entry.dir).count();
    assert_eq!(folders, folder::MAX_FOLDERS);
    assert!(listing.limited);
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn one_folder_lists_at_most_its_share_of_files() {
    let root = scratch("share");
    for n in 0..folder::MAX_FILES_PER_FOLDER + 5 {
        fs::write(root.join(format!("n{n:05}.md")), "x").unwrap();
    }
    let listing = folder::scan(&root, &|| false).unwrap().unwrap();
    assert_eq!(listing.files(), folder::MAX_FILES_PER_FOLDER);
    assert!(listing.limited);
    let _ = fs::remove_dir_all(&root);
}

/// M4: scan time on a dependency-heavy tree. Run with
/// `cargo test --release --test folder -- --ignored --nocapture`.
#[test]
#[ignore]
fn scan_timing_on_a_big_tree() {
    let root = scratch("timing");
    for n in 0..3000 {
        let dir = root.join("vendor").join(format!("pkg{n:04}"));
        fs::create_dir_all(&dir).unwrap();
        for file in ["a.md", "b.txt", "c.bin"] {
            fs::write(dir.join(file), "x").unwrap();
        }
    }
    for n in 0..200 {
        let dir = root.join(format!("docs{n:03}"));
        fs::create_dir_all(&dir).unwrap();
        for file in 0..20 {
            fs::write(dir.join(format!("note{file:02}.md")), "x").unwrap();
        }
    }
    let mut samples = Vec::new();
    let mut entries = 0;
    for _ in 0..5 {
        let start = std::time::Instant::now();
        let listing = folder::scan(&root, &|| false).unwrap().unwrap();
        samples.push(start.elapsed().as_secs_f64() * 1000.0);
        entries = listing.entries.len();
    }
    samples.sort_by(f64::total_cmp);
    println!(
        "M4 folder scan p50: {:.1} ms ({entries} entries, min {:.1}, max {:.1})",
        samples[2], samples[0], samples[4]
    );
    let _ = fs::remove_dir_all(&root);
}
