"""Synthetic-only crypto, scope and lifecycle checks. Never launches WeChat."""
import contextlib
import ctypes
import hashlib
import hmac
import importlib.util
import io
import json
from pathlib import Path
import struct
import subprocess
import sys
import tempfile
import types
import unittest
from unittest.mock import patch

spec = importlib.util.spec_from_file_location("capture",
    Path(__file__).parents[1] / "src-tauri/src/wechat_key_capture.py")
capture = importlib.util.module_from_spec(spec)
spec.loader.exec_module(capture)
launch_services = capture.launch_owned


def sealed_page(password, salt=bytes(range(16)), empty=False):
    # Actual AES-CBC encrypted SQLCipher layout, intentionally without a page HMAC.
    page = bytearray(4096)
    page[:16] = salt
    plain = bytearray(4096)
    plain[:16] = b"SQLite format 3\0"
    plain[16:18] = (4096).to_bytes(2, "big")
    plain[18:24] = bytes((2, 2, 80, 64, 32, 32))
    plain[56:60] = (0 if empty else 1).to_bytes(4, "big")
    plain[100] = 13
    key = hashlib.pbkdf2_hmac("sha512", password, salt, 256000, 32)
    iv = bytes(range(16, 32))
    lib = ctypes.CDLL("/usr/lib/system/libcommonCrypto.dylib")
    lib.CCCrypt.argtypes = [ctypes.c_uint, ctypes.c_uint, ctypes.c_uint,
        ctypes.c_void_p, ctypes.c_size_t, ctypes.c_void_p, ctypes.c_void_p,
        ctypes.c_size_t, ctypes.c_void_p, ctypes.c_size_t, ctypes.POINTER(ctypes.c_size_t)]
    out = ctypes.create_string_buffer(4016)
    size = ctypes.c_size_t()
    assert lib.CCCrypt(0, 0, 0, key, 32, iv, bytes(plain[16:4016]), 4000,
                       out, len(out), ctypes.byref(size)) == 0
    page[16:4016] = out.raw[:size.value]
    page[4016:4032] = iv
    return bytes(page)


class CaptureTests(unittest.TestCase):
    def setUp(self):
        capture.STOP = False
        self.launch = patch.object(capture, "launch_owned", return_value=321)
        self.launch.start()
        self.addCleanup(self.launch.stop)
        self.addCleanup(capture.derive_db_key.cache_clear)

    def test_launch_services_only_starts_a_single_new_user_process(self):
        with patch.object(capture.os, "geteuid", return_value=501), patch.object(capture, "official_running", return_value=False), patch.object(capture, "official_pids", return_value=[321]), patch.object(capture.subprocess, "run") as run:
            self.assertEqual(launch_services(), 321)
            self.assertEqual(run.call_args.args[0], ["/usr/bin/open", "-n", "-a", "/Applications/WeChat.app"])
        with patch.object(capture.os, "geteuid", return_value=0), patch.object(capture, "official_running", return_value=False), patch.object(capture.subprocess, "run") as run:
            with self.assertRaises(ValueError): launch_services()
            run.assert_not_called()
        with patch.object(capture.os, "geteuid", return_value=501), patch.object(capture, "official_running", return_value=False), patch.object(capture, "official_pids", return_value=[321, 654]), patch.object(capture.subprocess, "run"):
            with self.assertRaises(capture.CleanupError): launch_services()

    @unittest.skipUnless(sys.platform == "darwin", "macOS crypto")
    def test_passphrase_and_raw_key_validate_without_page_hmac(self):
        password = bytes([7]*32)
        for empty in (False, True):
            page = sealed_page(password, empty=empty)
            self.assertTrue(capture.verify_db(page, password))
            derived = hashlib.pbkdf2_hmac("sha512", password, page[:16], 256000, 32)
            self.assertTrue(capture.verify_db(page, derived))
            self.assertFalse(capture.verify_db(page, b"x"*32))
            damaged = bytearray(page)
            damaged[16:112] = bytes(96)
            self.assertFalse(capture.verify_db(damaged, password))

    @unittest.skipUnless(sys.platform == "darwin", "macOS crypto")
    def test_candidate_fallback_and_failure_reasons(self):
        password = bytes([7]*32)
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            storage = root / "db_storage"
            storage.mkdir()
            (storage/"own.db").write_bytes(sealed_page(password))
            (storage/"short.db").write_bytes(b"short")
            (storage/"plain.db").write_bytes(b"SQLite format 3\0" + bytes(4080))
            keys, total, stats = capture.check_databases(root, [], {}, {})
            self.assertEqual(total, 2)
            self.assertEqual(stats["failures"]["noCandidate"], 1)
            self.assertEqual(stats["failures"]["shortPage"], 1)
            self.assertEqual(stats["failures"]["plaintext"], 1)
            keys, total, stats = capture.check_databases(root, [(bytes([99]*16), password)], {}, {})
            self.assertIn("own.db", keys)
            self.assertEqual(stats["candidateCount"], 1)
            self.assertEqual(stats["saltMatches"], 0)
            keys, _, stats = capture.check_databases(root, [(bytes(range(16)), b"x"*32)], {}, {})
            self.assertEqual(keys, {})
            self.assertEqual(stats["saltMatches"], 1)
            self.assertEqual(stats["failures"]["invalidKey"], 1)
            keys, _, _ = capture.check_databases(root, [], {"own.db": password}, {})
            self.assertIn("own.db", keys)

    @unittest.skipUnless(sys.platform == "darwin", "macOS crypto")
    def test_readiness_is_per_profile_and_never_launches_capture(self):
        password = bytes([7]*32)
        with tempfile.TemporaryDirectory() as tmp:
            base = Path(tmp)
            a, b = base/"wxid_a", base/"wxid_b"
            for root in (a, b):
                (root/"db_storage").mkdir(parents=True)
                (root/"db_storage/one.db").write_bytes(sealed_page(password))
            output = base/"saved_a"
            capture.atomic_json(output/"wcdb_all_keys.json", {"one.db": password.hex()})
            capture.atomic_json(output/"wcdb_prepared.json", {"dataDir": str(a)})
            capture.atomic_json(output/"wcdb_image_key.json", {"data_dir": str(a),
                "img_key": "synthetic-key-01", "xor_key": 0})
            before = {str(path): path.read_bytes() for path in base.rglob("*") if path.is_file()}
            with patch.object(capture, "official_running", return_value=False), patch.object(capture, "templates", return_value=iter([b"fixture"])), patch.object(capture, "verify_image", return_value=True), patch.object(capture, "launch_owned", side_effect=AssertionError("must not launch")):
                ready = capture.profile_status(a, output)
                self.assertEqual(ready["state"], "ready")
                self.assertEqual(ready["verified"], 1)
                self.assertNotIn("img_key", ready)
                self.assertNotIn("synthetic-key", json.dumps(ready))
                wrong = capture.profile_status(b, output)
                self.assertEqual(wrong["state"], "missing")
                self.assertEqual(wrong["verified"], 0)
                self.assertFalse(wrong["imagePresent"])
            self.assertEqual(before, {str(path): path.read_bytes() for path in base.rglob("*") if path.is_file()})
            # Deleting a managed key mapping must not be hidden by a valid external key.
            capture.atomic_json(output/"wcdb_all_keys.json", {})
            capture.atomic_json(a/"all_keys.json", {"one.db": password.hex()})
            with patch.object(capture, "official_running", return_value=False), patch.object(capture, "templates", return_value=iter([b"fixture"])), patch.object(capture, "verify_image", return_value=True):
                self.assertNotEqual(capture.profile_status(a, output)["state"], "ready")

    def test_image_status_infers_xor_separately_for_each_sample(self):
        with tempfile.TemporaryDirectory() as tmp:
            root, output = Path(tmp)/"profile", Path(tmp)/"saved"
            root.mkdir()
            capture.atomic_json(output/"wcdb_image_key.json", {
                "data_dir": str(root), "img_key": "synthetic-key-01", "xor_key": None})
            def sample(xor):
                return capture.HEADER + struct.pack("<II", 0, 2) + b"\0" + bytes(16) + bytes([0xff ^ xor, 0xd9 ^ xor])
            with patch.object(capture, "official_running", return_value=False), patch.object(capture, "templates", return_value=iter([sample(0x11), sample(0x22)])), patch.object(capture, "verify_image", side_effect=lambda raw, key, xor: xor == 0x22) as verify:
                status = capture.profile_status(root, output)
                self.assertTrue(status["imageVerified"])
                self.assertEqual([call.args[2] for call in verify.call_args_list], [0x11, 0x22])

    def test_unreadable_database_check_is_not_reported_as_missing_keys(self):
        failures = dict(unreadable=1, noCandidate=0, invalidKey=0, shortPage=0, plaintext=0)
        with patch.object(capture, "check_databases", return_value=({}, 1, {"failures": failures})):
            with self.assertRaises(OSError):
                capture.profile_status(Path("/fixture"), Path("/missing"))

    def test_hook_snapshots_input_without_return_hook(self):
        script = r"""
const assert = require('node:assert/strict');
let callbacks; const messages = [];
global.Module = {getGlobalExportByName: () => ({})};
global.Interceptor = {attach: (_, hooks) => {callbacks = hooks;}};
global.send = value => messages.push(value);
eval(process.argv[1]);
assert.equal(callbacks.onLeave, undefined);
const integer = value => ({toInt32:()=>value, toUInt32:()=>value});
const key = Array(32).fill(7), salt = Array(16).fill(9);
callbacks.onEnter([integer(2), {readByteArray:()=>Uint8Array.from(key).buffer},
  integer(32), {readByteArray:()=>Uint8Array.from(salt).buffer},
  integer(16), integer(1), integer(1000), null, integer(64)]);
key.fill(0);
assert.equal(messages[0].kind, 'ready');
assert.equal(messages[1].kind, 'db');
assert.deepEqual(messages[1].key, Array(32).fill(7));
"""
        subprocess.run(["node", "-e", script, capture.HOOK], check=True, capture_output=True)

    def test_database_hmac_accepts_matching_key_only(self):
        key = bytes(range(32))
        page = bytearray((i * 17) % 256 for i in range(4096))
        salt = bytes(b ^ 0x3a for b in page[:16])
        mac_key = hashlib.pbkdf2_hmac("sha512", key, salt, 2, 32)
        page[4032:] = hmac.new(mac_key, page[16:4032] + b"\x01\x00\x00\x00", "sha512").digest()
        self.assertTrue(capture.verify_db(page, key))
        self.assertFalse(capture.verify_db(page, b"x" * 32))
        page[100] ^= 1
        self.assertFalse(capture.verify_db(page, key))
        self.assertFalse(capture.verify_db(page[:20], key))

    @unittest.skipUnless(sys.platform == "darwin", "macOS crypto")
    def test_image_full_sample_and_wrong_key(self):
        key = b"synthetic-key-01"
        # 16-byte key, synthetic JPEG marker plus EOF; no private data.
        key += b"!" * (16 - len(key))
        plain = b"\xff\xd8\xffsynthetic\xff\xd9"
        lib = ctypes.CDLL("/usr/lib/system/libcommonCrypto.dylib")
        lib.CCCrypt.argtypes = [ctypes.c_uint, ctypes.c_uint, ctypes.c_uint,
            ctypes.c_void_p, ctypes.c_size_t, ctypes.c_void_p, ctypes.c_void_p,
            ctypes.c_size_t, ctypes.c_void_p, ctypes.c_size_t, ctypes.POINTER(ctypes.c_size_t)]
        out = ctypes.create_string_buffer(64)
        count = ctypes.c_size_t()
        self.assertEqual(lib.CCCrypt(0, 0, 3, key, 16, None, plain, len(plain),
            out, len(out), ctypes.byref(count)), 0)
        raw = capture.HEADER + struct.pack("<II", len(plain), 0) + b"\0" + out.raw[:count.value]
        self.assertTrue(capture.verify_image(raw, key, 0))
        self.assertFalse(capture.verify_image(raw, b"wrong-key-0000000", 0))
        self.assertFalse(capture.verify_image(raw[:-1], key, 0))

    def test_file_walk_does_not_follow_links(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            (root / "own").mkdir()
            (root / "other").mkdir()
            (root / "other/private.db").write_bytes(b"private")
            (root / "own/link").symlink_to(root / "other", target_is_directory=True)
            self.assertEqual(list(capture.regular_files(root / "own", ".db")), [])
            path = root / "keys.json"
            capture.atomic_json(path, {"test": "fixture"})
            self.assertEqual(path.stat().st_mode & 0o777, 0o600)
            path.unlink()
            path.symlink_to(root / "other/private.db")
            with self.assertRaises(ValueError):
                capture.atomic_json(path, {})
            self.assertEqual((root / "other/private.db").read_bytes(), b"private")

    def test_status_contains_no_secret(self):
        out = io.StringIO()
        with contextlib.redirect_stdout(out):
            capture.emit("waiting_image", 3, 4, False)
        self.assertEqual(json.loads(out.getvalue()),
            dict(stage="waiting_image", verified=3, total=4, image=False))

    def test_existing_process_is_not_attached_or_quit(self):
        fake = types.SimpleNamespace(get_local_device=lambda: self.fail("must not attach"))
        with patch.dict(sys.modules, frida=fake), patch.object(capture, "official_running", return_value=True), contextlib.redirect_stdout(io.StringIO()) as out:
            self.assertEqual(capture.run(Path("/fixture"), Path("/output")), 1)
        self.assertEqual(json.loads(out.getvalue())["stage"], "quit_existing")

    def test_success_saves_only_after_exit(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp) / "profile"
            database = root / "db_storage" / "fixture.db"
            database.parent.mkdir(parents=True)
            database.write_bytes(sealed_page(bytes([7]*32), bytes(16)))
            output = Path(tmp) / "agent"
            class Script:
                def on(self, _name, callback): self.callback = callback
                def load(self):
                    self.callback({"type": "send", "payload": {"kind": "ready"}}, None)
                    self.callback({"type": "send", "payload": {"kind": "db", "salt": [0]*16, "key": [7]*32}}, None)
            script = Script()
            session = types.SimpleNamespace(create_script=lambda _: script, detach=lambda: None)
            device = types.SimpleNamespace(spawn=lambda _: 321, attach=lambda _: session, resume=lambda _: None)
            def quit_app(_):
                self.assertFalse(output.exists(), "keys must not be committed before app exit")
                return True
            fake = types.SimpleNamespace(get_local_device=lambda: device)
            with patch.dict(sys.modules, frida=fake), patch.object(capture, "official_running", return_value=False), patch.object(capture, "process_path", return_value=capture.BINARY), patch.object(capture, "quit_owned", side_effect=quit_app), patch.object(capture, "derive_image", return_value=("synthetic-key-001", 0)), contextlib.redirect_stdout(io.StringIO()) as out:
                self.assertEqual(capture.run(root, output, 10), 0)
            statuses = [json.loads(line) for line in out.getvalue().splitlines()]
            self.assertEqual(statuses[-1]["stage"], "complete")
            self.assertNotIn("synthetic-key", out.getvalue())
            self.assertEqual(json.loads((output / "wcdb_all_keys.json").read_text()), {"fixture.db": "07"*32})
            self.assertEqual((output / "wcdb_image_key.json").stat().st_mode & 0o777, 0o600)

    def test_timeout_and_cancel_never_commit_keys(self):
        class Script:
            def on(self, _name, callback): self.callback = callback
            def load(self): self.callback({"type": "send", "payload": {"kind": "ready"}}, None)
        script = Script()
        session = types.SimpleNamespace(create_script=lambda _: script, detach=lambda: None)
        device = types.SimpleNamespace(spawn=lambda _: 321, attach=lambda _: session, resume=lambda _: None)
        fake = types.SimpleNamespace(get_local_device=lambda: device)
        for stopped, expected in [(False, "timeout"), (True, "cancelled")]:
            capture.STOP = stopped
            with tempfile.TemporaryDirectory() as tmp, patch.dict(sys.modules, frida=fake), patch.object(capture, "official_running", return_value=False), patch.object(capture, "process_path", return_value=capture.BINARY), patch.object(capture, "quit_owned", return_value=True), contextlib.redirect_stdout(io.StringIO()) as out:
                output = Path(tmp) / "agent"
                self.assertEqual(capture.run(Path(tmp), output, 0), 1)
                self.assertFalse(output.exists())
                self.assertEqual(json.loads(out.getvalue().splitlines()[-1])["stage"], expected)

    def test_attach_failure_still_cleans_up_owned_process(self):
        device = types.SimpleNamespace(spawn=lambda _: 321, attach=lambda _: (_ for _ in ()).throw(RuntimeError("fixture")),
                                       resume=lambda _: None)
        fake = types.SimpleNamespace(get_local_device=lambda: device)
        with patch.dict(sys.modules, frida=fake), patch.object(capture, "official_running", return_value=False), patch.object(capture, "process_path", return_value=capture.BINARY), patch.object(capture, "quit_owned", return_value=True) as quit_app, contextlib.redirect_stdout(io.StringIO()):
            with self.assertRaises(RuntimeError):
                capture.run(Path("/fixture"), Path("/output"))
            quit_app.assert_called_once_with(321)


if __name__ == "__main__":
    unittest.main()
