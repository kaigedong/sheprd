//! All untrusted paths are resolved one component at a time, relative to
//! open directories. No absolute-path second open after checking metadata.
use crate::native::files::{Action, EDIT, Error, READ, Request, Result, allowed, digest};
use rustix::{
    fs::{self, AtFlags, Mode, OFlags, RenameFlags},
    io::Errno,
};
use serde::Serialize;
use std::{
    fs::File,
    io::{Read, Write},
    os::unix::fs::MetadataExt,
    path::Path,
};

#[derive(Serialize, Debug)]
pub(super) struct Document {
    path: String,
    pub(super) text: String,
    pub(super) revision: String,
    pub(super) editable: bool,
    crlf: bool,
    bom: bool,
}

const FLAGS: OFlags = OFlags::CLOEXEC
    .union(OFlags::NOFOLLOW)
    .union(OFlags::NONBLOCK);

pub(super) fn root(path: &Path) -> Result<File> {
    Ok(fs::open(
        path,
        FLAGS | OFlags::RDONLY | OFlags::DIRECTORY,
        Mode::empty(),
    )?
    .into())
}

pub(super) fn identity(dir: &File, workspace: &str, branch: &str, path: &Path) -> Result<String> {
    let m = dir.metadata()?;
    Ok(digest(
        format!("{workspace}\0{branch}\0{path:?}\0{}:{}", m.dev(), m.ino()).as_bytes(),
    ))
}

fn child(dir: &File, name: &str, folder: bool) -> Result<File> {
    let flags = if folder {
        FLAGS | OFlags::DIRECTORY
    } else {
        FLAGS
    };
    let st = fs::statat(dir, name, AtFlags::SYMLINK_NOFOLLOW).map_err(access)?;
    let kind = fs::FileType::from_raw_mode(st.st_mode);
    if (folder && kind != fs::FileType::Directory) || (!folder && kind != fs::FileType::RegularFile)
    {
        return Err(Error::Denied);
    }
    let f: File = fs::openat(dir, name, flags | OFlags::RDONLY, Mode::empty())
        .map_err(access)?
        .into();
    let m = f.metadata()?;
    if m.dev() != dir.metadata()?.dev() || (!folder && (!m.is_file() || m.nlink() != 1)) {
        return Err(Error::Denied);
    }
    Ok(f)
}

fn access(e: Errno) -> Error {
    match e {
        Errno::NOENT => Error::Deleted,
        Errno::EXIST => Error::Exists,
        _ => Error::Denied,
    }
}

fn parent<'a>(root: &File, path: &'a str) -> Result<(File, &'a str)> {
    if !allowed(path) {
        return Err(Error::Denied);
    }
    let mut parts = path.split('/');
    let name = parts.next_back().ok_or(Error::Denied)?;
    let mut dir = root.try_clone()?;
    for part in parts {
        dir = child(&dir, part, true)?;
        // Never descend into a second checkout or a submodule.
        if !matches!(
            fs::statat(&dir, ".git", AtFlags::SYMLINK_NOFOLLOW),
            Err(Errno::NOENT)
        ) {
            return Err(Error::Denied);
        }
    }
    Ok((dir, name))
}

pub(super) fn visible(root: &File, path: &str, file: bool) -> bool {
    parent(root, path)
        .and_then(|(dir, name)| child(&dir, name, !file))
        .is_ok()
}

/// Return the descriptor we checked. Never reopen the name after validation.
pub(super) fn video(root: &File, path: &str) -> Result<(File, u64)> {
    let (dir, name) = parent(root, path)?;
    if !sheprd_library::mime_of(Path::new(name)).starts_with("video/") {
        return Err(Error::Denied);
    }
    let file = child(&dir, name, false)?;
    let size = file.metadata()?.len();
    if size > 512 * 1024 * 1024 {
        return Err(Error::Large);
    }
    Ok((file, size))
}

pub(super) fn read(root: &File, path: &str, limit: usize) -> Result<Document> {
    let (dir, name) = parent(root, path)?;
    load(&child(&dir, name, false)?, path, limit)
}

/// Charge all candidates against the scan budget, including binary
/// and invalid UTF-8 files which produce no hits.
pub(super) fn searchable(root: &File, path: &str, remaining: &mut usize) -> Result<Document> {
    let (dir, name) = parent(root, path)?;
    let f = child(&dir, name, false)?;
    let size = usize::try_from(f.metadata()?.len()).map_err(|_| Error::Large)?;
    if size > READ {
        return Err(Error::Large);
    }
    if size > *remaining {
        *remaining = 0;
        return Err(Error::Large);
    }
    *remaining -= size;
    load(&f, path, size)
}

// macOS adds provenance to newly created files itself, including our
// staged replacement. Refuse ACL xattrs, Finder data and other metadata.
fn replaceable_attributes(f: &File) -> bool {
    let mut names = [0u8; 128];
    match fs::flistxattr(f, &mut names[..]) {
        Ok(0) => true,
        #[cfg(target_os = "macos")]
        Ok(n) => &names[..n] == b"com.apple.provenance\0",
        _ => false,
    }
}

fn load(f: &File, path: &str, limit: usize) -> Result<Document> {
    let meta = f.metadata()?;
    if meta.len() > limit as u64 {
        return Err(Error::Large);
    }
    let mut bytes = Vec::new();
    f.take(limit as u64 + 1).read_to_end(&mut bytes)?;
    if bytes.len() > limit {
        return Err(Error::Large);
    }
    if bytes.contains(&0) {
        return Err(Error::Binary);
    }
    let text = std::str::from_utf8(&bytes).map_err(|_| Error::Binary)?;
    let bom = text.starts_with('\u{feff}');
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let crlf = text.contains("\r\n");
    let normalized = text.replace("\r\n", "\n");
    let editable = bytes.len() <= EDIT
        && !normalized.contains('\r')
        && (!crlf || normalized.replace('\n', "\r\n") == text)
        && meta.uid() == rustix::process::geteuid().as_raw()
        && meta.mode() & 0o7200 == 0o200
        && replaceable_attributes(f);
    Ok(Document {
        path: path.to_owned(),
        text: normalized,
        editable,
        bom,
        crlf,
        revision: digest(
            format!(
                "{}:{}:{}:{}",
                meta.dev(),
                meta.ino(),
                meta.mode(),
                digest(&bytes)
            )
            .as_bytes(),
        ),
    })
}

fn encoded(req: &Request) -> Result<Vec<u8>> {
    if req.text.len() > EDIT
        || req.text.contains(['\0', '\r'])
        || (!req.bom && req.text.starts_with('\u{feff}'))
    {
        return Err(Error::ReadOnly);
    }
    let mut text = if req.bom {
        "\u{feff}".to_owned()
    } else {
        String::new()
    };
    if req.crlf {
        text.push_str(&req.text.replace('\n', "\r\n"))
    } else {
        text.push_str(&req.text)
    }
    if text.len() > EDIT {
        return Err(Error::Large);
    }
    Ok(text.into_bytes())
}

pub(super) fn write(
    root: &File,
    req: &Request,
    validate: impl Fn() -> Result<()>,
) -> Result<Document> {
    let copy = matches!(req.action, Action::Copy);
    let (dir, name) = parent(root, &req.path)?;
    let target = if copy {
        if req.destination.contains('/')
            || !allowed(&req.destination)
            || req.destination.starts_with('.')
        {
            return Err(Error::Denied);
        }
        req.destination.as_str()
    } else {
        name
    };
    let path = if let Some((prefix, _)) = req.path.rsplit_once('/') {
        format!("{prefix}/{target}")
    } else {
        target.to_owned()
    };
    if !allowed(&path) {
        return Err(Error::Denied);
    }
    let bytes = encoded(req)?;
    let baseline = || {
        let f = child(&dir, name, false)?;
        let doc = load(&f, &req.path, READ)?;
        if req.revision != doc.revision {
            return Err(Error::Conflict);
        }
        if !doc.editable || (req.crlf, req.bom) != (doc.crlf, doc.bom) {
            return Err(Error::ReadOnly);
        }
        Ok(f.metadata()?)
    };
    let original = if copy { None } else { Some(baseline()?) };
    let temp = format!(".sheprd-file-{}", uuid::Uuid::new_v4());
    let mut staged: File = fs::openat(
        &dir,
        temp.as_str(),
        FLAGS | OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL,
        Mode::RUSR | Mode::WUSR,
    )?
    .into();
    let mut cleanup = true;
    let result = (|| {
        staged.write_all(&bytes)?;
        if let Some(meta) = original {
            if staged.metadata()?.gid() != meta.gid() {
                return Err(Error::ReadOnly);
            }
            fs::fchmod(&staged, Mode::from_raw_mode((meta.mode() & 0o777) as _))?;
        }
        staged.sync_all()?;
        validate()?;
        let (current, _) = parent(root, &path)?;
        if current.metadata()?.ino() != dir.metadata()?.ino() {
            return Err(Error::Moved);
        }
        if !copy {
            baseline()?;
        }
        let expected = staged.metadata()?.ino();
        if child(&dir, &temp, false)?.metadata()?.ino() != expected {
            cleanup = false;
            return Err(Error::Conflict);
        }
        let swap = || fs::renameat_with(&dir, temp.as_str(), &dir, target, RenameFlags::EXCHANGE);
        if copy {
            fs::renameat_with(&dir, temp.as_str(), &dir, target, RenameFlags::NOREPLACE)
                .map_err(access)?;
            cleanup = false;
        } else {
            // Exchange leaves the displaced inode available. If another
            // editor won the last race, restore it only while our staged
            // file is still present. Never unlink an unknown version.
            swap().map_err(access)?;
            cleanup = false;
            let displaced = child(&dir, &temp, false).and_then(|f| load(&f, &req.path, READ));
            if !displaced.is_ok_and(|doc| doc.revision == req.revision) {
                if child(&dir, target, false)?.metadata()?.ino() == expected {
                    swap()?;
                }
                return Err(Error::Conflict);
            }
            cleanup = true;
        }
        dir.sync_all()?;
        let result = read(root, &path, READ)?;
        if result.text != req.text
            || result.crlf != (req.crlf && req.text.contains('\n'))
            || result.bom != req.bom
        {
            return Err(Error::Conflict);
        }
        Ok(result)
    })();
    if cleanup {
        let _ = fs::unlinkat(&dir, temp.as_str(), AtFlags::empty());
    }
    result
}
