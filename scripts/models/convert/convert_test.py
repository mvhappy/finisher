#!/usr/bin/env python3
"""Offline tests of convert.py's plumbing (fetch, self-check limits, store install, stand-ins).
The exports themselves need the upstream weights and are checked by the run's own self-check.

    ~/models-cache/venv-8c/bin/python -I scripts/models/convert/convert_test.py
"""
import email.message, hashlib, importlib.util, io, json, os, shutil, stat, sys, tempfile, unittest, urllib.error
from unittest import mock

HERE = os.path.dirname(os.path.abspath(__file__))
_spec = importlib.util.spec_from_file_location("convert", os.path.join(HERE, "convert.py"))
convert = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(convert)

BODY = b"pinned upstream bytes " * 100
PIN = ("weights.bin", len(BODY), hashlib.sha256(BODY).hexdigest())


class Response(io.BytesIO):
    def __init__(self, data, status):
        super().__init__(data)
        self.status = status


def server(calls):
    """urlopen stand-in serving BODY, honouring a Range header (416 past the end)."""
    def urlopen(req, timeout=None):
        rng = req.get_header("Range")
        calls.append(rng)
        start = int(rng[len("bytes="):-1]) if rng else 0
        if start >= len(BODY):
            raise urllib.error.HTTPError(req.full_url, 416, "Range Not Satisfiable", email.message.Message(), None)
        return Response(BODY[start:], 206 if rng else 200)
    return urlopen


class Fetch(unittest.TestCase):
    def setUp(self):
        self.dir = tempfile.mkdtemp()
        self.models = mock.patch.dict(convert.MODELS, {"m": {"repo": "o/r", "commit": "c" * 40, "host": "hf", "files": [PIN]}})
        self.models.start()
        self.path = os.path.join(self.dir, "o/r", "c" * 40, PIN[0])
        self.part = self.path + ".part"

    def tearDown(self):
        self.models.stop()
        shutil.rmtree(self.dir)

    def run_fetch(self, calls):
        with mock.patch.object(convert.urllib.request, "urlopen", server(calls)):
            return convert.fetch("m", self.dir)

    def write_part(self, data):
        os.makedirs(os.path.dirname(self.part), exist_ok=True)
        with open(self.part, "wb") as f:
            f.write(data)

    def test_downloads_verifies_and_renames(self):
        calls = []
        self.assertEqual(self.run_fetch(calls), {PIN[0]: self.path})
        self.assertEqual(calls, [None])
        self.assertFalse(os.path.exists(self.part))
        self.assertEqual(self.run_fetch(calls), {PIN[0]: self.path})  # cached: no second request
        self.assertEqual(calls, [None])

    def test_resumes_a_partial_download(self):
        self.write_part(BODY[:100])
        calls = []
        self.run_fetch(calls)
        self.assertEqual(calls, ["bytes=100-"])
        with open(self.path, "rb") as f:
            self.assertEqual(f.read(), BODY)

    def test_complete_part_is_verified_without_a_request(self):
        self.write_part(BODY)
        calls = []
        self.run_fetch(calls)
        self.assertEqual(calls, [])
        self.assertTrue(os.path.exists(self.path))

    def test_http_416_is_left_to_the_hash_check(self):
        self.write_part(BODY[:-1])
        calls = []
        with mock.patch.object(convert.urllib.request, "urlopen", lambda req, timeout=None: (_ for _ in ()).throw(
                urllib.error.HTTPError(req.full_url, 416, "Range Not Satisfiable", email.message.Message(), None))):
            with self.assertRaises(SystemExit):  # the hash decides: one byte short is refused
                convert.fetch("m", self.dir)
        self.assertFalse(os.path.exists(self.part), "a wrong .part is removed, not resumed again")
        self.assertFalse(os.path.exists(self.path))

    def test_wrong_bytes_are_never_renamed_into_place(self):
        self.write_part(b"X" * 100)  # a wrong prefix: resumed, then fails the hash
        with self.assertRaises(SystemExit) as e:
            self.run_fetch([])
        self.assertIn("pinned", str(e.exception))
        self.assertFalse(os.path.exists(self.path))
        self.assertFalse(os.path.exists(self.part))

    def test_an_oversize_part_is_restarted(self):
        self.write_part(BODY + b"extra")
        calls = []
        self.run_fetch(calls)
        self.assertEqual(calls, [None])
        self.assertTrue(os.path.exists(self.path))


class SelfCheck(unittest.TestCase):
    def test_compare_records_difference_reference_and_limit(self):
        row = convert.compare([1.0, -3.0], [1.0, -3.0005])
        self.assertAlmostEqual(row["maxAbsDiff"], 5e-4)
        self.assertEqual(row["maxAbsRef"], 3.0005)
        self.assertEqual(row["limit"], convert.LIMIT_ABS)

    def test_enforce_fails_above_the_limit_and_on_nan(self):
        convert.enforce("m", {"ok": convert.compare([1.0], [1.0005]), "smoke": {"samples": 576}})
        with self.assertRaises(SystemExit) as e:
            convert.enforce("m", {"logits": convert.compare([1.0], [1.01])})
        self.assertIn("logits", str(e.exception))
        with self.assertRaises(SystemExit):
            convert.enforce("m", {"logits": convert.compare([float("nan")], [1.0])})


class Install(unittest.TestCase):
    def setUp(self):
        self.root = tempfile.mkdtemp()
        self.out, self.store = os.path.join(self.root, "out"), os.path.join(self.root, "store")
        os.makedirs(self.out)
        with open(os.path.join(self.out, "a.onnx"), "wb") as f:
            f.write(b"graph")
        with open(os.path.join(self.out, "conversion.json"), "w") as f:
            f.write("{}\n")
        files = [{"name": "a.onnx", "sha256": hashlib.sha256(b"graph").hexdigest(), "bytes": 5}]
        self.sha = files[0]["sha256"]
        self.record = {"model": "m", "outputs": files, "set": {"sha256": self.sha, "bytes": 5}, "licence": "MIT",
                       "attribution": "a", "upstream": {}, "source": "upstream", "script": {}, "tools": {}, "export": None}

    def tearDown(self):
        convert.make_writable(self.root)
        shutil.rmtree(self.root)

    def test_layout_is_read_only_with_provenance_beside_the_store(self):
        convert.install(self.record, self.out, self.store)
        final = os.path.join(self.store, self.sha)
        self.assertEqual(sorted(os.listdir(final)), ["a.onnx", "model.json"])
        self.assertEqual(stat.S_IMODE(os.stat(final).st_mode), 0o555)
        for name in os.listdir(final):
            self.assertEqual(stat.S_IMODE(os.stat(os.path.join(final, name)).st_mode), 0o444)
        self.assertTrue(os.path.exists(os.path.join(self.store, ".provenance", self.sha + ".json")))
        with open(os.path.join(final, "model.json")) as f:
            self.assertEqual(json.load(f)["sha256"], self.sha)

    def test_reinstall_over_the_read_only_layout(self):
        convert.install(self.record, self.out, self.store)
        convert.install(self.record, self.out, self.store)
        self.assertEqual(sorted(os.listdir(os.path.join(self.store, self.sha))), ["a.onnx", "model.json"])
        self.assertFalse(any(n.startswith(".tmp-") for n in os.listdir(self.store)))


class Record(unittest.TestCase):
    def test_dirty_is_present_when_git_fails(self):
        with mock.patch.object(convert.subprocess, "run", side_effect=OSError("no git")):
            rec = convert.script_record()
        self.assertIsNone(rec["commit"])
        self.assertIn("dirty", rec)
        self.assertIsNone(rec["dirty"])


class StandIns(unittest.TestCase):
    def test_stand_ins_are_inert_and_importlib_safe(self):
        saved = {n: sys.modules.get(n) for n in convert.EXCLUDED_MODULES}
        try:
            convert.stand_in_excluded_modules()
            import importlib.util as iu, inspect
            for name in convert.EXCLUDED_MODULES:
                self.assertIsNotNone(iu.find_spec(name))
                self.assertFalse(hasattr(sys.modules[name], "__file__"))
            inspect.getmodule(self.test_stand_ins_are_inert_and_importlib_safe)  # walks sys.modules' __file__
            with self.assertRaises(RuntimeError):
                sys.modules["soxr"].resample()
        finally:
            for n, m in saved.items():
                if m is None:
                    sys.modules.pop(n, None)
                else:
                    sys.modules[n] = m


if __name__ == "__main__":
    unittest.main()
