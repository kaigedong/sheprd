//! Direct delivery of local files and directories to a chosen destination on a
//! POSIX remote host, using atomic `.sheprd-part.*` staging and non-clobbering
//! `keep_both` naming (`name (2).ext`).

use super::{Error, LINE_LIMIT, Result};
use crate::catalog::validate_target;
use std::{path::PathBuf, process::Command, sync::atomic::AtomicBool};

/// Failure from a host delivery batch, retaining any leading items that had
/// already landed on the remote host so a retry only sends the remainder.
#[derive(Debug, thiserror::Error)]
#[error("{source}")]
pub struct DeliveryError {
    /// Remote paths for the leading items in `paths` that completed before the error.
    pub delivered: Vec<String>,
    /// Underlying error that stopped the remaining items.
    #[source]
    pub source: Error,
}

impl DeliveryError {
    fn none(source: Error) -> Self {
        Self {
            delivered: Vec::new(),
            source,
        }
    }
}

/// Where files dropped onto a remote host land.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DeliveryDestination {
    /// `$HOME/sheprd-inbox` (created if absent).
    Inbox,
    /// An existing directory on the remote host (for example, a workspace checkout).
    Directory(String),
}

impl DeliveryDestination {
    fn validate(&self) -> Result<()> {
        match self {
            Self::Inbox => Ok(()),
            Self::Directory(path) => {
                if path.is_empty() || path.len() > LINE_LIMIT || path.chars().any(char::is_control)
                {
                    return Err(Error::UploadName);
                }
                Ok(())
            }
        }
    }
}

/// Deliver regular files and directories to `destination` on a POSIX SSH host.
///
/// Blocking: call only on a background worker. Accepts at most 256 paths;
/// existing files or directories at the destination are never overwritten
/// (`name (2).ext` is picked instead). Linux and macOS clients only.
pub fn deliver_to_host(
    target: &str,
    paths: &[PathBuf],
    destination: &DeliveryDestination,
    cancelled: &AtomicBool,
    progress: impl FnMut(u64, u64),
) -> std::result::Result<Vec<String>, DeliveryError> {
    validate_target(target).map_err(DeliveryError::none)?;
    deliver_to_host_with(paths, destination, cancelled, progress, |script| {
        Ok(crate::ssh::command(target, script))
    })
}

/// Deliver regular files and directories through a caller-selected POSIX
/// command route (such as SSH or a cloud provider exec command).
pub fn deliver_to_host_with(
    paths: &[PathBuf],
    destination: &DeliveryDestination,
    cancelled: &AtomicBool,
    progress: impl FnMut(u64, u64),
    command: impl FnMut(&str) -> Result<Command>,
) -> std::result::Result<Vec<String>, DeliveryError> {
    if paths.len() > 256 {
        return Err(DeliveryError::none(Error::UploadPathLimit));
    }
    destination.validate().map_err(DeliveryError::none)?;
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    {
        posix::deliver(paths, destination, cancelled, progress, command)
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    {
        let _ = (paths, destination, cancelled, progress, command);
        Err(DeliveryError::none(Error::UploadUnsupported))
    }
}

/// Split a basename into `(stem, ext)` for `keep_both` suffixes (`stem (2)ext`).
/// Directories keep the whole name as `stem` so `v1.0` becomes `v1.0 (2)`.
#[cfg(any(target_os = "linux", target_os = "macos"))]
pub(super) fn split_keep_both(name: &str, is_dir: bool) -> (&str, &str) {
    if is_dir {
        return (name, "");
    }
    for compound in [".tar.gz", ".tar.zst", ".tar.bz2", ".tar.xz", ".tar.lz4"] {
        if let Some(stem) = name.strip_suffix(compound)
            && !stem.is_empty()
            && stem != "."
        {
            return (stem, compound);
        }
    }
    match name.rsplit_once('.') {
        Some((stem, ext)) if !stem.is_empty() && !ext.is_empty() => {
            (&name[..stem.len()], &name[stem.len()..])
        }
        _ => (name, ""),
    }
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
mod posix {
    use super::*;
    use crate::{
        StorageOperation,
        ssh::{ChildGuard, quote},
        upload::posix::{
            check, copy, finish, retry, set_nonblocking, shell, spawn_piped, total_size,
            write_bytes,
        },
    };
    use std::{
        fs::{self, File},
        io::{self, Read, Write},
        os::unix::fs::PermissionsExt,
        path::Path,
        process::Stdio,
        time::{Duration, Instant},
    };

    const CHUNK: usize = 65536;
    const POLL: Duration = Duration::from_millis(10);
    const MAX_DIR_ENTRIES: usize = 20_000;
    const MAX_DIR_DEPTH: usize = 64;

    enum Source {
        File {
            file: File,
            name: String,
            len: u64,
            mode: u32,
        },
        Directory {
            dir: PathBuf,
            name: String,
            est_bytes: u64,
            mode: u32,
        },
    }

    fn walk_dir_size(
        dir: &Path,
        depth: usize,
        entries: &mut usize,
        cancelled: &AtomicBool,
    ) -> Result<u64> {
        if depth > MAX_DIR_DEPTH {
            return Err(Error::UploadPathLimit);
        }
        check(cancelled, Instant::now())?;
        let mut total = 0u64;
        let read = fs::read_dir(dir)
            .map_err(|e| Error::storage(StorageOperation::Open, dir, Error::UploadIo(e)))?;
        for entry in read {
            check(cancelled, Instant::now())?;
            *entries += 1;
            if *entries > MAX_DIR_ENTRIES {
                return Err(Error::UploadPathLimit);
            }
            let entry = entry
                .map_err(|e| Error::storage(StorageOperation::Metadata, dir, Error::UploadIo(e)))?;
            let path = entry.path();
            let meta = fs::symlink_metadata(&path).map_err(|e| {
                Error::storage(StorageOperation::Metadata, &path, Error::UploadIo(e))
            })?;
            if meta.is_file() {
                total = total
                    .checked_add(meta.len())
                    .ok_or(Error::UploadSizeOverflow)?;
            } else if meta.is_dir() {
                let sub = walk_dir_size(&path, depth + 1, entries, cancelled)?;
                total = total.checked_add(sub).ok_or(Error::UploadSizeOverflow)?;
            } else if meta.file_type().is_symlink() {
                // Keep internal symlinks untouched in the tar archive.
            } else {
                return Err(Error::UploadNotFile);
            }
        }
        Ok(total)
    }

    fn prepare(paths: &[PathBuf], cancelled: &AtomicBool) -> Result<(Vec<Source>, u64)> {
        let mut sources = Vec::with_capacity(paths.len());
        let mut sizes = Vec::with_capacity(paths.len());
        for path in paths {
            check(cancelled, Instant::now())?;
            let name = path
                .file_name()
                .and_then(|s| s.to_str())
                .filter(|s| {
                    !s.is_empty() && !matches!(*s, "." | "..") && !s.chars().any(char::is_control)
                })
                .ok_or(Error::UploadName)?;
            let fd = rustix::fs::open(
                path,
                rustix::fs::OFlags::RDONLY
                    | rustix::fs::OFlags::NONBLOCK
                    | rustix::fs::OFlags::CLOEXEC,
                rustix::fs::Mode::empty(),
            )
            .map_err(|e| Error::storage(StorageOperation::Open, path, Error::UploadIo(e.into())))?;
            let file = File::from(fd);
            check(cancelled, Instant::now())?;
            let metadata = file.metadata().map_err(|e| {
                Error::storage(StorageOperation::Metadata, path, Error::UploadIo(e))
            })?;
            let raw_mode = metadata.permissions().mode() & 0o777;
            if metadata.is_file() {
                let len = metadata.len();
                let mode = if name.starts_with('.') {
                    0o600
                } else {
                    (raw_mode & 0o644) | 0o600
                };
                sizes.push(len);
                sources.push(Source::File {
                    file,
                    name: name.to_owned(),
                    len,
                    mode,
                });
            } else if metadata.is_dir() {
                drop(file);
                let mode = if name.starts_with('.') {
                    0o700
                } else {
                    (raw_mode & 0o755) | 0o700
                };
                let dir = if path.is_relative() {
                    PathBuf::from(".").join(path)
                } else {
                    path.clone()
                };
                let mut entries = 0usize;
                let est = walk_dir_size(path, 0, &mut entries, cancelled)?.max(1);
                sizes.push(est);
                sources.push(Source::Directory {
                    dir,
                    name: name.to_owned(),
                    est_bytes: est,
                    mode,
                });
            } else {
                return Err(Error::UploadNotFile);
            }
        }
        check(cancelled, Instant::now())?;
        let total = total_size(sizes)?;
        Ok((sources, total))
    }

    fn resolve_dest_snippet(destination: &DeliveryDestination) -> String {
        match destination {
            DeliveryDestination::Inbox => {
                r#"home=$(CDPATH= cd -P -- "${HOME:-}" && pwd -P) || exit 1
dest="${home%/}/sheprd-inbox"
(umask 077 && mkdir -p -- "$dest") || exit 1
dest=$(CDPATH= cd -P -- "$dest" && pwd -P) || exit 1"#
                    .to_owned()
            }
            DeliveryDestination::Directory(dir) => format!(
                r#"raw={dir}
case "$raw" in
  "~") raw="${{HOME:-}}" ;;
  "~/"*) raw="${{HOME%/}}/${{raw#~/}}" ;;
esac
dest=$(CDPATH= cd -P -- "$raw" && pwd -P) || exit 1"#,
                dir = quote(dir)
            ),
        }
    }

    fn receive_file_command(
        destination: &DeliveryDestination,
        name: &str,
        len: u64,
        mode: u32,
    ) -> String {
        let (stem, ext) = split_keep_both(name, false);
        let octal_mode = format!("{mode:04o}");
        // Files publish strictly through atomic `link(2)` (`link` or GNU `ln -T`),
        // never a check-then-rename fallback, so a concurrent writer's file can
        // never be clobbered and an existing directory is never entered.
        shell(&format!(
            r#"umask 077
part=
probe=
complete=0
trap 'if [ -n "$probe" ]; then rm -f -- "$probe"; fi; if [ "$complete" != 1 ] && [ -n "$part" ]; then rm -f -- "$part"; fi' 0
trap 'exit 1' HUP INT TERM
{resolve}
part=$(mktemp "${{dest%/}}/.sheprd-part.XXXXXXXXXXXX") || exit 1
printf 'sheprd-deliver-ready:1\n%s\n' "$dest" || exit 1
cat > "$part" || exit 1
bytes=$(wc -c < "$part" | tr -d '[:space:]') || exit 1
[ "$bytes" = {len} ] || exit 1
chmod {octal_mode} "$part" || exit 1
probe="${{part}}.hl"
link_mode=
if command -v link >/dev/null 2>&1 && link "$part" "$probe" 2>/dev/null; then
  rm -f -- "$probe"
  probe=
  link_mode=link
elif ln -T -- "$part" "$probe" 2>/dev/null; then
  rm -f -- "$probe"
  probe=
  link_mode=ln_t
else
  exit 1
fi
name={name}
stem={stem}
ext={ext}
n=1
final=
while [ "$n" -le 999 ]; do
  if [ "$n" -eq 1 ]; then
    cand="${{dest%/}}/$name"
  else
    cand="${{dest%/}}/$stem ($n)$ext"
  fi
  if [ "$link_mode" = link ]; then
    if link "$part" "$cand" 2>/dev/null; then
      rm -f -- "$part"
      final="$cand"
      break
    fi
  elif ln -T -- "$part" "$cand" 2>/dev/null; then
    rm -f -- "$part"
    final="$cand"
    break
  fi
  n=$((n + 1))
done
[ -n "$final" ] || exit 1
printf 'sheprd-deliver-complete:1\n%s\n' "$final" || exit 1
complete=1
"#,
            resolve = resolve_dest_snippet(destination),
            name = quote(name),
            stem = quote(stem),
            ext = quote(ext),
        ))
    }

    fn receive_dir_command(destination: &DeliveryDestination, name: &str, mode: u32) -> String {
        let octal_mode = format!("{mode:04o}");
        let umask_line = if name.starts_with('.') {
            "umask 077"
        } else {
            "umask 022"
        };
        // Directories extract hidden inside a 0700 staging dir, apply the
        // preserved root permissions, and publish via a single rename:
        // - GNU `mv --update=none-fail -T` / `mv -n -T` (RENAME_NOREPLACE on Linux)
        // - `perl` `rename(2)` on BSD/macOS (atomic against files/symlinks via
        //   ENOTDIR and non-empty dirs via ENOTEMPTY, and never nests)
        // Concurrent Sheprd drops serialize on a lock outside `$dest` so no
        // delivered filename in `$dest` can ever collide with the lock.
        shell(&format!(
            r#"{umask_line}
stage=
lock=
locked=0
complete=0
trap 'if [ "$locked" = 1 ] && [ -n "$lock" ]; then rmdir -- "$lock" 2>/dev/null || true; fi; if [ "$complete" != 1 ] && [ -n "$stage" ]; then chmod -R u+w "$stage" 2>/dev/null || true; rm -rf -- "$stage"; fi' 0
trap 'exit 1' HUP INT TERM
{resolve}
lock_root=
if [ -n "${{HOME:-}}" ] && lock_home=$(CDPATH= cd -P -- "$HOME" 2>/dev/null && pwd -P); then
  cand_lock_root="${{lock_home%/}}/.cache/sheprd/locks"
  if (umask 077 && mkdir -p -- "$cand_lock_root" 2>/dev/null) && [ -d "$cand_lock_root" ] && [ ! -L "$cand_lock_root" ] && [ -w "$cand_lock_root" ]; then
    lock_root="$cand_lock_root"
  fi
fi
if [ -z "$lock_root" ]; then
  lock_tmp=$(CDPATH= cd -P -- "${{TMPDIR:-/tmp}}" && pwd -P) || exit 1
  cand_lock_root="${{lock_tmp%/}}/sheprd-locks-$(id -u)"
  if (umask 077 && mkdir -p -- "$cand_lock_root" 2>/dev/null) && [ -d "$cand_lock_root" ] && [ ! -L "$cand_lock_root" ] && [ -w "$cand_lock_root" ]; then
    lock_root="$cand_lock_root"
  fi
fi
[ -n "$lock_root" ] || exit 1
stage=$(mktemp -d "${{dest%/}}/.sheprd-part.XXXXXXXXXXXX") || exit 1
mkdir -m 0700 -- "$stage/payload" || exit 1
printf 'sheprd-deliver-ready:1\n%s\n' "$dest" || exit 1
tar -xzf - -C "$stage/payload" || exit 1
chmod {octal_mode} "$stage/payload" || exit 1
publish_mode=
if mkdir -- "$stage/.probe-src" 2>/dev/null; then
  if mv --update=none-fail -T -- "$stage/.probe-src" "$stage/.probe-dst" 2>/dev/null && [ -d "$stage/.probe-dst" ]; then
    publish_mode=mv_none_fail
    rmdir -- "$stage/.probe-dst" 2>/dev/null || true
  elif mv -n -T -- "$stage/.probe-src" "$stage/.probe-dst" 2>/dev/null && [ -d "$stage/.probe-dst" ]; then
    publish_mode=mv_nt
    rmdir -- "$stage/.probe-dst" 2>/dev/null || true
  else
    rmdir -- "$stage/.probe-src" "$stage/.probe-dst" 2>/dev/null || true
  fi
fi
if [ -z "$publish_mode" ] && command -v perl >/dev/null 2>&1; then
  publish_mode=perl
fi
[ -n "$publish_mode" ] || exit 1
cksum_out=$(printf '%s' "$dest" | cksum) || exit 1
set -- $cksum_out
lock="${{lock_root%/}}/publish-${{1}}-${{2}}.lock"
tries=0
while ! mkdir -m 0700 -- "$lock" 2>/dev/null; do
  tries=$((tries + 1))
  [ "$tries" -le 300 ] || exit 1
  sleep 0.05 2>/dev/null || sleep 1
done
locked=1
name={name}
n=1
final=
while [ "$n" -le 999 ]; do
  if [ "$n" -eq 1 ]; then
    cand="${{dest%/}}/$name"
  else
    cand="${{dest%/}}/$name ($n)"
  fi
  if [ ! -e "$cand" ] && [ ! -L "$cand" ]; then
    if [ "$publish_mode" = mv_none_fail ] && mv --update=none-fail -T -- "$stage/payload" "$cand" 2>/dev/null && [ ! -e "$stage/payload" ]; then
      final="$cand"
      break
    elif [ "$publish_mode" = mv_nt ] && mv -n -T -- "$stage/payload" "$cand" 2>/dev/null && [ ! -e "$stage/payload" ]; then
      final="$cand"
      break
    elif [ "$publish_mode" = perl ] && perl -e 'exit 1 if -e $ARGV[1] || -l $ARGV[1]; rename($ARGV[0], $ARGV[1]) or exit 1' "$stage/payload" "$cand" 2>/dev/null && [ ! -e "$stage/payload" ]; then
      final="$cand"
      break
    fi
  fi
  n=$((n + 1))
done
rmdir -- "$lock" 2>/dev/null || true
locked=0
[ -n "$final" ] || exit 1
rmdir -- "$stage" 2>/dev/null || rm -rf -- "$stage"
stage=
printf 'sheprd-deliver-complete:1\n%s\n' "$final" || exit 1
complete=1
"#,
            resolve = resolve_dest_snippet(destination),
            name = quote(name),
        ))
    }

    fn valid_remote_result(dest: &str, path: &str) -> bool {
        if !dest.starts_with('/')
            || !path.starts_with('/')
            || path.len() > LINE_LIMIT
            || path.chars().any(char::is_control)
        {
            return false;
        }
        let prefix = dest.trim_end_matches('/');
        let Some(rest) = path.strip_prefix(prefix) else {
            return false;
        };
        let Some(name) = rest.strip_prefix('/') else {
            return false;
        };
        !name.is_empty() && !name.contains('/') && !matches!(name, "." | "..")
    }

    const MAX_TRAILING_DRAIN: usize = 64 * 1024;

    fn stream_tar(
        dir: &Path,
        writer: &mut impl Write,
        cancelled: &AtomicBool,
        last: &mut Instant,
        on_bytes: impl FnMut(u64),
    ) -> Result<()> {
        let mut tar_cmd = crate::new_command("tar");
        // `-C <dir> .` is portable across GNU tar (Linux) and BSD tar (macOS),
        // follows a top-level directory symlink via chdir, and preserves
        // internal symlinks without following them.
        tar_cmd
            .env("COPYFILE_DISABLE", "1")
            .args(["-czf", "-", "-C"])
            .arg(dir)
            .arg(".");
        stream_tar_command(tar_cmd, writer, cancelled, last, on_bytes)
    }

    fn write_or_detect_closed(
        writer: &mut impl Write,
        bytes: &[u8],
        cancelled: &AtomicBool,
        last: &mut Instant,
        on_bytes: &mut impl FnMut(u64),
    ) -> Result<bool> {
        match write_bytes(writer, bytes, cancelled, last, on_bytes) {
            Ok(()) => Ok(false),
            Err(Error::UploadIo(e)) if e.kind() == io::ErrorKind::BrokenPipe => Ok(true),
            Err(err) => Err(err),
        }
    }

    fn stream_tar_command(
        mut tar_cmd: Command,
        writer: &mut impl Write,
        cancelled: &AtomicBool,
        last: &mut Instant,
        mut on_bytes: impl FnMut(u64),
    ) -> Result<()> {
        tar_cmd
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        let mut tar_child = ChildGuard(tar_cmd.spawn().map_err(Error::UploadIo)?);
        let mut tar_out = tar_child
            .0
            .stdout
            .take()
            .ok_or_else(|| Error::UploadIo(io::ErrorKind::BrokenPipe.into()))?;
        set_nonblocking(&tar_out)?;
        let mut buffer = [0u8; CHUNK];
        let mut exit_status = None;
        let mut peer_closed = false;
        let mut drained_after_close = 0usize;
        loop {
            check(cancelled, *last)?;
            match tar_out.read(&mut buffer) {
                Ok(0) => break,
                Ok(n) => {
                    *last = Instant::now();
                    if peer_closed {
                        drained_after_close = drained_after_close.saturating_add(n);
                        if drained_after_close >= MAX_TRAILING_DRAIN {
                            // Remote closed stdin well before the archive ended;
                            // stop packing and let the caller report remote exit.
                            return Ok(());
                        }
                    } else if write_or_detect_closed(
                        writer,
                        &buffer[..n],
                        cancelled,
                        last,
                        &mut on_bytes,
                    )? {
                        peer_closed = true;
                    }
                }
                Err(e) if retry(&e) => {
                    if let Some(status) = tar_child.0.try_wait().map_err(Error::UploadIo)? {
                        exit_status = Some(status);
                        loop {
                            match tar_out.read(&mut buffer) {
                                Ok(0) => break,
                                Ok(n) => {
                                    *last = Instant::now();
                                    if !peer_closed
                                        && write_or_detect_closed(
                                            writer,
                                            &buffer[..n],
                                            cancelled,
                                            last,
                                            &mut on_bytes,
                                        )?
                                    {
                                        peer_closed = true;
                                    }
                                }
                                Err(e) if retry(&e) => break,
                                Err(e) => return Err(Error::UploadIo(e)),
                            }
                        }
                        break;
                    }
                    std::thread::sleep(POLL);
                }
                Err(e) => return Err(Error::UploadIo(e)),
            }
        }
        let status = match exit_status {
            Some(status) => status,
            None => loop {
                check(cancelled, *last)?;
                if let Some(status) = tar_child.0.try_wait().map_err(Error::UploadIo)? {
                    break status;
                }
                std::thread::sleep(POLL);
            },
        };
        if !status.success() {
            return Err(Error::UploadExit { status });
        }
        Ok(())
    }

    fn read_line(
        stream: &mut impl Read,
        child: &mut ChildGuard,
        cancelled: &AtomicBool,
        last: &mut Instant,
    ) -> Result<String> {
        let mut bytes = Vec::new();
        loop {
            check(cancelled, *last)?;
            let mut byte = [0];
            match stream.read(&mut byte) {
                Ok(0) => return Err(Error::UploadResponse),
                Ok(_) => {
                    *last = Instant::now();
                    if byte[0] == b'\n' {
                        return String::from_utf8(bytes).map_err(|_| Error::UploadResponse);
                    }
                    if bytes.len() >= LINE_LIMIT {
                        return Err(Error::UploadResponse);
                    }
                    bytes.push(byte[0]);
                }
                Err(e) if retry(&e) => {
                    if let Some(status) = child.0.try_wait().map_err(Error::UploadIo)? {
                        loop {
                            match stream.read(&mut byte) {
                                Ok(0) => break,
                                Ok(_) => {
                                    *last = Instant::now();
                                    if byte[0] == b'\n' {
                                        return String::from_utf8(bytes)
                                            .map_err(|_| Error::UploadResponse);
                                    }
                                    if bytes.len() >= LINE_LIMIT {
                                        return Err(Error::UploadResponse);
                                    }
                                    bytes.push(byte[0]);
                                }
                                Err(e) if retry(&e) => break,
                                Err(e) => return Err(Error::UploadIo(e)),
                            }
                        }
                        if !status.success() {
                            return Err(Error::UploadExit { status });
                        }
                        return Err(Error::UploadResponse);
                    }
                    std::thread::sleep(POLL);
                }
                Err(e) => return Err(Error::UploadIo(e)),
            }
        }
    }

    pub(super) fn deliver(
        paths: &[PathBuf],
        destination: &DeliveryDestination,
        cancelled: &AtomicBool,
        mut progress: impl FnMut(u64, u64),
        mut command: impl FnMut(&str) -> Result<Command>,
    ) -> std::result::Result<Vec<String>, DeliveryError> {
        let (sources, total) = prepare(paths, cancelled).map_err(DeliveryError::none)?;
        let mut sent = 0u64;
        progress(0, total);
        let mut delivered = Vec::with_capacity(sources.len());
        let outcome: Result<()> = (|| {
            for source in sources {
                check(cancelled, Instant::now())?;
                let mut last = Instant::now();
                match source {
                    Source::File {
                        mut file,
                        name,
                        len,
                        mode,
                    } => {
                        let script = receive_file_command(destination, &name, len, mode);
                        let (mut stdin, mut stdout, mut child) = spawn_piped(command(&script)?)?;
                        if read_line(&mut stdout, &mut child, cancelled, &mut last)?
                            != "sheprd-deliver-ready:1"
                        {
                            return Err(Error::UploadResponse);
                        }
                        let dest = read_line(&mut stdout, &mut child, cancelled, &mut last)?;
                        copy(&mut file, &mut stdin, len, cancelled, &mut last, |n| {
                            sent = sent.saturating_add(n);
                            progress(sent.min(total), total);
                        })?;
                        check(cancelled, last)?;
                        drop(stdin);
                        if read_line(&mut stdout, &mut child, cancelled, &mut last)?
                            != "sheprd-deliver-complete:1"
                        {
                            return Err(Error::UploadResponse);
                        }
                        let final_path = read_line(&mut stdout, &mut child, cancelled, &mut last)?;
                        if !valid_remote_result(&dest, &final_path) {
                            return Err(Error::UploadResponse);
                        }
                        finish(&mut stdout, &mut child, cancelled, last)?;
                        delivered.push(final_path);
                    }
                    Source::Directory {
                        dir,
                        name,
                        est_bytes,
                        mode,
                    } => {
                        let script = receive_dir_command(destination, &name, mode);
                        let (mut stdin, mut stdout, mut child) = spawn_piped(command(&script)?)?;
                        if read_line(&mut stdout, &mut child, cancelled, &mut last)?
                            != "sheprd-deliver-ready:1"
                        {
                            return Err(Error::UploadResponse);
                        }
                        let dest = read_line(&mut stdout, &mut child, cancelled, &mut last)?;
                        let start_sent = sent;
                        let ceiling = start_sent.saturating_add(est_bytes).min(total);
                        let mut streamed = 0u64;
                        stream_tar(&dir, &mut stdin, cancelled, &mut last, |n| {
                            streamed = streamed.saturating_add(n);
                            let shown = start_sent.saturating_add(streamed).min(ceiling);
                            progress(shown, total);
                        })?;
                        check(cancelled, last)?;
                        drop(stdin);
                        if read_line(&mut stdout, &mut child, cancelled, &mut last)?
                            != "sheprd-deliver-complete:1"
                        {
                            return Err(Error::UploadResponse);
                        }
                        let final_path = read_line(&mut stdout, &mut child, cancelled, &mut last)?;
                        if !valid_remote_result(&dest, &final_path) {
                            return Err(Error::UploadResponse);
                        }
                        finish(&mut stdout, &mut child, cancelled, last)?;
                        sent = start_sent.saturating_add(est_bytes).min(total);
                        progress(sent, total);
                        delivered.push(final_path);
                    }
                }
            }
            check(cancelled, Instant::now())?;
            Ok(())
        })();
        match outcome {
            Ok(()) => Ok(delivered),
            Err(source) => Err(DeliveryError { delivered, source }),
        }
    }

    #[cfg(test)]
    #[allow(clippy::unwrap_used, clippy::expect_used)]
    mod tests {
        include!("tests/deliver.rs");
    }
}
