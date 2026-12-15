"""Build justmd-wine_<version>_amd64.deb: the Windows exe plus a Wine launcher.

There is no native Linux build of JUSTMD (the UI is GDI/GDI+/WinHTTP). This only
wraps the Windows release exe so that `justmd file.md` starts it under Wine.
Pure standard library, so it runs on Windows without dpkg.

    python packaging/deb/build-deb.py --exe target/release/feathermd.exe \
        --icon icon-64.png --version 0.1.0 --out dist
"""

import argparse
import gzip
import hashlib
import io
import os
import tarfile
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parent.parent


def tar_gz(entries, mtime):
    """entries: list of (path, bytes-or-None for directory, mode)."""
    raw = io.BytesIO()
    with tarfile.open(fileobj=raw, mode="w", format=tarfile.GNU_FORMAT) as tar:
        for path, data, mode in entries:
            info = tarfile.TarInfo(path)
            info.uid = info.gid = 0
            info.uname = info.gname = "root"
            info.mtime = mtime
            info.mode = mode
            if data is None:
                info.type = tarfile.DIRTYPE
                tar.addfile(info)
            else:
                info.size = len(data)
                tar.addfile(info, io.BytesIO(data))
    out = io.BytesIO()
    with gzip.GzipFile(fileobj=out, mode="wb", mtime=mtime, compresslevel=9) as gz:
        gz.write(raw.getvalue())
    return out.getvalue()


def ar_member(name, data, mtime):
    header = b"%-16s%-12d%-6d%-6d%-8s%-10d`\n" % (
        name.encode(), mtime, 0, 0, b"100644", len(data)
    )
    assert len(header) == 60
    return header + data + (b"\n" if len(data) % 2 else b"")


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--exe", required=True)
    parser.add_argument("--icon", required=True, help="64x64 PNG")
    parser.add_argument("--version", required=True)
    parser.add_argument("--out", required=True)
    args = parser.parse_args()

    exe = Path(args.exe).read_bytes()
    icon = Path(args.icon).read_bytes()
    assert exe[:2] == b"MZ" and icon[:8] == b"\x89PNG\r\n\x1a\n"
    mtime = int(Path(args.exe).stat().st_mtime) if "SOURCE_DATE_EPOCH" not in os.environ else int(os.environ["SOURCE_DATE_EPOCH"])

    launcher = (HERE / "justmd").read_bytes().replace(b"\r\n", b"\n")
    desktop = (HERE / "justmd.desktop").read_bytes().replace(b"\r\n", b"\n")
    license_text = (ROOT / "LICENSE").read_bytes().replace(b"\r\n", b"\n")
    notices = (ROOT / "THIRD_PARTY_NOTICES.md").read_bytes().replace(b"\r\n", b"\n")
    copyright_text = (
        b"Format: https://www.debian.org/doc/packaging-manuals/copyright-format/1.0/\n"
        b"Upstream-Name: JUSTMD\n"
        b"Files: *\nCopyright: 2026 Lianzy-Baimiao (original FeatherMD), 2026 JUSTMD contributors\nLicense: MIT\n\n"
        b"License: MIT\n"
        + b"".join(b" " + (line if line else b".") + b"\n" for line in license_text.rstrip().split(b"\n"))
    )

    files = [
        ("./opt/justmd/JUSTMD.exe", exe, 0o644),
        ("./usr/bin/justmd", launcher, 0o755),
        ("./usr/share/applications/justmd.desktop", desktop, 0o644),
        ("./usr/share/icons/hicolor/64x64/apps/justmd.png", icon, 0o644),
        ("./usr/share/doc/justmd-wine/copyright", copyright_text, 0o644),
        ("./usr/share/doc/justmd-wine/THIRD_PARTY_NOTICES.md", notices, 0o644),
    ]
    dirs = set()
    for path, _, _ in files:
        parts = path.split("/")[1:-1]
        for i in range(1, len(parts) + 1):
            dirs.add("./" + "/".join(parts[:i]) + "/")
    data_entries = [("./", None, 0o755)]
    data_entries += [(d, None, 0o755) for d in sorted(dirs)]
    data_entries += files

    size_kib = -(-sum(len(d) for _, d, _ in files) // 1024)
    control = (
        (HERE / "control.in").read_text(encoding="utf-8")
        .replace("@VERSION@", args.version)
        .replace("@SIZE@", str(size_kib))
    ).encode()
    md5sums = "".join(
        f"{hashlib.md5(d).hexdigest()}  {p[2:]}\n" for p, d, _ in files
    ).encode()
    control_entries = [
        ("./", None, 0o755),
        ("./control", control, 0o644),
        ("./md5sums", md5sums, 0o644),
    ]

    out_dir = Path(args.out)
    out_dir.mkdir(parents=True, exist_ok=True)
    target = out_dir / f"justmd-wine_{args.version}_amd64.deb"
    deb = (
        b"!<arch>\n"
        + ar_member("debian-binary", b"2.0\n", mtime)
        + ar_member("control.tar.gz", tar_gz(control_entries, mtime), mtime)
        + ar_member("data.tar.gz", tar_gz(data_entries, mtime), mtime)
    )
    target.write_bytes(deb)
    print(target, len(deb), "bytes, installed size", size_kib, "KiB")


if __name__ == "__main__":
    main()
