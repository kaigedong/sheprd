use super::*;
use anyhow::Context;

#[test]
fn missing_pack_publishes_null_without_creating_cache_dir() -> anyhow::Result<()> {
    let tmp = tempfile::tempdir()?;
    let pack = tmp.path().join("material");
    let cache = tmp.path().join("cache").join("material");

    assert_eq!(snapshot(&pack, &cache), Value::Null);
    assert!(
        !cache.exists(),
        "cache dir must not be created when no pack exists"
    );
    Ok(())
}

#[test]
fn syncs_pngs_and_folder_theme_into_cache() -> anyhow::Result<()> {
    let tmp = tempfile::tempdir()?;
    let pack = tmp.path().join("pack");
    let cache = tmp.path().join("cache");
    fs::create_dir_all(pack.join("png"))?;
    fs::create_dir_all(pack.join("icons"))?;

    fs::write(pack.join("png/rust.png"), b"png-rust")?;
    fs::write(pack.join("png/folder-src.png"), b"png-src")?;
    fs::write(pack.join("png/folder-src-open.png"), b"png-src-open")?;
    fs::write(pack.join("png/folder.png"), b"png-folder")?;
    fs::write(pack.join("icons/folder-docs.svg"), b"<svg/>")?;
    // Non-PNG files in `png/` are ignored by `sync_pngs`.
    fs::write(pack.join("png/notes.txt"), b"ignore")?;
    // A traversal target outside `pack/png` must never be cached.
    fs::write(pack.join("secret.png"), b"nope")?;

    fs::write(
        pack.join("material-icons.json"),
        json!({
            "folder": "folder",
            "folderExpanded": "missing-open",
            "rootFolder": "folder",
            "rootFolderExpanded": "folder",
            "folderNames": {
                "Src": "folder-src",
                "source": "folder-src",
                "docs": "folder-docs",
                "escape": "../secret",
                "nested": "sub/icon"
            },
            "folderNamesExpanded": {
                "Src": "folder-src-open",
                "source": "folder-src-open"
            }
        })
        .to_string(),
    )?;

    let value = snapshot(&pack, &cache);
    assert_eq!(value["dir"], cache.to_string_lossy().as_ref());
    assert_eq!(value["icons"]["rust.png"], true);
    assert_eq!(value["icons"]["folder-src.png"], true);
    assert!(value["icons"].get("notes.txt").is_none());

    // `Src` and `source` share one deduplicated 1-based style entry.
    let folders = &value["folders"];
    let src_idx = folders["names"]["src"]
        .as_u64()
        .context("src folder index")? as usize;
    let source_idx = folders["names"]["source"]
        .as_u64()
        .context("source folder index")? as usize;
    assert_eq!(src_idx, source_idx);
    assert_eq!(
        folders["styles"][src_idx - 1],
        json!(["folder-src.png", "folder-src-open.png"])
    );

    // SVG fallback works when no PNG exists for that stem.
    let docs_idx = folders["names"]["docs"]
        .as_u64()
        .context("docs folder index")? as usize;
    assert_eq!(
        folders["styles"][docs_idx - 1],
        json!(["folder-docs.svg", null])
    );

    // Traversal stems are rejected and never cached.
    assert!(folders["names"].get("escape").is_none());
    assert!(folders["names"].get("nested").is_none());
    assert!(!cache.join("secret.png").exists());

    assert_eq!(folders["default"], json!(["folder.png", null]));
    assert_eq!(folders["root"], json!(["folder.png", "folder.png"]));

    // Cached files were copied intact.
    assert_eq!(fs::read(cache.join("rust.png"))?, b"png-rust");
    assert_eq!(fs::read(cache.join("folder-docs.svg"))?, b"<svg/>");

    // Updating an icon's size refreshes the cached copy.
    fs::write(pack.join("png/rust.png"), b"png-rust-v2")?;
    let _ = snapshot(&pack, &cache);
    assert_eq!(fs::read(cache.join("rust.png"))?, b"png-rust-v2");
    Ok(())
}

#[test]
fn resolve_dirs_returns_none_without_home_or_xdg_cache_home() -> anyhow::Result<()> {
    let tmp = tempfile::tempdir()?;
    let pack = tmp.path().join("pack");
    fs::create_dir_all(pack.join("png"))?;

    // Simulates Windows where neither HOME nor XDG_CACHE_HOME is set.
    let resolved = resolve_dirs_with(|name| match name {
        "MATERIAL_ICON_THEME_DIR" => Some(pack.as_os_str().to_owned()),
        _ => None,
    });
    assert_eq!(resolved, None);

    // Relative XDG_CACHE_HOME is ignored by Moonframe, so also rejected here.
    let relative = resolve_dirs_with(|name| match name {
        "MATERIAL_ICON_THEME_DIR" => Some(pack.as_os_str().to_owned()),
        "XDG_CACHE_HOME" => Some(OsString::from("relative/cache")),
        _ => None,
    });
    assert_eq!(relative, None);
    Ok(())
}

#[test]
fn resolve_dirs_prefers_explicit_pack_dir_and_matches_moonframe_cache() -> anyhow::Result<()> {
    let tmp = tempfile::tempdir()?;
    let home = tmp.path().join("home");
    let explicit = tmp.path().join("explicit-pack");
    let default_pack = home
        .join(".config")
        .join(super::super::NAME)
        .join("material");
    let xdg_cache = tmp.path().join("xdg-cache");
    fs::create_dir_all(explicit.join("png"))?;
    fs::create_dir_all(default_pack.join("png"))?;

    let resolved = resolve_dirs_with(|name| match name {
        "HOME" => Some(home.as_os_str().to_owned()),
        "MATERIAL_ICON_THEME_DIR" => Some(explicit.as_os_str().to_owned()),
        "XDG_CACHE_HOME" => Some(xdg_cache.as_os_str().to_owned()),
        _ => None,
    });
    assert_eq!(
        resolved,
        Some((
            explicit,
            xdg_cache
                .join(super::super::NAME)
                .join("images")
                .join("material")
        ))
    );

    let fallback = resolve_dirs_with(|name| match name {
        "HOME" => Some(home.as_os_str().to_owned()),
        _ => None,
    });
    assert_eq!(
        fallback,
        Some((
            default_pack,
            home.join(".cache")
                .join(super::super::NAME)
                .join("images")
                .join("material")
        ))
    );
    Ok(())
}

#[test]
fn poll_publishes_on_change_only() -> anyhow::Result<()> {
    let tmp = tempfile::tempdir()?;
    let pack = tmp.path().join("pack");
    let cache = tmp.path().join("cache");
    fs::create_dir_all(pack.join("png"))?;
    fs::write(pack.join("png/rust.png"), b"png-rust")?;

    let mut provider = Material::with_dirs(pack.clone(), cache);
    let first = provider.poll().context("initial publish")?;
    assert_eq!(first["icons"]["rust.png"], true);

    // An unchanged tick publishes nothing.
    assert_eq!(provider.poll(), None);

    // Adding an icon triggers a fresh publish.
    fs::write(pack.join("png/go.png"), b"png-go")?;
    let second = provider.poll().context("updated publish")?;
    assert_eq!(second["icons"]["go.png"], true);
    Ok(())
}

#[test]
fn manifest_uses_native_provider_without_python() -> anyhow::Result<()> {
    let manifest_path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("moonframe/app/providers/material/provider.toml");
    let text = fs::read_to_string(&manifest_path)?;
    assert!(
        text.contains("kind") && text.contains("\"native\""),
        "material provider must be native, got:\n{text}"
    );
    assert!(
        !text.contains("python"),
        "material provider must not invoke python:\n{text}"
    );
    Ok(())
}
