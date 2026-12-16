use crate::{Result, command, run};
use sha2::{Digest, Sha256};
use std::{
    env, fs,
    path::{Path, PathBuf},
    process::Command,
};

const SDK: &str = "arm-webos-linux-gnueabi_sdk-buildroot";
const SDL: &str = "build/sdl-webos";
const SDL_RELEASE: &str = "release-2.30.12-webos.5";
const ARCHIVE: &str = "SDL2-2.30.12-webos.tar.gz";
const ARCHIVE_SHA: &str = "4ad566453d113bdd9ee96878176b97d28d9fa70503a62d83d55a351545abb334";
const LIB_SHA: &str = "f564f7da624cec47168300d017f3ec822f41b5096f0ce1c96873eecd8614d446";
pub const LIB: &str = "lib/libSDL2-2.0.so.0";

pub fn sha(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

fn download(url: &str, dest: &Path, expected: Option<&str>) -> Result<()> {
    let tmp = tempfile::NamedTempFile::new_in(dest.parent().unwrap())?;
    command(
        Command::new("curl")
            .args([
                "-q",
                "--fail",
                "--location",
                "--proto",
                "=https",
                "--retry",
                "3",
                "--retry-all-errors",
                "--silent",
                "--show-error",
                "--output",
            ])
            .arg(tmp.path())
            .arg(url),
        300,
    )?;
    if let Some(expected) = expected
        && sha(&fs::read(tmp.path())?) != expected
    {
        return Err("SDL archive checksum mismatch".into());
    }
    tmp.persist(dest)?;
    Ok(())
}

fn url(os: &str, arch: &str) -> Result<String> {
    let suffix = match (os, arch) {
        ("macos", "aarch64") => "darwin-arm64",
        ("macos", "x86_64") => "darwin-x86_64",
        ("linux", "aarch64") => "linux-aarch64",
        ("linux", "x86_64") => {
            return Ok(format!(
                "https://github.com/openlgtv/buildroot-nc4/releases/download/webos-b17b4cc/{SDK}.tar.gz"
            ));
        }
        _ => return Err(format!("No pinned webOS SDK for {os}/{arch}").into()),
    };
    Ok(format!(
        "https://github.com/webosbrew/native-toolchain/releases/download/webos-d7ed7ee.6/{SDK}_{suffix}.tar.bz2"
    ))
}

fn ndk() -> PathBuf {
    env::var_os("WEBOS_NDK")
        .map(PathBuf::from)
        .unwrap_or_else(|| Path::new("build/toolchain").join(SDK))
}

fn complete(sdk: &Path) -> bool {
    [
        "bin/arm-webos-linux-gnueabi-gcc",
        "relocate-sdk.sh",
        "arm-webos-linux-gnueabi/sysroot/usr/include/stdint.h",
        "share/buildroot/sdk-location",
    ]
    .iter()
    .all(|file| {
        sdk.join(file)
            .metadata()
            .is_ok_and(|m| m.is_file() && m.len() > 0)
    })
}

pub fn setup() -> Result<()> {
    let sdk = env::current_dir()?.join(ndk());
    if sdk.to_string_lossy().contains(char::is_whitespace) {
        return Err("The webOS SDK path cannot contain whitespace".into());
    }
    let compiler = sdk.join("bin/arm-webos-linux-gnueabi-gcc");
    if env::var_os("WEBOS_NDK").is_none() {
        if !complete(&sdk) {
            let parent = sdk.parent().unwrap();
            fs::create_dir_all(parent)?;
            let url = url(env::consts::OS, env::consts::ARCH)?;
            let archive = parent.join(url.rsplit('/').next().unwrap());
            download(&url, &archive, None)?;
            // Publish only a fully extracted SDK. Relocation must run at its
            // final path because it embeds that path in the toolchain.
            let stage = tempfile::tempdir_in(parent)?;
            command(
                Command::new("tar")
                    .arg(if url.ends_with(".bz2") {
                        "-xjf"
                    } else {
                        "-xzf"
                    })
                    .arg(&archive)
                    .arg("-C")
                    .arg(stage.path()),
                120,
            )?;
            let extracted = stage.path().join(SDK);
            if !complete(&extracted) {
                return Err("Incomplete webOS SDK archive".into());
            }
            if sdk.try_exists()? {
                fs::rename(&sdk, stage.path().join("partial"))?;
            }
            fs::rename(extracted, &sdk)?;
        }
        command(Command::new("sh").arg(sdk.join("relocate-sdk.sh")), 120)?;
    }
    command(Command::new(compiler).arg("--version"), 10)?;
    prepare_sdl()?;
    println!("webOS SDK ready at {}", sdk.display());
    Ok(())
}

pub fn verify_elf(bytes: &[u8], library: bool) -> Result<()> {
    if bytes.len() < 52
        || !bytes.starts_with(b"\x7fELF\x01\x01")
        || bytes[18..20] != [40, 0]
        || bytes[37] & 4 != 0
        || !matches!(bytes[16..18], [2 | 3, 0])
    {
        return Err("Expected a 32-bit ARM little-endian soft-float ELF".into());
    }
    if library
        && (bytes[16] != 3
            || sha(bytes) != LIB_SHA
            || ![
                "SDL Wayland video driver\0",
                "APPID environment variable is not set\0",
            ]
            .iter()
            .all(|s| bytes.windows(s.len()).any(|w| w == s.as_bytes())))
    {
        return Err("Expected pinned SDL-webOS with the Wayland backend".into());
    }
    Ok(())
}

fn prepare_sdl() -> Result<()> {
    let dir = env::current_dir()?.join(SDL);
    fs::create_dir_all(dir.join("pkgconfig"))?;
    let archive = dir.join(ARCHIVE);
    if !archive.try_exists()? {
        download(
            &format!(
                "https://github.com/webosbrew/SDL-webOS/releases/download/{SDL_RELEASE}/{ARCHIVE}"
            ),
            &archive,
            Some(ARCHIVE_SHA),
        )?;
    }
    if sha(&fs::read(&archive)?) != ARCHIVE_SHA {
        return Err("SDL archive checksum mismatch".into());
    }
    let lib = dir.join(LIB);
    if !dir.join("lib/libSDL2.so").is_file()
        || !dir.join("include/SDL2/SDL.h").is_file()
        || !fs::read(&lib).is_ok_and(|bytes| sha(&bytes) == LIB_SHA)
    {
        command(
            Command::new("tar")
                .arg("-xzf")
                .arg(&archive)
                .arg("-C")
                .arg(&dir),
            60,
        )?;
    }
    verify_elf(&fs::read(lib)?, true)?;
    // Upstream's pkg-config file hardcodes /usr/local and an rpath.
    fs::write(
        dir.join("pkgconfig/sdl2.pc"),
        format!(
            "prefix={}
libdir=${{prefix}}/lib
includedir=${{prefix}}/include/SDL2
Name: sdl2
Description: SDL-webOS with the Wayland/webOS backend and standard SDL ABI
Version: 2.30.12
Libs: -L${{libdir}} -lSDL2
Cflags: -I${{includedir}} -D_REENTRANT
",
            dir.display()
        ),
    )?;
    Ok(())
}

pub fn build() -> Result<()> {
    prepare_sdl()?;
    run(Command::new("sh").arg("scripts/build-native.sh").env(
        "WEBOS_NDK",
        ndk()
            .canonicalize()
            .map_err(|_| "Run mbx xtask sdk or set WEBOS_NDK first")?,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn host_archives() {
        for os in ["linux", "macos"] {
            for arch in ["x86_64", "aarch64"] {
                assert!(
                    url(os, arch)
                        .unwrap()
                        .ends_with(if (os, arch) == ("linux", "x86_64") {
                            ".gz"
                        } else {
                            ".bz2"
                        })
                );
            }
        }
        assert!(url("windows", "x86_64").is_err());
    }
    #[test]
    fn rejects_wrong_abi_and_stub() {
        let mut elf = [0; 52];
        elf[..6].copy_from_slice(b"\x7fELF\x01\x01");
        elf[16] = 3;
        elf[18] = 40;
        verify_elf(&elf, false).unwrap();
        assert!(verify_elf(&elf, true).is_err());
        elf[37] = 4;
        assert!(verify_elf(&elf, false).is_err());
    }
}

#[test]
fn compiler_alone_does_not_make_an_sdk_complete() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    for file in [
        "bin/arm-webos-linux-gnueabi-gcc",
        "relocate-sdk.sh",
        "arm-webos-linux-gnueabi/sysroot/usr/include/stdint.h",
        "share/buildroot/sdk-location",
    ] {
        assert!(!complete(root));
        let path = root.join(file);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, b"fixture").unwrap();
    }
    assert!(complete(root));
}
