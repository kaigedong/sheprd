#!/usr/bin/env python3
"""Package updater archives and emit the exact signed manifest payloads."""

import argparse
import gzip
import hashlib
import json
import os
from pathlib import Path
import re
import stat
import subprocess
import tarfile

# Match the per-asset limit in crates/sheprd-updater/src/release.rs.
ARCHIVE_LIMIT = 1024 * 1024 * 1024
EXPANDED_LIMIT = 1073741824
ENTRY_LIMIT = 10000
MANIFEST_LIMIT = 65536
LINUX_TARGETS = ("x86_64-unknown-linux-gnu", "aarch64-unknown-linux-gnu")
TARGETS = ("universal-apple-darwin", *LINUX_TARGETS)
WINDOWS_TARGETS = ("x86_64-pc-windows-msvc", "aarch64-pc-windows-msvc")
# Static sheprd-remote-control builds that Sheprd copies onto SSH and cloud
# machines of another platform (sheprd-updater's release/host.rs).
HOST_TARGETS = ("x86_64-unknown-linux-musl", "aarch64-unknown-linux-musl")
# Their static sheprd-acp, which chats on those machines run. Both travel in
# one archive with their signed manifest (schema 5) inside, so the release
# stays under installed updaters' asset limit (release/host_chat.rs).
HOST_CHAT_MANIFEST = ("host-chat-manifest.json", "host-chat-manifest.sig")


def host_chat_name(release, target):
    return f"sheprd-acp-{release}-{target}"


def host_chat_archive(release):
    return f"sheprd-acp-{release}-linux-musl.tar.gz"


# sheprd-relay-agent, which Sheprd installs over SSH on a machine it shares
# as a plain host: static on Linux, Developer ID signed on each Mac
# architecture. One archive with its signed manifest (schema 6) inside
# (release/host_agent.rs).
HOST_AGENT_TARGETS = ("x86_64-unknown-linux-musl", "aarch64-unknown-linux-musl",
                      "x86_64-apple-darwin", "aarch64-apple-darwin")
HOST_AGENT_MANIFEST = ("host-agent-manifest.json", "host-agent-manifest.sig")


def host_agent_name(release, target):
    return f"sheprd-relay-agent-{release}-{target}"


def host_agent_archive(release):
    return f"sheprd-relay-agent-{release}.tar.gz"


# The packed families: (schema, manifest, program, archive name).
PACKS = {
    "host-chats": (5, HOST_CHAT_MANIFEST, "sheprd-acp", host_chat_archive),
    "host-agents": (6, HOST_AGENT_MANIFEST, "sheprd-relay-agent", host_agent_archive),
}
ED25519_SPKI = bytes.fromhex("302a300506032b6570032100")


def version(value):
    """Calendar version: an eight-digit YYYYMMDD date and a same-day counter."""
    if not re.fullmatch(r"[1-9][0-9]{7}\.[1-9][0-9]*", value):
        raise ValueError("version must be YYYYMMDD.COUNTER without leading zeros")
    if any(int(component) > 2**64 - 1 for component in value.split(".")):
        raise ValueError("version components must fit unsigned 64-bit integers")
    return value


def public_key(value):
    if not re.fullmatch(r"[0-9a-f]{64}", value):
        raise ValueError("HERDR_UPDATE_PUBLIC_KEY must be 64 lowercase hex characters")
    return bytes.fromhex(value)


def check_key(openssl, pem, public):
    expected = ED25519_SPKI + public_key(public)
    actual = subprocess.run(
        [openssl, "pkey", "-in", str(pem), "-passin", "pass:", "-pubout", "-outform", "DER"],
        check=True, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL,
    ).stdout
    if actual != expected:
        raise ValueError("signing key is not the configured Ed25519 public key")


def asset_name(release, target):
    version(release)
    if target not in TARGETS:
        raise ValueError("unsupported target")
    suffix = "macos-universal.app" if target == TARGETS[0] else f"{target}-update"
    return f"sheprd-{release}-{suffix}.tar.gz"


def package(entries, destination, linux=False):
    """Never dereference symlinks or encode hardlinks/extended tar headers."""
    destination = Path(destination)
    count = total = 0
    # Exclusive creation prevents overwriting either inputs or existing releases.
    with destination.open("xb") as output:
        try:
            with gzip.GzipFile(filename="", mode="wb", fileobj=output, mtime=0) as zipped:
                with tarfile.open(fileobj=zipped, mode="w", format=tarfile.USTAR_FORMAT) as archive:
                    for path, name in entries:
                        count += 1
                        if count > ENTRY_LIMIT:
                            raise ValueError("archive exceeds entry limit")
                        info = path.lstat()
                        member = tarfile.TarInfo(name)
                        member.mode = stat.S_IMODE(info.st_mode)
                        if member.mode & 0o7000:
                            raise ValueError("special permission bits are not supported")
                        if stat.S_ISREG(info.st_mode):
                            member.size = info.st_size
                            total += member.size
                            if total > EXPANDED_LIMIT:
                                raise ValueError("archive exceeds expanded size limit")
                            if linux:
                                member.mode = 0o755
                            with path.open("rb") as source:
                                archive.addfile(member, source)
                        elif stat.S_ISDIR(info.st_mode) and not linux:
                            member.type = tarfile.DIRTYPE
                            archive.addfile(member)
                        elif stat.S_ISLNK(info.st_mode) and not linux:
                            member.type = tarfile.SYMTYPE
                            member.linkname = os.readlink(path)
                            if os.path.isabs(member.linkname) or "\\" in member.linkname:
                                raise ValueError("symlink must stay inside Sheprd.app")
                            depth = len(name.split("/")) - 1
                            for part in member.linkname.split("/"):
                                if part == "..":
                                    depth -= 1
                                elif part not in ("", "."):
                                    depth += 1
                                if depth < 1:
                                    raise ValueError("symlink must stay inside Sheprd.app")
                            archive.addfile(member)
                        else:
                            raise ValueError("archive contains unsupported file type")
                        # Include USTAR headers, file padding, end markers and record padding.
                        expanded = ((archive.offset + 1024 + 10239) // 10240) * 10240
                        if expanded > EXPANDED_LIMIT:
                            raise ValueError("archive exceeds expanded size limit including headers")
            if not 1 <= output.tell() <= ARCHIVE_LIMIT:
                raise ValueError("archive exceeds compressed size limit")
        except BaseException:
            destination.unlink()
            raise


def package_macos(app, destination):
    app = Path(app)
    if app.name != "Sheprd.app" or app.is_symlink() or not app.is_dir():
        raise ValueError("app must be a real Sheprd.app directory")
    if Path(destination).resolve().is_relative_to(app.resolve()):
        raise ValueError("archive destination must be outside the app")
    executable = app / "Contents/MacOS/sheprd"
    legacy = app / "Contents/MacOS/Herdr"
    if (executable.is_symlink() or not executable.is_file()
            or not executable.stat().st_mode & 0o111 or legacy.exists() or legacy.is_symlink()):
        raise ValueError("Sheprd.app must have a sole regular executable Contents/MacOS/sheprd")

    def entries(directory):
        yield directory, directory.relative_to(app.parent).as_posix()
        for child in sorted(directory.iterdir()):
            if child.is_symlink() and not child.resolve(strict=True).is_relative_to(app.resolve()):
                raise ValueError("symlink chain must stay inside Sheprd.app")
            if child.is_dir() and not child.is_symlink():
                yield from entries(child)
            else:
                yield child, child.relative_to(app.parent).as_posix()

    package(entries(app), destination)


def package_linux(binary, target, release, destination):
    version(release)
    name = f"sheprd-{release}-{target}"
    if target not in LINUX_TARGETS:
        raise ValueError("package-linux requires a supported Linux target")
    package([(Path(binary), name)], destination, linux=True)


def create(directory, release, require_all_targets=False, packages=False, windows=False, hosts=False,
           host_chats=False, host_agents=False):
    """Schema 1 lists the standalone archives, schema 2 the Linux packages,
    schema 3 the Windows installers, schema 4 the host builds, schema 5
    the host builds' sheprd-acp, and schema 6 sheprd-relay-agent; each family
    has its own manifest so a client never meets a target its schema does
    not know."""
    if packages + windows + hosts + host_chats + host_agents > 1:
        raise ValueError("a manifest lists one family: packages, Windows installers, host builds, "
                         "host chats, or host agents")
    directory = Path(directory)
    assets = []
    version(release)
    names = [(target, asset_name(release, target)) for target in TARGETS]
    schema, output = 1, "update-manifest.json"
    if packages:
        # The deployed bridge still requires legacy filenames at preparation.
        # Publication verifies these aliases match the canonical Sheprd bytes.
        names = [(target, f"Herdr-{release}-{target}.{extension}")
                 for target in LINUX_TARGETS for extension in ("deb", "rpm", "pkg.tar.zst")]
        schema, output = 2, "package-manifest.json"
    if windows:
        names = [(target, f"Sheprd-{release}-{target}-setup.exe") for target in WINDOWS_TARGETS]
        schema, output = 3, "windows-manifest.json"
    if hosts:
        names = [(target, f"sheprd-remote-control-{release}-{target}") for target in HOST_TARGETS]
        schema, output = 4, "host-manifest.json"
    if host_chats:
        names = [(target, host_chat_name(release, target)) for target in HOST_TARGETS]
        schema, output = 5, HOST_CHAT_MANIFEST[0]
    if host_agents:
        names = [(target, host_agent_name(release, target)) for target in HOST_AGENT_TARGETS]
        schema, output = 6, HOST_AGENT_MANIFEST[0]
    for target, name in names:
        path = directory / name
        if schema == 1 and not require_all_targets and not path.exists() and not path.is_symlink() and target != TARGETS[0]:
            continue
        if path.is_symlink() or not path.is_file():
            raise ValueError(f"missing or non-regular archive: {name}")
        size = path.stat().st_size
        if not 1 <= size <= ARCHIVE_LIMIT:
            raise ValueError(f"archive size outside permitted bounds: {name}")
        digest = hashlib.sha256()
        with path.open("rb") as source:
            for chunk in iter(lambda: source.read(65536), b""):
                digest.update(chunk)
        assets.append(dict(target=target, name=name, size=size, sha256=digest.hexdigest()))
    payload = json.dumps(dict(schema=schema, version=release, assets=assets), separators=(",", ":")).encode("ascii")
    if len(payload) > MANIFEST_LIMIT:
        raise ValueError("manifest exceeds 64 KiB")
    with (directory / output).open("xb") as manifest:
        manifest.write(payload)
    return payload


def pack(directory, release, family):
    """Packs a family's builds with their signed manifest into one archive,
    the manifest and its signature first, so a client checks them before it
    reads a program. Removes what it packed."""
    schema, names, program, archive_name = PACKS[family]
    directory = Path(directory)
    manifest, signature = (directory / name for name in names)
    if signature.stat().st_size != 64:
        raise ValueError(f"{family} signature must be raw 64-byte Ed25519")
    listed = json.loads(manifest.read_bytes())
    if listed.get("schema") != schema or listed.get("version") != version(release):
        raise ValueError(f"{family} manifest does not match this release")
    members = [(manifest, manifest.name), (signature, signature.name)]
    for asset in listed["assets"]:
        path = directory / asset["name"]
        if path.is_symlink() or not path.is_file() or path.stat().st_size != asset["size"]:
            raise ValueError(f"{family} build does not match its manifest: {asset['name']}")
        # Bytes changed since the manifest was written would be refused by
        # every client: refuse them here, before anything is deleted.
        with path.open("rb") as source:
            if hashlib.file_digest(source, "sha256").hexdigest() != asset["sha256"]:
                raise ValueError(f"{family} build does not match its manifest: {asset['name']}")
        members.append((path, f"{asset['target']}/{program}"))
    output = directory / archive_name(release)
    with output.open("xb") as raw, gzip.GzipFile(filename="", mode="wb", fileobj=raw, mtime=0) as compressed:
        with tarfile.open(fileobj=compressed, mode="w", format=tarfile.PAX_FORMAT) as archive:
            for path, name in members:
                info = tarfile.TarInfo(name)
                info.size = path.stat().st_size
                info.mode = 0o755 if name.endswith(f"/{program}") else 0o644
                info.mtime = 0
                with path.open("rb") as source:
                    archive.addfile(info, source)
    for path, _ in members:
        path.unlink()
    return output


def pack_host_chats(directory, release):
    return pack(directory, release, "host-chats")


def pack_host_agents(directory, release):
    return pack(directory, release, "host-agents")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="command", required=True)
    mac = commands.add_parser("package-macos")
    mac.add_argument("app")
    mac.add_argument("archive")
    linux = commands.add_parser("package-linux")
    linux.add_argument("binary")
    linux.add_argument("target", choices=LINUX_TARGETS)
    linux.add_argument("version")
    linux.add_argument("destination")
    manifest = commands.add_parser("create")
    manifest.add_argument("directory")
    manifest.add_argument("version")
    manifest.add_argument("--require-all-targets", action="store_true")
    family = manifest.add_mutually_exclusive_group()
    family.add_argument("--packages", action="store_true", help="write the separate signed Linux package manifest; require all six packages")
    family.add_argument("--windows", action="store_true", help="write the separate signed Windows installer manifest; require both signed installers")
    family.add_argument("--hosts", action="store_true", help="write the separate signed host build manifest; require both sheprd-remote-control builds")
    family.add_argument("--host-chats", action="store_true", help="write the host builds' sheprd-acp manifest (schema 5); require both builds")
    family.add_argument("--host-agents", action="store_true", help="write the sheprd-relay-agent manifest (schema 6); require all four builds")
    for name, what in (("pack-host-chats", "both sheprd-acp builds"),
                       ("pack-host-agents", "every sheprd-relay-agent build")):
        packing = commands.add_parser(name, help=f"pack the signed manifest and {what} into one archive")
        packing.add_argument("directory")
        packing.add_argument("version")
    commands.add_parser("validate-public-key")
    key = commands.add_parser("check-key")
    key.add_argument("openssl")
    key.add_argument("pem")
    args = parser.parse_args()
    try:
        if args.command == "package-macos":
            package_macos(args.app, args.archive)
        elif args.command == "package-linux":
            package_linux(args.binary, args.target, args.version, args.destination)
        elif args.command == "create":
            create(args.directory, args.version, args.require_all_targets, args.packages, args.windows, args.hosts,
                   args.host_chats, args.host_agents)
        elif args.command == "pack-host-chats":
            pack_host_chats(args.directory, args.version)
        elif args.command == "pack-host-agents":
            pack_host_agents(args.directory, args.version)
        elif args.command == "validate-public-key":
            public_key(os.environ.get("HERDR_UPDATE_PUBLIC_KEY", ""))
        else:
            check_key(args.openssl, args.pem, os.environ.get("HERDR_UPDATE_PUBLIC_KEY", ""))
    except (OSError, ValueError, subprocess.CalledProcessError) as error:
        parser.exit(1, f"update packaging failed: {error}\n")


if __name__ == "__main__":
    main()
