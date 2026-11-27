"""Opt-in, local-only WeChat preparation helper. Stdout contains metadata only."""
import ctypes
import hashlib
import hmac
from functools import lru_cache
import json
import os
from pathlib import Path
import queue
import re
import signal
import struct
import subprocess
import sys
import tempfile
import threading
import time

BINARY = "/Applications/WeChat.app/Contents/MacOS/WeChat"
HEADER = bytes.fromhex("070856320807")
STOP = False


class CleanupError(Exception):
    pass

# Observe only this launched app's database KDF. Never log passwords or keys.
HOOK = r"""
let target = null;
try { target = Module.getGlobalExportByName('CCKeyDerivationPBKDF'); } catch (_) {}
if (!target) target = Process.getModuleByName('libcommonCrypto.dylib')
  .findExportByName('CCKeyDerivationPBKDF');
if (!target) throw new Error('unsupported');
Interceptor.attach(target, {
  onEnter(a) {
    const length = a[2].toUInt32(), saltLength = a[4].toUInt32();
    const prf = a[5].toInt32(), outputLength = a[8].toUInt32();
    if (a[0].toInt32() !== 2 || prf < 1 || prf > 5 ||
        a[6].toUInt32() < 1000 || !length || length > 64 ||
        !outputLength || outputLength > 64 || !saltLength || saltLength > 64) return;
    // Snapshot the input while the native call owns its buffers. Only locally
    // verified 32-byte candidates can be persisted by the host.
    send({kind:'db', salt:Array.from(new Uint8Array(a[3].readByteArray(saltLength))),
      key:Array.from(new Uint8Array(a[1].readByteArray(length)))});
  }
});
send({kind:'ready'});
"""


def emit(stage, verified=0, total=0, image=False, **metrics):
    print(json.dumps(dict(stage=stage, verified=verified, total=total, image=image, **metrics)), flush=True)


def atomic_json(path, value):
    path.parent.mkdir(mode=0o700, parents=True, exist_ok=True)
    if path.parent.is_symlink() or path.is_symlink():
        raise ValueError("unsafe_path")
    fd, temp = tempfile.mkstemp(prefix=".capture-", dir=path.parent)
    try:
        os.fchmod(fd, 0o600)
        with os.fdopen(fd, "w") as file:
            json.dump(value, file)
            file.flush()
            os.fsync(file.fileno())
        os.replace(temp, path)
    finally:
        if os.path.exists(temp):
            os.unlink(temp)


def regular_files(root, suffix, budget=25000):
    pending = [root]
    while pending and budget > 0:
        directory = pending.pop()
        try:
            entries = os.scandir(directory)
        except OSError:
            continue
        with entries:
            for entry in entries:
                budget -= 1
                if budget < 0:
                    return
                if entry.is_dir(follow_symlinks=False):
                    pending.append(Path(entry.path))
                elif entry.is_file(follow_symlinks=False) and entry.name.endswith(suffix):
                    yield Path(entry.path)


def decrypt_aes(data, key, iv=None, options=0):
    cc = ctypes.CDLL("/usr/lib/system/libcommonCrypto.dylib")
    cc.CCCrypt.argtypes = [ctypes.c_uint, ctypes.c_uint, ctypes.c_uint,
        ctypes.c_void_p, ctypes.c_size_t, ctypes.c_void_p, ctypes.c_void_p,
        ctypes.c_size_t, ctypes.c_void_p, ctypes.c_size_t, ctypes.POINTER(ctypes.c_size_t)]
    cc.CCCrypt.restype = ctypes.c_int
    out = ctypes.create_string_buffer(len(data) + 16)
    written = ctypes.c_size_t()
    if cc.CCCrypt(1, 0, options, key, len(key), iv, data, len(data),
                  out, len(out), ctypes.byref(written)) != 0:
        return None
    return out.raw[:written.value]


def valid_sqlite_structure(page, enc_key):
    # Decrypt enough of page one to validate independent SQLite fields, including
    # the initialized-empty database case. Never accept a reconstructed magic alone.
    plain = decrypt_aes(page[16:112], enc_key, page[4016:4032])
    if plain is None:
        return False
    dec = b"SQLite format 3\0" + plain
    size = int.from_bytes(dec[16:18], "big")
    if size not in (4096, 1) or dec[18] not in (1, 2) or dec[19] not in (1, 2):
        return False
    if dec[21:24] != bytes((64, 32, 32)):
        return False
    if dec[20] not in (80, 0) and size != 4096:
        return False
    encoding = int.from_bytes(dec[56:60], "big")
    if encoding == 0:
        return (dec[44:48] == bytes(4) and dec[100] == 13 and dec[103:105] == bytes(2))
    return encoding in (1, 2, 3)


@lru_cache(maxsize=256)
def derive_db_key(key, salt):
    return hashlib.pbkdf2_hmac("sha512", key, salt, 256000, 32)


def verify_db(page, key):
    page, key = bytes(page), bytes(key)
    if len(page) != 4096 or len(key) != 32 or page.startswith(b"SQLite format 3"):
        return False
    salt = bytes(b ^ 0x3a for b in page[:16])
    # New observations are input passphrases. Also retain compatibility with
    # previously verified raw page keys, without treating either as proof alone.
    for enc_key in (derive_db_key(key, page[:16]), key):
        mac_key = hashlib.pbkdf2_hmac("sha512", enc_key, salt, 2, 32)
        actual = hmac.new(mac_key, page[16:4032] + struct.pack("<I", 1), "sha512").digest()
        if hmac.compare_digest(actual, page[4032:]) or valid_sqlite_structure(page, enc_key):
            return True
    return False


def read_key_map(path):
    try:
        meta = path.lstat()
        if path.is_symlink() or not path.is_file() or meta.st_uid != os.getuid() or meta.st_size > 1024 * 1024:
            return {}
        data = json.loads(path.read_text())
        result = {}
        for name, value in data.items():
            key = value.get("enc_key") if isinstance(value, dict) else value
            relative = Path(name)
            if relative.is_absolute() or ".." in relative.parts or not isinstance(key, str):
                continue
            if re.fullmatch(r"[0-9a-fA-F]{64}", key):
                result[relative.as_posix().removeprefix("db_storage/")] = bytes.fromhex(key)
        return result
    except (OSError, ValueError, TypeError, AttributeError):
        return {}


def prepared_for(root, output):
    try:
        return json.loads((output / "wcdb_prepared.json").read_text())["dataDir"] == str(root)
    except (OSError, ValueError, KeyError, TypeError):
        return False


def existing_keys(root, output):
    result = read_key_map(root / "all_keys.json")
    if prepared_for(root, output):
        result.update(read_key_map(output / "wcdb_all_keys.json"))
    return result


def check_databases(root, observed, existing, attempted, deadline=None):
    keys, salts = {}, set()
    failures = dict(noCandidate=0, unreadable=0, shortPage=0, invalidKey=0, plaintext=0)
    paths = list(regular_files(root / "db_storage", ".db"))
    for path in paths:
        if STOP or (deadline is not None and time.monotonic() >= deadline):
            break
        relative = path.relative_to(root / "db_storage").as_posix()
        try:
            with path.open("rb") as file:
                page = file.read(4096)
        except OSError:
            failures["unreadable"] += 1
            continue
        if page.startswith(b"SQLite format 3"):
            failures["plaintext"] += 1
            continue
        if len(page) < 4096:
            failures["shortPage"] += 1
            continue
        salt = page[:16]
        matched = [key for candidate_salt, key in observed if candidate_salt == salt]
        if matched:
            salts.add(relative)
        candidates = list(dict.fromkeys(matched +
            ([existing[relative]] if relative in existing else []) +
            [key for _, key in observed]))
        if not candidates:
            failures["noCandidate"] += 1
            continue
        for key in candidates:
            if STOP or (deadline is not None and time.monotonic() >= deadline):
                break
            signature = (hashlib.sha256(page).digest(), key)
            valid = attempted.get(signature)
            if valid is None:
                valid = verify_db(page, key)
                if len(attempted) < 16384:
                    attempted[signature] = valid
            if valid:
                keys[relative] = key.hex()
                break
        if relative not in keys:
            failures["invalidKey"] += 1
    return keys, len(paths) - failures["plaintext"], dict(
        candidateCount=len(observed), saltMatches=len(salts), failures=failures)


def templates(root):
    files = sorted(regular_files(root, "_t.dat"), key=lambda p: p.stat().st_mtime, reverse=True)[:100]
    for path in files:
        try:
            if not 31 <= path.stat().st_size <= 8 * 1024 * 1024:
                continue
            raw = path.read_bytes()
            if raw.startswith(HEADER):
                yield raw
        except OSError:
            continue


def verify_image(raw, key, xor):
    if len(raw) < 31 or not raw.startswith(HEADER) or len(key) != 16:
        return False
    size, tail = struct.unpack("<II", raw[6:14])
    size = size // 16 * 16 + 16
    if size > len(raw) - 15 or tail > len(raw) - 15 - size:
        return False
    # Offline AES verification uses the OS crypto library, never a shell command
    # containing a key. The entire sample and PKCS7 padding must match.
    plain = decrypt_aes(raw[15:15 + size], key, options=3)
    if plain is None:
        return False
    rest = raw[15 + size:]
    middle = rest[:-tail] if tail else rest
    decoded = plain + middle + (bytes(b ^ xor for b in rest[-tail:]) if tail else b"")
    if decoded.startswith(b"\xff\xd8\xff"):
        return decoded.endswith(b"\xff\xd9")
    return tail == 0 and (decoded.startswith(b"\x89PNG\r\n\x1a\n") or
        decoded.startswith((b"GIF87a", b"GIF89a", b"wxgf")))


def derive_image(root):
    # Same-profile candidates only; a neighboring account is never tried.
    account = re.sub(r"_[0-9a-fA-F]{4}$", "", root.name)
    container = Path.home() / "Library/Containers/com.tencent.xinWeChat/Data"
    dirs = [container / "Documents/app_data/net/kvcomm",
            container / "Library/Application Support/com.tencent.xinWeChat/xwechat/net/kvcomm",
            container / "Library/Application Support/com.tencent.xinWeChat/net/kvcomm",
            container / "Documents/xwechat/net/kvcomm"]
    dirs += [p / "net/kvcomm" for p in list(root.parents)[:6]]
    codes = set()
    for directory in dirs:
        try:
            for entry in list(directory.iterdir())[:25000]:
                m = re.fullmatch(r"key_(\d+)_.+\.statistic", entry.name)
                if m and entry.is_file() and 0 < int(m[1]) <= 0xffffffff:
                    codes.add(int(m[1]))
        except OSError:
            pass
    for index, raw in enumerate(templates(root)):
        if index >= 10 or STOP:
            break
        for code in sorted(codes)[:256]:
            key = hashlib.md5((str(code) + account).encode()).hexdigest()[:16]
            if verify_image(raw, key.encode(), code & 255):
                return key, code & 255
    return None


def process_path(pid):
    lib = ctypes.CDLL("/usr/lib/libproc.dylib")
    buf = ctypes.create_string_buffer(4096)
    n = lib.proc_pidpath(pid, buf, len(buf))
    return buf.value.decode(errors="replace") if n > 0 else None


def official_pids():
    result = subprocess.run(["/bin/ps", "-U", str(os.getuid()), "-o", "pid="],
                            capture_output=True, check=True, timeout=5)
    return [int(pid) for pid in result.stdout.split() if process_path(int(pid)) == BINARY]


def official_running():
    return bool(official_pids())


def quit_owned(pid):
    if process_path(pid) != BINARY:
        return process_path(pid) is None and not official_running()
    if official_pids() != [pid]:
        return False
    subprocess.run(["/usr/bin/osascript", "-e",
        'tell application id "com.tencent.xinWeChat" to quit'],
        stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, timeout=15, check=False)
    for _ in range(50):
        if process_path(pid) is None:
            return not official_running()
        time.sleep(.1)
    return False



def launch_owned(timeout=20):
    # LaunchServices supplies the official app's normal sandbox/container context.
    # Refuse an existing or ambiguous process rather than attaching to someone else.
    if official_running() or os.geteuid() == 0:
        raise ValueError("process_identity")
    subprocess.run(["/usr/bin/open", "-n", "-a", "/Applications/WeChat.app"],
                   stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
                   check=True, timeout=10)
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline and not STOP:
        pids = official_pids()
        if len(pids) > 1:
            raise CleanupError()
        if len(pids) == 1:
            return pids[0]
        time.sleep(.05)
    raise TimeoutError("launch_failed")


def run(root, output, timeout=120):
    global STOP
    import frida
    if official_running():
        emit("quit_existing")
        return 1
    messages = queue.Queue(maxsize=4096)
    device = frida.get_local_device()
    pid = None
    session = None
    success = False
    db_keys = {}
    observed = []
    existing = existing_keys(root, output)
    attempted = {}
    metrics = dict(candidateCount=0, saltMatches=0, failures={})
    launched = False
    image = None
    last = None
    last_ready = None
    next_image_check = 0
    total = 0
    deadline = time.monotonic() + timeout
    try:
        emit("starting")
        launched = True
        pid = launch_owned()
        if process_path(pid) != BINARY:
            raise ValueError("process_identity")
        session = device.attach(pid)
        script = session.create_script(HOOK)
        def receive(message, _data):
            payload = message.get("payload") if message.get("type") == "send" else {"kind": "error"}
            try:
                messages.put_nowait(payload)
            except queue.Full:
                pass
        script.on("message", receive)
        script.load()
        if messages.get(timeout=5).get("kind") != "ready":
            raise ValueError("unsupported")
        while not STOP and time.monotonic() < deadline:
            try:
                msg = messages.get(timeout=1)
                if msg.get("kind") == "error":
                    raise ValueError("unsupported")
                if msg.get("kind") == "db":
                    salt, key = bytes(msg["salt"]), bytes(msg["key"])
                    candidate = (salt, key)
                    if len(salt) <= 64 and len(key) == 32 and candidate not in observed and len(observed) < 4096:
                        observed.append(candidate)
            except queue.Empty:
                pass
            db_keys, total, metrics = check_databases(root, observed, existing, attempted, deadline)
            if not image and time.monotonic() >= next_image_check:
                image = derive_image(root)
                next_image_check = time.monotonic() + 5
            stage = "waiting_login" if not observed else "waiting_database" if not total or len(db_keys) < total else "waiting_image"
            state = (stage, len(db_keys), total, bool(image), json.dumps(metrics, sort_keys=True))
            if state != last:
                emit(stage, len(db_keys), total, bool(image), **metrics)
                last = state
            if total and len(db_keys) == total and image:
                # Wait for newly opened shards before declaring complete.
                if last_ready is None:
                    last_ready = time.monotonic()
                if time.monotonic() - last_ready >= 3:
                    success = True
                    break
            else:
                last_ready = None
        emit("quitting", len(db_keys), total, bool(image), **metrics)
    finally:
        if session:
            try:
                session.detach()
            except Exception:
                pass
        derive_db_key.cache_clear()
        try:
            quit_ok = quit_owned(pid) if pid else not launched or not official_running()
        except Exception:
            quit_ok = False
        if not quit_ok:
            raise CleanupError()
    if STOP:
        emit("cancelled")
        return 1
    if not success:
        emit("timeout", len(db_keys), total, bool(image), **metrics)
        return 1
    # Commit only after normal exit: no takeover while the official app writes.
    atomic_json(output / "wcdb_all_keys.json", db_keys)
    atomic_json(output / "wcdb_image_key.json", dict(img_key=image[0], xor_key=image[1],
        data_dir=str(root), method="local", updated_at=time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime())))
    atomic_json(output / "wcdb_prepared.json", dict(dataDir=str(root),
        verified=len(db_keys), total=total, image=True))
    emit("complete", len(db_keys), total, True, **metrics)
    return 0



def profile_status(root, output):
    # Read-only: never import Frida, derive new credentials, launch or quit an app.
    try:
        managed = read_key_map(output / "wcdb_all_keys.json") if prepared_for(root, output) else {}
        deadline = time.monotonic() + 15
        keys, total, metrics = check_databases(root, [], managed or existing_keys(root, output), {}, deadline)
        if time.monotonic() >= deadline or metrics["failures"]["unreadable"]:
            raise OSError("readiness_unavailable")
        image_present, image_verified = False, False
        path = output / "wcdb_image_key.json"
        if path.is_file() and not path.is_symlink() and path.stat().st_size <= 16384:
            image = json.loads(path.read_text())
            key = image.get("img_key")
            if image.get("data_dir") == str(root) and isinstance(key, str) and len(key) >= 16:
                image_present = True
                configured_xor = image.get("xor_key")
                for raw in templates(root):
                    xor = configured_xor
                    if xor is None:
                        _, tail = struct.unpack("<II", raw[6:14])
                        xor = raw[-1] ^ 0xd9 if tail >= 2 and (raw[-2] ^ 0xff) == (raw[-1] ^ 0xd9) else 0
                    if type(xor) is int and 0 <= xor <= 255 and verify_image(raw, key[:16].encode(), xor):
                        image_verified = True
                        break
        ready = bool(managed) and total > 0 and len(keys) == total and image_verified
        return dict(dataDir=str(root), state="ready" if ready else
                    "partial" if keys or image_present else "missing",
                    verified=len(keys), total=total, imagePresent=image_present,
                    imageVerified=image_verified, failures=metrics["failures"],
                    wechatRunning=official_running())
    finally:
        derive_db_key.cache_clear()

def main():
    global STOP
    def stop(_signum, _frame):
        global STOP
        STOP = True
    def read_cancel():
        if sys.stdin.readline().strip() in ("cancel", ""):
            stop(None, None)
    signal.signal(signal.SIGTERM, stop)
    signal.signal(signal.SIGINT, stop)
    os.umask(0o077)
    try:
        root, output = Path(sys.argv[1]).resolve(strict=True), Path(sys.argv[2])
        allowed = (Path.home() / "Library/Containers/com.tencent.xinWeChat/Data/Documents/xwechat_files").resolve()
        if root.parent != allowed or root.stat().st_uid != os.getuid() or (root / "db_storage").is_symlink() or not (root / "db_storage").is_dir():
            raise ValueError("invalid_profile")
        if "--status" in sys.argv[3:]:
            print(json.dumps(profile_status(root, output)), flush=True)
            return 0
        threading.Thread(target=read_cancel, daemon=True).start()
        return run(root, output)
    except CleanupError:
        emit("quit_failed")
    except ImportError:
        emit("missing_frida")
    except PermissionError:
        emit("permission_denied")
    except Exception as error:
        # Frida/OS errors may contain private process data. Never forward them.
        emit("permission_denied" if type(error).__name__ == "PermissionDeniedError" else "failed")
    return 1


if __name__ == "__main__":
    sys.exit(main())
