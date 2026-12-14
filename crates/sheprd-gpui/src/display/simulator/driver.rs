//! Local, already-running virtual devices only. Always name a single target.
//! No desktop event injection, foreground activation or clipboard access.
use crate::display::discovery::run_with_input;
use base64::Engine as _;
use image::{ImageReader, codecs::jpeg::JpegEncoder};
use serde_json::Value;
use sha2::{Digest, Sha256};
use sheprd_remote_control::control::{device_live::Action, machines::MAX_FRAME_JPEG_BYTES};
use std::{
    fs::File,
    io::{Cursor, Read},
    path::PathBuf,
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};
use uuid::Uuid;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Target {
    Ios(Uuid),
    Android(u16),
}

impl Target {
    pub(super) fn parse(arg: &str) -> Option<Self> {
        if let Some(id) = arg.strip_prefix("ios:") {
            return Uuid::parse_str(id).ok().map(Self::Ios);
        }
        let port = arg.strip_prefix("android:emulator-")?.parse().ok()?;
        (5554..=5682).contains(&port).then_some(Self::Android(port))
    }
    fn serial(&self) -> String {
        match self {
            Self::Ios(id) => id.to_string().to_uppercase(),
            Self::Android(port) => format!("emulator-{port}"),
        }
    }
}

struct BootLock(File);

impl Drop for BootLock {
    fn drop(&mut self) {
        // A concurrent fork can keep the descriptor open until exec.
        // Release the lock immediately, including on a boot ID mismatch.
        let _ = self.0.unlock();
    }
}

// An operator provisions one lock file per isolated virtual device. Arbitrary
// local targets (including ordinary agents with shell access) are view-only.
fn exclusive(target: &Target, boot: &str) -> Option<BootLock> {
    let root = PathBuf::from(std::env::var_os("SHEPRD_ISOLATED_DEVICE_LOCKS")?);
    if !root.is_absolute() {
        return None;
    }
    lock_boot(&root.join(target.serial()), boot)
}

fn lock_boot(path: &std::path::Path, boot: &str) -> Option<BootLock> {
    if !path.symlink_metadata().ok()?.is_file() {
        return None;
    }
    let lock = File::options().read(true).write(true).open(path).ok()?;
    if !lock.metadata().ok()?.is_file() {
        return None;
    }
    lock.try_lock().ok()?;
    let lock = BootLock(lock);
    let mut provisioned = String::new();
    (&lock.0).take(256).read_to_string(&mut provisioned).ok()?;
    (provisioned.trim() == boot).then_some(lock)
}

pub(super) struct Driver {
    pub target: Target,
    pub label: String,
    boot: String,
    lock: Option<BootLock>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct View {
    hash: [u8; 32],
    width: u32,
    height: u32,
}

#[cfg(test)]
impl View {
    pub(super) fn synthetic() -> Self {
        Self {
            width: 20,
            height: 40,
            hash: [0; 32],
        }
    }
}

fn run(program: &str, args: &[&str], input: &[u8], limit: u64, until: Instant) -> Option<Vec<u8>> {
    let time = until.checked_duration_since(Instant::now())?;
    if time < Duration::from_millis(25) {
        return None;
    }
    let mut cmd = sheprd_client::new_command(program);
    cmd.args(args);
    run_with_input(cmd, input, limit, time).ok()
}

fn query(program: &str, args: &[&str], until: Instant) -> Option<String> {
    String::from_utf8(run(program, args, &[], 1024 * 1024, until)?)
        .ok()
        .map(|s| s.trim().to_owned())
}

fn ios_device(data: &[u8], id: &str) -> Option<(String, String)> {
    let list: Value = serde_json::from_slice(data).ok()?;
    let item = list["devices"]
        .as_object()?
        .iter()
        .filter(|(key, _)| key.contains(".iOS-"))
        .flat_map(|(_, arr)| arr.as_array().into_iter().flatten())
        .find(|d| d["udid"] == id && d["state"] == "Booted")?;
    let boot = item["lastBootedAt"].as_str()?.to_owned();
    (!boot.is_empty()).then_some((boot, item["name"].as_str()?.to_owned()))
}

fn identify(target: &Target, until: Instant) -> Option<(String, String)> {
    let id = target.serial();
    match target {
        Target::Ios(_) if cfg!(target_os = "macos") => {
            let bytes = run(
                "/usr/bin/xcrun",
                &["simctl", "list", "devices", "booted", "--json"],
                &[],
                4 << 20,
                until,
            )?;
            ios_device(&bytes, &id)
        }
        Target::Ios(_) => None,
        Target::Android(_) => {
            let get =
                |property: &str| query("adb", &["-s", &id, "shell", "getprop", property], until);
            if get("ro.kernel.qemu")? != "1" && get("ro.boot.qemu")? != "1" {
                return None;
            }
            let boot = query(
                "adb",
                &["-s", &id, "shell", "cat", "/proc/sys/kernel/random/boot_id"],
                until,
            )?;
            Uuid::parse_str(&boot).ok()?;
            Some((boot, get("ro.product.model")?))
        }
    }
}

// Some simctl releases interpret "-" as a literal filename. Keep the PNG
// inside an owner-only scratch directory and unlink it before decoding.
fn ios_snapshot(id: &str, until: Instant) -> Option<Vec<u8>> {
    let mut builder = tempfile::Builder::new();
    builder.prefix("sheprd-frame-");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        builder.permissions(std::fs::Permissions::from_mode(0o700));
    }
    let dir = builder.tempdir().ok()?;
    let path = dir.path().join("frame.png");
    run(
        "/usr/bin/xcrun",
        &[
            "simctl",
            "io",
            id,
            "screenshot",
            "--type=png",
            path.to_str()?,
        ],
        &[],
        64 << 10,
        until,
    )?;
    let file = File::open(path).ok()?;
    let mut bytes = Vec::new();
    file.take((16 << 20) + 1).read_to_end(&mut bytes).ok()?;
    (bytes.len() <= 16 << 20).then_some(bytes)
}

fn points(displays: &str) -> Option<(u32, u32)> {
    let active = displays
        .lines()
        .find(|s| s.trim_start().starts_with("Active "))?;
    let (w, h) = active.split_whitespace().find_map(|s| s.split_once('×'))?;
    let size = (w.parse().ok()?, h.parse().ok()?);
    (size.0 > 0 && size.1 > 0 && size.0 <= 4096 && size.1 <= 4096).then_some(size)
}

impl Driver {
    pub(super) fn attach(target: Target) -> Option<Self> {
        let until = Instant::now() + Duration::from_secs(4);
        let (boot, label) = identify(&target, until)?;
        let lock = exclusive(&target, &boot).filter(|_| match target {
            Target::Ios(_) => query("axe", &["displays", "--udid", &target.serial()], until)
                .and_then(|v| points(&v))
                .is_some(),
            Target::Android(_) => true,
        });
        Some(Self {
            target,
            boot,
            label,
            lock,
        })
    }

    pub(super) fn managed(&self) -> bool {
        self.lock.is_some()
    }

    fn same_boot(&self, until: Instant) -> bool {
        identify(&self.target, until).is_some_and(|(boot, _)| boot == self.boot)
    }

    fn snapshot(&self, until: Instant) -> Option<(View, image::DynamicImage)> {
        let id = self.target.serial();
        let bytes = match self.target {
            Target::Ios(_) => ios_snapshot(&id, until)?,
            Target::Android(_) => run(
                "adb",
                &["-s", &id, "exec-out", "screencap", "-p"],
                &[],
                16 << 20,
                until,
            )?,
        };
        if !self.same_boot(until) {
            return None;
        }
        Self::decode(bytes)
    }

    fn decode(bytes: Vec<u8>) -> Option<(View, image::DynamicImage)> {
        let mut reader = ImageReader::with_format(Cursor::new(bytes), image::ImageFormat::Png);
        let mut limits = image::Limits::default();
        limits.max_image_width = Some(4096);
        limits.max_image_height = Some(4096);
        limits.max_alloc = Some(96 << 20);
        reader.limits(limits);
        let image = reader.decode().ok()?;
        let (width, height) = (image.width(), image.height());
        if width * height > 4096 * 2560 {
            return None;
        }
        let hash = Sha256::digest(image.as_bytes()).into();
        Some((
            View {
                hash,
                width,
                height,
            },
            image,
        ))
    }

    pub(super) fn frame(&self, previous: Option<View>) -> Option<(View, Option<String>, Instant)> {
        let (view, img) = self.snapshot(Instant::now() + Duration::from_secs(4))?;
        let captured = Instant::now();
        if previous == Some(view) {
            return Some((view, None, captured));
        }
        let small = img.thumbnail(1200, 1200);
        let mut bytes = Vec::new();
        JpegEncoder::new_with_quality(&mut bytes, 78)
            .encode_image(&small.to_rgb8())
            .ok()?;
        if bytes.len() > MAX_FRAME_JPEG_BYTES {
            return None;
        }
        Some((
            view,
            Some(base64::engine::general_purpose::STANDARD.encode(bytes)),
            captured,
        ))
    }

    pub(super) fn drive(
        &self,
        action: &Action,
        expected: Option<View>,
        allowed: &AtomicBool,
        until: Instant,
    ) -> Option<bool> {
        if !self.managed() || !action.input() || !action.valid() {
            return None;
        }
        let id = self.target.serial();
        let ios = matches!(self.target, Target::Ios(_));
        let Some((view, _)) = self.snapshot(until) else {
            // Nothing was dispatched. Ask for a fresh frame rather than
            // revoking an approved visit on a slow verification capture.
            return Some(false);
        };
        if expected.is_some_and(|v| v != view) {
            return Some(false);
        }
        let size = if ios {
            let size = points(&query("axe", &["displays", "--udid", &id], until)?)?;
            if (view.width * size.1).abs_diff(view.height * size.0)
                > view.width.max(view.height) * 2
            {
                return Some(false);
            }
            size
        } else {
            (view.width, view.height)
        };
        let mut rotation = 0;
        if !ios && matches!(action, Action::Rotate {}) {
            let info = query("adb", &["-s", &id, "shell", "dumpsys", "input"], until)?;
            let current = info
                .lines()
                .find_map(|l| l.trim().strip_prefix("SurfaceOrientation: "))?
                .parse::<u8>()
                .ok()?;
            rotation = (current % 4 + 1) % 4;
        }
        let (args, stdin) = input_args(action, ios, size, rotation)?;
        let mut argv: Vec<_> = args.iter().map(String::as_str).collect();
        if ios {
            argv.extend(["--udid", &id])
        } else {
            argv.splice(0..0, ["-s", &id, "shell"]);
        }
        if Instant::now() >= until || !allowed.load(Ordering::Acquire) {
            return Some(false);
        }
        run(
            if ios { "axe" } else { "adb" },
            &argv,
            &stdin,
            64 << 10,
            // Leave time for the reply within the six-second phone RPC.
            (Instant::now() + Duration::from_secs(2)).min(until + Duration::from_millis(1500)),
        )?;
        Some(true)
    }
}

fn input_args(
    action: &Action,
    ios: bool,
    (w, h): (u32, u32),
    rotation: u8,
) -> Option<(Vec<String>, Vec<u8>)> {
    let coord = |v: u16, n: u32| (u32::from(v) * (n - 1) / 9999).to_string();
    let mut stdin = vec![];
    let args = match action {
        Action::Tap { x, y } if ios => vec![
            "tap".into(),
            "-x".into(),
            coord(*x, w),
            "-y".into(),
            coord(*y, h),
        ],
        Action::Tap { x, y } => vec!["input".into(), "tap".into(), coord(*x, w), coord(*y, h)],
        Action::Swipe { x, y, end_x, end_y } if ios => vec![
            "swipe".into(),
            "--start-x".into(),
            coord(*x, w),
            "--start-y".into(),
            coord(*y, h),
            "--end-x".into(),
            coord(*end_x, w),
            "--end-y".into(),
            coord(*end_y, h),
        ],
        Action::Swipe { x, y, end_x, end_y } => vec![
            "input".into(),
            "swipe".into(),
            coord(*x, w),
            coord(*y, h),
            coord(*end_x, w),
            coord(*end_y, h),
            "300".into(),
        ],
        Action::Rotate {} if ios => vec!["rotate".into(), "left".into()],
        Action::Rotate {} => vec![
            "wm".into(),
            "user-rotation".into(),
            "lock".into(),
            rotation.to_string(),
        ],
        Action::Insert { text } if ios => {
            stdin.extend(text.as_bytes());
            vec!["type".into(), "--stdin".into()]
        }
        Action::Insert { text }
            if text
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b" ._-@".contains(&b)) =>
        {
            // adb shell reparses its argument string. Never interpolate free text there.
            stdin = format!("input text {}\n", text.replace(' ', "%s")).into_bytes();
            vec!["sh".into()]
        }
        _ => return None,
    };
    Some((args, stdin))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn synthetic_frames_detect_pixel_changes_rotation_and_bad_data() -> image::ImageResult<()> {
        fn fixture(w: u32, h: u32, ink: u8) -> image::ImageResult<Option<View>> {
            let mut bytes = Cursor::new(Vec::new());
            let pixels = image::RgbImage::from_pixel(w, h, image::Rgb([ink, 0, 0]));
            pixels.write_to(&mut bytes, image::ImageFormat::Png)?;
            Ok(Driver::decode(bytes.into_inner()).map(|(v, _)| v))
        }
        let first = fixture(12, 30, 1)?;
        assert!(first.is_some());
        assert!(first == fixture(12, 30, 1)?);
        assert!(first != fixture(12, 30, 2)?);
        assert!(first != fixture(30, 12, 1)?);
        assert!(fixture(4097, 1, 0)?.is_none());
        assert!(Driver::decode(vec![0; 12]).is_none());
        Ok(())
    }

    #[test]
    fn lock_is_exclusive_and_bound_to_this_boot() -> std::io::Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("emulator-5554");
        assert!(lock_boot(&path, "first").is_none());
        std::fs::write(&path, "first\n")?;
        assert!(lock_boot(&path, "second").is_none());
        let held = lock_boot(&path, "first")
            .ok_or_else(|| std::io::Error::other("could not lock the matching boot"))?;
        let inherited = held.0.try_clone()?;
        assert!(lock_boot(&path, "first").is_none());
        drop(held);
        assert!(lock_boot(&path, "first").is_some());
        drop(inherited);
        Ok(())
    }

    #[test]
    fn only_running_virtual_devices_and_bounded_udids() {
        assert_eq!(
            Target::parse("android:emulator-5554"),
            Some(Target::Android(5554))
        );
        for value in [
            "android:R3C",
            "android:emulator-5554;echo",
            "ios:booted",
            "host",
            "ios:--help",
        ] {
            assert_eq!(Target::parse(value), None)
        }
        let list=br#"{"devices":{"com.apple.CoreSimulator.SimRuntime.iOS-27-0":[{"udid":"A","name":"Phone","state":"Booted","lastBootedAt":"time"},{"udid":"B","state":"Shutdown"}]}}"#;
        assert_eq!(ios_device(list, "A"), Some(("time".into(), "Phone".into())));
        assert_eq!(ios_device(list, "B"), None);
        assert_eq!(
            points("Active  main   440×956 pt @3x  portrait"),
            Some((440, 956))
        );
    }
    #[test]
    fn gestures_map_to_points_or_pixels_and_text_stays_out_of_arguments() {
        let op = Action::Swipe {
            x: 0,
            y: 9999,
            end_x: 9999,
            end_y: 0,
        };
        assert_eq!(
            input_args(&op, false, (1080, 1920), 0).map(|p| p.0.join(" ")),
            Some("input swipe 0 1919 1079 0 300".into())
        );
        assert_eq!(
            input_args(&op, true, (440, 956), 0).map(|p| p.0.join(" ")),
            Some("swipe --start-x 0 --start-y 955 --end-x 439 --end-y 0".into())
        );
        assert!(
            input_args(
                &Action::Insert {
                    text: "unsafe; echo".into()
                },
                false,
                (10, 10),
                0
            )
            .is_none()
        );
        for ios in [true, false] {
            assert!(
                input_args(
                    &Action::Insert {
                        text: "Cedar".into()
                    },
                    ios,
                    (10, 10),
                    0
                )
                .is_some_and(|(args, data)| !args.join(" ").contains("Cedar")
                    && data.windows(5).any(|s| s == b"Cedar"))
            );
        }
    }
}
