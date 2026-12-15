//! Links from a document to another document: only text the reader itself opens
//! resolves to a path; nothing else is ever handed to the system.
use feathermd::image::{self, Source};
use std::path::{Path, PathBuf};

fn folder() -> &'static Path {
    Path::new(r"D:\Docs\notes")
}
fn local(path: &str) -> Source {
    Source::Local(PathBuf::from(path))
}

#[test]
fn links_to_markdown_text_and_logs_resolve_next_to_the_document() {
    for (href, expected) in [
        ("a.md", r"D:\Docs\notes\a.md"),
        ("sub/b.md", r"D:\Docs\notes\sub\b.md"),
        ("../c.md", r"D:\Docs\c.md"),
        ("./d.md", r"D:\Docs\notes\d.md"),
        ("笔记/第一章.md", r"D:\Docs\notes\笔记\第一章.md"),
        ("my%20notes.txt", r"D:\Docs\notes\my notes.txt"),
        ("file:///C:/Docs/e.MD", r"C:\Docs\e.MD"),
        (r"C:\Docs\f.log", r"C:\Docs\f.log"),
        ("x.md#标题", r"D:\Docs\notes\x.md"),
        ("y.markdown?q=1", r"D:\Docs\notes\y.markdown"),
    ] {
        assert_eq!(
            image::resolve_document(href, folder()),
            local(expected),
            "{href}"
        );
    }
}

#[test]
fn only_the_fragment_after_the_file_is_kept() {
    assert_eq!(image::fragment("x.md#标题"), Some("#标题"));
    assert_eq!(image::fragment("#only"), Some("#only"));
    assert_eq!(image::fragment("x.md"), None);
    assert_eq!(image::fragment("x.md#"), None);
}

#[test]
fn programs_scripts_shares_devices_and_streams_are_never_paths() {
    for href in [
        "run.exe",
        "run.bat",
        "a.lnk",
        "s.ps1",
        "page.html",
        "v.svg",
        "noext",
        "a.md.exe",
        "photo.png",
    ] {
        assert_eq!(
            image::resolve_document(href, folder()),
            Source::Unsupported,
            "{href}"
        );
    }
    for href in [
        r"\\host\share\a.md",
        r"\\?\C:\a.md",
        "//?/C:/a.md",
        "C:a.md",
        "CON.md",
        "docs/NUL.txt",
        "a.md:stream",
        "javascript:alert(1)",
        "data:text/plain,hi",
        "bad%zz.md",
        "",
    ] {
        assert_eq!(
            image::resolve_document(href, folder()),
            Source::Refused,
            "{href:?}"
        );
    }
    // Another machine is never read, whatever the name looks like.
    assert_eq!(
        image::resolve_document("file://host/a.md", folder()),
        Source::Remote
    );
    // A document on a share cannot link to relative files beside it.
    assert_eq!(
        image::resolve_document("a.md", Path::new(r"\\server\share\docs")),
        Source::Refused
    );
}
