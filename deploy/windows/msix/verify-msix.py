#!/usr/bin/env python3
"""Verify a packed Cockpit 360 .msix the way Microsoft Store and Windows read it.

Checks from the package bytes only (zero Windows dependencies):
  * OPC parts exist: AppxManifest.xml, AppxBlockMap.xml, [Content_Types].xml
  * manifest parses, targets x64, runs cockpit-360.exe via Windows.FullTrustApplication,
    and Identity/Version equals the expected four-part version
  * every file referenced by the manifest (logos, splash, executable) is packed
  * every block-map SHA-256 block hash and file size matches the uncompressed payload,
    and every non-OPC-overhead member appears in AppxBlockMap.xml
  * the archive is unsigned (no AppxSignature.p7x; Microsoft Store re-signs on ingest)
  * package identity matches Partner Center byte-for-byte
  * declared Resource languages match SUPPORTED_LANGUAGES and are valid BCP-47 tags
  * THIRD-PARTY-NOTICES, LICENSE-MIT, and LICENSE-APACHE ship beside cockpit-360.exe
    and match the checked-in repository files byte-for-byte.
"""

from __future__ import annotations

import argparse
import base64
import hashlib
import pathlib
import posixpath
import re
import sys
import zipfile
import xml.etree.ElementTree as ET

NS = {
    "f": "http://schemas.microsoft.com/appx/manifest/foundation/windows10",
    "uap": "http://schemas.microsoft.com/appx/manifest/uap/windows10",
    "bm": "http://schemas.microsoft.com/appx/2010/blockmap",
}
BLOCK = 64 * 1024  # MSIX block size

REPO = pathlib.Path(__file__).resolve().parents[3]
CARGO_TOML = REPO / "Cargo.toml"
CHECKED_IN_DOCS = (
    ("THIRD-PARTY-NOTICES", REPO / "THIRD-PARTY-NOTICES"),
    ("LICENSE-MIT", REPO / "LICENSE-MIT"),
    ("LICENSE-APACHE", REPO / "LICENSE-APACHE"),
)

# Partner Center reserved identity values for Cockpit 360.
IDENTITY_NAME = "Ebbwater.Cockpit360"
IDENTITY_PUBLISHER = "CN=32700780-5AAE-4D15-A591-B49543B86C16"
PUBLISHER_DISPLAY_NAME = "Ebbwater"
DISPLAY_NAME = "Cockpit 360"
EXECUTABLE_NAME = "cockpit-360.exe"

SUPPORTED_LANGUAGES = ("en-US",)
BCP47 = re.compile(r"^[A-Za-z]{2,3}(-[A-Za-z0-9]{2,8})*$")


class Fail(Exception):
    pass


def check(cond: bool, msg: str) -> None:
    if not cond:
        raise Fail(msg)


def workspace_version() -> str:
    in_section = False
    for line in CARGO_TOML.read_text(encoding="utf-8").splitlines():
        if line.strip() == "[workspace.package]":
            in_section = True
            continue
        if in_section:
            if line.startswith("["):
                break
            if line.startswith("version = "):
                return line.split('"')[1]
    raise KeyError(f"no [workspace.package] version in {CARGO_TOML}")


def manifest_languages(manifest: ET.Element) -> list[str]:
    resources = manifest.find("f:Resources", NS)
    check(resources is not None, "manifest has no Resources (no declared language)")
    return [r.get("Language", "") for r in resources.findall("f:Resource", NS)]


def manifest_assets(manifest: ET.Element) -> list[str]:
    paths: list[str] = []

    def add(value: str | None) -> None:
        if value:
            paths.append(value.replace("\\", "/"))

    props = manifest.find("f:Properties", NS)
    check(props is not None, "manifest has no Properties")
    add(props.findtext("f:Logo", None, NS))
    app = manifest.find("f:Applications/f:Application", NS)
    check(app is not None, "manifest has no Application")
    add(app.get("Executable"))
    ve = app.find("uap:VisualElements", NS)
    check(ve is not None, "manifest has no uap:VisualElements")
    for attr in ("Square150x150Logo", "Square44x44Logo", "Square310x310Logo", "Square71x71Logo"):
        add(ve.get(attr))
    tile = ve.find("uap:DefaultTile", NS)
    if tile is not None:
        for attr in ("Wide310x150Logo", "Square310x310Logo", "Square71x71Logo"):
            add(tile.get(attr))
    splash = ve.find("uap:SplashScreen", NS)
    if splash is not None:
        add(splash.get("Image"))
    return [p for p in paths if p]


def main(argv: list[str]) -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("msix")
    ap.add_argument(
        "--expect-version",
        help="four-part Identity Version (default: the Cargo.toml version + .0)",
    )
    args = ap.parse_args(argv[1:])

    if args.expect_version:
        expect_version = args.expect_version
    else:
        try:
            expect_version = workspace_version() + ".0"
        except (OSError, KeyError, IndexError) as e:
            print(f"FAIL {args.msix}: cannot resolve the expected version: {e}", file=sys.stderr)
            return 1

    try:
        z = zipfile.ZipFile(args.msix)
        names = set(z.namelist())

        for part in ("AppxManifest.xml", "AppxBlockMap.xml", "[Content_Types].xml"):
            check(part in names, f"missing OPC part {part!r}")
        check(
            not any(n.lower().endswith("appxsignature.p7x") for n in names),
            "package is signed; the Store package must be submitted unsigned",
        )

        manifest = ET.fromstring(z.read("AppxManifest.xml"))
        ident = manifest.find("f:Identity", NS)
        check(ident is not None, "manifest has no Identity")
        check(
            ident.get("ProcessorArchitecture") == "x64",
            f"architecture is {ident.get('ProcessorArchitecture')!r}, expected x64",
        )
        check(
            ident.get("Version") == expect_version,
            f"Identity/Version is {ident.get('Version')!r}, expected {expect_version!r}",
        )
        check(
            ident.get("Name") == IDENTITY_NAME,
            f"Identity/Name is {ident.get('Name')!r}, expected {IDENTITY_NAME!r}",
        )
        check(
            ident.get("Publisher") == IDENTITY_PUBLISHER,
            f"Identity/Publisher is {ident.get('Publisher')!r}, expected {IDENTITY_PUBLISHER!r}",
        )
        check(
            manifest.findtext("f:Properties/f:PublisherDisplayName", "", NS)
            == PUBLISHER_DISPLAY_NAME,
            f"Properties/PublisherDisplayName must be {PUBLISHER_DISPLAY_NAME!r}",
        )
        app = manifest.find("f:Applications/f:Application", NS)
        check(app is not None, "manifest has no Application")
        check(
            app.get("Executable") == EXECUTABLE_NAME,
            f"Application/@Executable is {app.get('Executable')!r}, expected {EXECUTABLE_NAME}",
        )
        check(
            app.get("EntryPoint") == "Windows.FullTrustApplication",
            "Application/@EntryPoint must be Windows.FullTrustApplication (packaged desktop app)",
        )
        check(
            manifest.findtext("f:Properties/f:DisplayName", "", NS) == DISPLAY_NAME,
            f"Properties/DisplayName must be {DISPLAY_NAME}",
        )

        for asset in manifest_assets(manifest):
            check(asset in names, f"manifest references {asset!r}, which is not in the package")
        check(EXECUTABLE_NAME in names, f"{EXECUTABLE_NAME} is not in the package")

        declared = manifest_languages(manifest)
        check(declared, "manifest declares no Resource Language")
        for lang in declared:
            check(bool(BCP47.match(lang)), f"declared language {lang!r} is not well-formed BCP-47")
        check(
            {lang.lower() for lang in declared}
            == {lang.lower() for lang in SUPPORTED_LANGUAGES},
            f"declared languages {declared!r} are not exactly {list(SUPPORTED_LANGUAGES)!r}",
        )

        for member_name, repo_path in CHECKED_IN_DOCS:
            check(member_name in names, f"{member_name} is not in the package")
            expected = repo_path.read_bytes()
            check(bool(expected), f"{repo_path} is empty")
            packaged = z.read(member_name)
            check(
                packaged == expected,
                f"{member_name} in package differs from checked-in {repo_path}",
            )

        blockmap = ET.fromstring(z.read("AppxBlockMap.xml"))
        blocks = blockmap.findall("bm:File", NS)
        check(blocks, "block map lists no files")
        mapped: set[str] = set()
        for entry in blocks:
            name = entry.get("Name", "")
            norm = name.replace("\\", "/")
            mapped.add(norm)
            check(norm in names, f"block map references {name!r}, which is not in the package")
            raw = z.read(norm)
            check(
                int(entry.get("Size", "-1")) == len(raw),
                f"block map size for {name!r} does not match the packaged file",
            )
            hashes = entry.findall("bm:Block", NS)
            check(hashes, f"block map has no blocks for {name!r}")
            for i, block in enumerate(hashes):
                chunk = raw[i * BLOCK : (i + 1) * BLOCK]
                raw_digest = hashlib.sha256(chunk).digest()
                encoded = base64.b64encode(raw_digest).decode("ascii")
                check(
                    block.get("Hash") == encoded,
                    f"block {i} of {name!r} does not match its block-map hash",
                )
                if block.get("Size") is not None:
                    size = block.get("Size")
                    check(
                        size is not None and 0 < int(size) < len(chunk) + 1024,
                        f"block {i} of {name!r} has an implausible size in the block map",
                    )
        for name in names:
            if name in ("AppxBlockMap.xml", "[Content_Types].xml"):
                continue
            check(name in mapped, f"packaged file {name!r} has no block-map entry")

        print(
            f"OK {posixpath.basename(args.msix)}: {len(names)} parts, "
            f"{len(blocks)} block-map files, version {expect_version}, "
            f"languages {','.join(declared)}, notices+licenses verified, unsigned"
        )
        return 0
    except Fail as e:
        print(f"FAIL {args.msix}: {e}", file=sys.stderr)
        return 1
    except (zipfile.BadZipFile, ET.ParseError, KeyError, OSError) as e:
        print(f"FAIL {args.msix}: {type(e).__name__}: {e}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    raise SystemExit(main(sys.argv))
