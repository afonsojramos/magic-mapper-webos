use crate::{
    Result,
    ipk::{self, Files},
    sdk,
};
use serde_json::{Value, json};
use std::{
    env, fs,
    path::{Path, PathBuf},
};

const ARM: &str = "target/armv7-unknown-linux-gnueabi/release";
const ID: &str = "com.github.afonsojramos.magicmapper";
const REPO: &str = "afonsojramos/magic-mapper-webos";

// Old init scripts check for these paths before launching. Removing them
// during an upgrade can cause the old hook to delete the mapping store.
const SH: &str = r#"#!/bin/sh
# Existing startup hooks already invoke this wrapper with just "start".
if [ "$#" -eq 1 ] && [ "$1" = start ]; then
  set -- boot
fi
exec "$(dirname "$0")/mapperctl" "$@"
"#;
const PY: &str = r#"import os, sys
exe = os.path.join(os.path.dirname(__file__), "mapperctl")
os.execv(exe, [exe] + sys.argv[1:])
"#;

fn version(input: &str) -> Result<&str> {
    let v = input.strip_prefix('v').unwrap_or(input);
    if v.split('.').count() != 3
        || !v
            .split('.')
            .all(|s| s.parse::<u32>().is_ok_and(|n| n.to_string() == s))
    {
        return Err("Expected a webOS version like 1.2.3".into());
    }
    Ok(v)
}

// The app accepts only numbers, while the download URL must match the
// exact GitHub tag, including whether the publisher supplied a v prefix.
fn release(local: &str, tag: Option<&str>) -> Result<(String, String)> {
    let v = version(tag.unwrap_or(local))?;
    Ok((v.into(), tag.map_or_else(|| format!("v{v}"), String::from)))
}

fn output(path: &Path, bytes: &[u8]) -> Result<()> {
    use std::{io::Write, os::unix::fs::PermissionsExt};
    let mut tmp = tempfile::NamedTempFile::new_in("dist")?;
    tmp.write_all(bytes)?;
    tmp.as_file()
        .set_permissions(fs::Permissions::from_mode(0o644))?;
    tmp.persist(path)?;
    Ok(())
}

pub fn package() -> Result<PathBuf> {
    let mut info: Value = serde_json::from_slice(&fs::read("appinfo.json")?)?;
    for (field, expected) in [
        ("id", ID),
        ("type", "native"),
        ("main", "magic-mapper"),
        ("icon", "icon.png"),
        ("largeIcon", "largeIcon.png"),
        ("splashBackground", "splash.png"),
    ] {
        if info[field] != expected {
            return Err(format!("Unexpected appinfo.json {field}").into());
        }
    }
    let tag = env::var("RELEASE_TAG").ok();
    let (v, tag) = release(
        info["version"].as_str().ok_or("Missing app version")?,
        tag.as_deref(),
    )?;
    info["version"] = json!(v);
    let filename = format!("{ID}_{v}_arm.ipk");
    let mut data = Files::default();
    let mut add = |name: &str, bytes: Vec<u8>, exec: bool| {
        data.add(&format!("usr/palm/applications/{ID}/{name}"), bytes, exec)
    };
    add("appinfo.json", serde_json::to_vec_pretty(&info)?, false)?;
    for name in [
        "LICENSE",
        "THIRD_PARTY_NOTICES.md",
        "icon.png",
        "largeIcon.png",
        "splash.png",
    ] {
        add(name, fs::read(name)?, false)?;
    }
    for (name, src) in [
        ("LICENSE.luma", "LICENSE.luma"),
        ("sdl2.txt", "sdl2.txt"),
        ("ofl.txt", "fonts/ofl.txt"),
    ] {
        add(
            &format!("licenses/{name}"),
            fs::read(Path::new("native").join(src))?,
            false,
        )?;
    }
    let sdl = fs::read(Path::new("build/sdl-webos").join(sdk::LIB))?;
    sdk::verify_elf(&sdl, true)?;
    add(sdk::LIB, sdl, false)?;
    for (name, src) in [
        ("magic-mapper", "magic-mapper"),
        ("runtime/mapperctl", "mapperctl"),
    ] {
        let bytes = fs::read(Path::new(ARM).join(src))?;
        sdk::verify_elf(&bytes, false)?;
        add(name, bytes, true)?;
    }
    add("runtime/mapperctl.sh", SH.as_bytes().to_vec(), true)?;
    add("runtime/mapperctl.py", PY.as_bytes().to_vec(), false)?;
    data.add(
        &format!("usr/palm/packages/{ID}/packageinfo.json"),
        serde_json::to_vec_pretty(&json!({"id":ID,"version":v,"app":ID}))?,
        false,
    )?;
    let mut control = Files::default();
    control.add(
        "control",
        format!(
            "Package: {ID}
Version: {v}
Section: misc
Priority: optional
Architecture: arm
Installed-Size: {}
Maintainer: {}
Description: Magic Remote button mapper for webOS
webOS-Package-Format-Version: 2
webOS-Packager-Version: {}
",
            data.size(),
            info["vendor"].as_str().ok_or("Missing vendor")?,
            env!("CARGO_PKG_VERSION")
        )
        .into_bytes(),
        false,
    )?;
    let bytes = ipk::build(&control, &data)?;
    ipk::verify(&bytes, &control, &data)?;
    fs::create_dir_all("dist")?;
    let path = Path::new("dist").join(&filename);
    output(&path, &bytes)?;
    let hash = sdk::sha(&bytes);
    manifests(&info, &filename, &hash, &tag)?;
    println!("Verified {} (SHA-256 {hash})", path.display());
    Ok(path)
}

fn manifests(info: &Value, filename: &str, hash: &str, tag: &str) -> Result<()> {
    let repo = env::var("GITHUB_REPOSITORY").unwrap_or_else(|_| REPO.into());
    let source = env::var("SOURCE_REPOSITORY").unwrap_or_else(|_| REPO.into());
    let base = format!("https://github.com/{repo}");
    let icon = format!("{base}/releases/latest/download/largeIcon.png");
    let mut manifest = json!({
        "id":ID,"version":info["version"],"type":"native","title":info["title"],
        "appDescription":"Discover, disable, and remap LG Magic Remote buttons from the TV",
        "iconUri":icon,"sourceUrl":format!("https://github.com/{source}"),
        "rootRequired":true,"ipkUrl":filename,"ipkHash":{"sha256":hash}
    });
    output(
        &Path::new("dist").join(format!("{ID}.manifest.json")),
        &serde_json::to_vec(&manifest)?,
    )?;
    manifest["ipkUrl"] = json!(format!("{base}/releases/download/{tag}/{filename}"));
    let feed = json!({
        "paging":{"page":1,"count":1,"maxPage":1,"itemsTotal":1},
        "packages":[{"id":ID,"title":info["title"],"iconUri":icon,"manifest":manifest}]
    });
    output(
        Path::new("dist/repo.json"),
        &serde_json::to_vec_pretty(&feed)?,
    )
}

#[test]
fn accepts_only_numeric_release_versions() {
    assert_eq!(version("v1.2.3").unwrap(), "1.2.3");
    for invalid in ["", "../1.2.3", "v1.02.3", "1.2", "1.2.3-beta", "1.2.3\n"] {
        assert!(version(invalid).is_err())
    }
}

#[test]
fn release_preserves_published_tags() {
    for tag in ["v1.3.2", "1.3.2"] {
        assert_eq!(
            release("1.1.1", Some(tag)).unwrap(),
            ("1.3.2".into(), tag.into())
        );
    }
    assert_eq!(
        release("1.1.1", None).unwrap(),
        ("1.1.1".into(), "v1.1.1".into())
    );
}

#[test]
fn installed_hooks_use_boot_without_changing_other_commands() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let wrapper = dir.path().join("mapperctl.sh");
    let controller = dir.path().join("mapperctl");
    fs::write(&wrapper, SH).unwrap();
    fs::write(&controller, "#!/bin/sh\necho \"$@\"\n").unwrap();
    fs::set_permissions(&controller, fs::Permissions::from_mode(0o755)).unwrap();
    for (args, expected) in [
        (&["start"][..], "boot"),
        (&["start", "diagnostics"][..], "start diagnostics"),
        (&["stop"][..], "stop"),
    ] {
        let out = std::process::Command::new("sh")
            .arg(&wrapper)
            .args(args)
            .output()
            .unwrap();
        assert!(out.status.success());
        assert_eq!(String::from_utf8(out.stdout).unwrap().trim(), expected);
    }
}
