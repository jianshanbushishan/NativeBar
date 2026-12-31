"""Windows process-loss soak for the M6 file transaction, without running Setup.

python -X utf8 scripts/soak-install.py --rounds 10
Only an instrumented test binary is started. It uses sandbox files, isolated
mutex names and a file-backed Desktop. No shell, task or registry callbacks.
"""
import argparse
from pathlib import Path
import os
import shutil
import subprocess
import tempfile
import time
import uuid

ROOT = Path(__file__).resolve().parents[1]
OUT = ROOT / "target/soak-install"
NAMES = ("NativeBar.exe", "NativeBarHost.exe")
PENDING = "NativeBar-NativeBar.recovery"

# Instrument copies only. A child parks at a selected boundary. The parent can
# then test contention and terminate that exact process without unwinding.
HIT = r"""
pub fn hit(label: &str) {
    if std::env::var("CUT").as_deref() == Ok(label) {
        std::fs::write("parked", label).unwrap();
        std::thread::sleep(std::time::Duration::from_secs(30));
        panic!("parent failed to terminate worker");
    }
}
"""

PROFILE = r"""
impl InstallProfile {
    pub fn fixture(record: Option<&[u8]>) -> Result<Self, String> {
        let store = SettingsStore { shared: "shared".into(), user: "user".into(), impersonate: false, keys: None };
        if let Some(data) = record { return Self::recover_in(store, data); }
        let changes = vec![
            Setting { area: Area::Shared, name: "style.txt", value: Some(b"changed".to_vec()) },
            Setting { area: Area::User, name: KEYS, value: Some(vec![0, 255]) },
            Setting { area: Area::User, name: "NativeBar-todos.txt", value: None },
        ];
        Self::prepare_in(shortcuts::lock_save()?, store, changes)
    }
}
"""

WORKER = r"""
mod put;
mod owned;
use std::{fs, path::{Path, PathBuf}};
use put::{Desktop, Intent, Journal};
use nativebar_common::{hit, install::Operation, profile::InstallProfile};
const NAMES: [&str; 2] = ["NativeBar.exe", "NativeBarHost.exe"];
type Outcome = Result<(), String>;

struct Fixture(Option<InstallProfile>);
impl Desktop for Fixture {
    fn intent(&self, installed: bool) -> Intent {
        if installed { Intent::Update } else if self.0.is_some() { Intent::Promote } else { Intent::Install }
    }
    fn journal_root(&self, _: &Path) -> PathBuf { PathBuf::from(".") }
    fn record(&self) -> Result<Vec<u8>, String> { self.0.as_ref().map_or(Ok(vec![]), InstallProfile::record) }
    fn apply_settings(&mut self) -> Outcome { self.0.as_mut().map_or(Ok(()), InstallProfile::apply) }
    fn undo_settings(&mut self) -> Outcome { self.0.as_ref().map_or(Ok(()), InstallProfile::undo) }
    fn stop(&mut self) -> Outcome { fs::write("desktop", "stopped").unwrap(); hit("stop"); Ok(()) }
    fn register(&mut self) -> Outcome { fs::write("tasks", "new").unwrap(); hit("register"); Ok(()) }
    fn start_and_verify(&mut self) -> Outcome { fs::write("desktop", "new").unwrap(); hit("verify"); Ok(()) }
    fn undo_registration(&mut self) -> Outcome { fs::write("tasks", "old").unwrap(); hit("unregister"); Ok(()) }
    fn restore_desktop(&mut self) -> Outcome { hit("restore"); Ok(()) }
    fn resume(&mut self) -> Outcome { fs::write("desktop", "old").unwrap(); hit("resume"); Ok(()) }
    fn cleanup_warning(&self, e: String) { panic!("{e}"); }
}

fn main() -> Outcome {
    let root = Path::new(".");
    let live = Path::new("live");
    assert_eq!(std::env::current_dir().unwrap(), PathBuf::from(std::env::var_os("FIXTURE").unwrap()));
    assert!(Path::new("sandbox").is_file());
    let mode = std::env::args().nth(1).unwrap();
    if mode == "contend" { assert!(Operation::acquire().is_err()); return Ok(()); }
    if mode == "pending" { assert!(nativebar_common::install::recovery_pending()); return Ok(()); }
    let _guard = Operation::acquire()?;
    let remove = |j: Journal| j.finish_removal(live, root, || {
        fs::write("desktop", "removed").unwrap();
        hit("remove-desktop");
        fs::write("tasks", "removed").unwrap();
        hit("remove-tasks");
        Ok(())
    }, || owned::remove(live, &NAMES.map(|name| live.join(name))));
    match mode.as_str() {
        "recover" => {
            if let Some(j) = Journal::load(root)? {
                if j.committed { j.cleanup(live, root)?; }
                else if j.intent == Intent::Remove { remove(j)?; }
                else {
                    let profile = if j.desktop.is_empty() { None } else { Some(InstallProfile::fixture(Some(&j.desktop))?) };
                    j.rollback(live, &mut Fixture(profile), true)?;
                }
            }
            Journal::discard_unpublished(root)?;
        }
        "remove" => {
            let j = Journal { intent: Intent::Remove, original: put::snapshot(live)?, payload: [None; 2],
                              desktop: vec![], committed: false };
            j.publish(root)?;
            remove(j)?;
        }
        "install" | "update" | "profile" => {
            let stage = owned::create_stage(root)?;
            for name in NAMES {
                fs::write(stage.join(name), format!("new-{name}")).unwrap();
                hit("extract");
            }
            let profile = if mode == "profile" { Some(InstallProfile::fixture(None)?) } else { None };
            put::install_pair(&stage, live, &mut Fixture(profile))?;
        }
        _ => panic!("unknown mode"),
    }
    hit("cleared");
    owned::discard_stage(root)?;
    assert!(!nativebar_common::install::recovery_pending());
    Ok(())
}
"""


def inject(path, anchor, patch):
    source = path.read_text(encoding="utf8")
    if source.count(anchor) != 1:
        raise ValueError(f"{path} expected one occurrence of {anchor!r}")
    path.write_text(source.replace(anchor, patch), encoding="utf8")


def append(path, source):
    with path.open("a", encoding="utf8") as f:
        f.write(source)


def build(folder):
    src = folder / "src"
    shutil.copytree(ROOT / "common/src", src)
    shutil.copyfile(ROOT / "Cargo.lock", folder / "Cargo.lock")
    manifest = (ROOT / "common/Cargo.toml").read_text(encoding="utf8").split("[lints]")[0]
    (folder / "Cargo.toml").write_text(manifest + '\n[workspace]\n[[bin]]\nname = "soak"\npath = "src/main.rs"\n',
                                         encoding="utf8")
    (src / "main.rs").write_text(WORKER, encoding="utf8")
    for name in ("put.rs", "put/journal.rs", "owned.rs"):
        (src / name).parent.mkdir(exist_ok=True)
        shutil.copyfile(ROOT / "src/install" / name, src / name)
    tag = uuid.uuid4().hex
    inject(src / "install/operation.rs", r"Global\NativeBar.Operation.v1", rf"Local\NB-install-{tag}")
    inject(src / "install/operation.rs", "crate::launch::program_files_dir()", '"."')
    inject(src / "shortcuts/store.rs", "NativeBar-ShortcutsSave", f"WR-save-{tag}")
    append(src / "lib.rs", HIT)
    profile = src / "profile/workspace/install.rs"
    append(profile, PROFILE)
    for path, anchor, label in [
        (profile, "self.put(&change.after).map_err(|e| format!(\"{}: {e}\", s.name))?;", '"apply-setting"'),
        (profile, "if let Err(e) = self.put(s) { errors.push(format!(\"{}: {e}\", s.name)); }", '"undo-setting"'),
        (src / "put.rs", "put(&live, &backup(&root, i))?;", '&format!("backup{i}")'),
        (src / "put.rs", "put(&stage.join(name), &live)?;", '&format!("replace{i}")'),
        (src / "put.rs", "record(undo);", '&format!("undo{i}")'),
        (src / "put.rs", "journal.publish(&root)?;", '"published"'),
        (src / "put.rs", "fs::remove_file(&path).map_err(|e| format!(\"{}: {e}\", path.display()))?;", '&format!("prune{i}")'),
        (src / "put/journal.rs", "drop(f);", '"preparing"'),
        (src / "put/journal.rs", "self.committed = true;", '"committed"'),
        (src / "owned.rs", "remove_file(file)?;", '&format!("delete-{}", file.file_name().unwrap().to_string_lossy())'),
        (src / "owned.rs", "remove_file(&marker)?;", '"marker"'),
    ]:
        hook = "crate" if path == profile else "nativebar_common"
        inject(path, anchor, f"{anchor} {hook}::hit({label});")
    target = folder / "target"
    subprocess.run(["cargo", "build", "--offline", "--bin", "soak", "--target-dir", target],
                   check=True, cwd=folder)
    return target / "debug/soak.exe"


def cases():
    for mode in ("install", "update", "profile"):
        for cut in ("extract", "preparing", "published", "stop", "replace0", "replace1", "register",
                    "verify", "committed", "cleared", "marker"):
            yield mode, cut, ""
        for retry in ("restore", "unregister", "undo1", "undo0", "resume", "marker"):
            yield mode, "verify", retry
    for cut in ("backup0", "backup1", "prune0", "prune1"):
        yield "update", cut, ""
    yield "update", "committed", "prune0"
    yield "profile", "apply-setting", ""
    yield "profile", "verify", "undo-setting"
    for cut in ("preparing", "remove-desktop", "remove-tasks", "delete-NativeBar.exe", "delete-NativeBarHost.exe", "cleared"):
        yield "remove", cut, ""
    yield "remove", "remove-tasks", "delete-NativeBar.exe"
    yield "remove", "delete-NativeBar.exe", "delete-NativeBarHost.exe"


def files(base):
    return {p.relative_to(base).as_posix(): p.read_bytes() for p in base.rglob("*") if p.is_file()}


def run(exe, base, mode, cut, retry):
    env = dict(os.environ, FIXTURE=str(base), TMP=str(base), TEMP=str(base), APPDATA=str(base),
               LOCALAPPDATA=str(base), NATIVEBAR_TEST_ROOT=str(base))
    for folder in ("live", "shared", "user"):
        (base / folder).mkdir()
    seed = {"sandbox": b"", "desktop": b"old", "tasks": b"old", "live/notes": b"keep",
            "shared/style.txt": b"", "user/NativeBar-todos.txt": b"original"}
    if mode in ("update", "remove"):
        seed.update({f"live/{name}": f"old-{name}".encode() for name in NAMES})
    for name, data in seed.items():
        (base / name).write_bytes(data)

    def worker(op, checkpoint="", conflict=False):
        with subprocess.Popen([exe, op], env=dict(env, CUT=checkpoint), cwd=base, stderr=subprocess.PIPE) as proc:
            try:
                if checkpoint:
                    marker = base / "parked"
                    deadline = time.monotonic() + 15
                    while not marker.exists() and proc.poll() is None and time.monotonic() < deadline:
                        time.sleep(0.002)
                    if not marker.exists():
                        if proc.poll() is None:
                            proc.kill()
                        raise RuntimeError(f"missed {op}/{checkpoint}: {proc.communicate()[1]!r}")
                    worker("contend")
                    proc.kill()
                    proc.wait(timeout=10)
                    if proc.returncode == 0 or marker.read_text() != checkpoint:
                        raise RuntimeError(f"wrong exit {op}/{checkpoint}")
                    marker.unlink()
                else:
                    err = proc.communicate(timeout=15)[1]
                    if proc.returncode != int(conflict):
                        raise RuntimeError(f"{op} rc={proc.returncode} conflict={conflict} {err!r}")
            finally:
                if proc.poll() is None:
                    proc.kill()

    worker(mode, cut)
    if mode != "remove" or cut != "cleared":
        worker("pending")
    if retry:
        worker("recover", retry)
    if cut == "verify" and not retry:
        # Restore the exact bytes after a rejected record. A legitimate retry
        # must work without manually deleting any journal or original backup.
        damaged = base / (PENDING if mode == "install" else
                          "user/NativeBar/shortcuts.txt" if mode == "profile" else "NativeBar-NativeBarHost.previous")
        data = damaged.read_bytes()
        if mode == "update":
            damaged.rename(base / "saved")
        damaged.write_bytes(b"independent")
        worker("recover", conflict=True)
        if damaged.read_bytes() != b"independent" or not (base / PENDING).exists():
            raise RuntimeError("conflict overwritten or recovery record lost")
        if mode == "update":
            damaged.unlink()
            (base / "saved").rename(damaged)
        else:
            damaged.write_bytes(data)
    worker("recover")
    if mode == "remove" and cut != "preparing":
        seed.update(tasks=b"removed", desktop=b"removed")
        for name in NAMES:
            del seed[f"live/{name}"]
    elif mode != "remove" and cut in ("committed", "prune0", "prune1", "cleared", "marker"):
        seed.update(tasks=b"new", desktop=b"new")
        seed.update({f"live/{name}": f"new-{name}".encode() for name in NAMES})
        if mode == "profile":
            seed.update({"shared/style.txt": b"changed", "user/NativeBar/shortcuts.txt": bytes([0, 255])})
            del seed["user/NativeBar-todos.txt"]
    for attempt in range(2):
        if attempt:
            worker("recover")
        result = files(base)
        if result != seed or (base / "NativeBar-NativeBar.staging").exists():
            raise RuntimeError(f"recovery {attempt + 1} expected {seed!r}, found {result!r}")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--rounds", type=int, default=5)
    args = parser.parse_args()
    if args.rounds < 1 or os.name != "nt":
        parser.error("requires Windows and at least one round")
    OUT.mkdir(parents=True, exist_ok=True)
    log = OUT / f"soak-{time.time_ns()}.log"
    print(log, flush=True)
    total = kills = 0
    with tempfile.TemporaryDirectory(dir=OUT, prefix="run-") as folder, log.open("w", encoding="utf8") as f:
        exe = build(Path(folder))
        start = time.monotonic()
        for i in range(1, args.rounds + 1):
            for mode, cut, retry in cases():
                print(f"round={i} mode={mode} cut={cut} retry={retry or '-'}", end=" ", file=f, flush=True)
                with tempfile.TemporaryDirectory(dir=folder, prefix="测试-") as fixture:
                    run(exe, Path(fixture), mode, cut, retry)
                print("ok", file=f, flush=True)
                total += 1
                kills += 1 + bool(retry)
            line = (f"rounds={i} cases={total} kills={kills} busy_checks={kills} "
                    f"recovery_rechecks={total} conflicts={i*3} elapsed_s={time.monotonic()-start:.2f}")
            print(line, file=f, flush=True)
            print(line, flush=True)


if __name__ == "__main__":
    main()
