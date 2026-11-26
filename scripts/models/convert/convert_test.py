#!/usr/bin/env python3
"""Offline tests of convert.py's plumbing (fetch, self-check limits, digests, store install, stand-ins).
The exports themselves need the upstream weights and are checked by the run's own self-check.

    ~/models-cache/venv-8c/bin/python -I scripts/models/convert/convert_test.py
"""
import email.message, hashlib, importlib.util, io, json, os, shutil, stat, subprocess, sys, tempfile, unittest, urllib.error
from unittest import mock

HERE = os.path.dirname(os.path.abspath(__file__))
_spec = importlib.util.spec_from_file_location("convert", os.path.join(HERE, "convert.py"))
convert = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(convert)
records = convert.records  # digests, conversion.json and the store (convert_records.py)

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


class Digest(unittest.TestCase):
    """Decision 10: a `files` set is always the canonical-JSON digest, even of one file; only the
    `url` form (one upstream file, Silero) is identified by that file's own SHA-256."""
    Z, O = "0" * 64, "1" * 64
    TWO = [{"name": "b.bin", "sha256": "1" * 64, "bytes": 5}, {"name": "a.onnx", "sha256": "0" * 64, "bytes": 7}]
    ONE = [{"name": "a.onnx", "sha256": "0" * 64, "bytes": 7}]

    def test_set_digest_fixed_vectors(self):
        # The same vectors as fin_plugin_api::validate::models::set_digest's tests: canonical JSON is
        # [{bytes, name, sha256}] sorted by name, keys sorted, no whitespace.
        canonical = f'[{{"bytes":7,"name":"a.onnx","sha256":"{self.Z}"}},{{"bytes":5,"name":"b.bin","sha256":"{self.O}"}}]'
        self.assertEqual(hashlib.sha256(canonical.encode()).hexdigest(), "7ca58a9e429903f1a6ecd5880d0c6bdabaf843904c0475a1f69b432b80022bf0")
        self.assertEqual(records.set_digest(self.TWO), ("7ca58a9e429903f1a6ecd5880d0c6bdabaf843904c0475a1f69b432b80022bf0", 12))
        self.assertEqual(records.set_digest(list(reversed(self.TWO))), records.set_digest(self.TWO))

    def test_a_one_file_set_keeps_the_set_digest(self):
        self.assertEqual(records.set_digest(self.ONE), ("67c923c658292d1cf4d7a1a03fdd896873addfd59260537877cb844630f45c12", 7))
        self.assertEqual(records.model_digest("files", self.ONE), records.set_digest(self.ONE))

    def test_the_url_form_is_its_files_own_hash(self):
        self.assertEqual(records.model_digest("url", self.ONE), (self.Z, 7))
        with self.assertRaises(ValueError):
            records.model_digest("url", self.TWO)
        with self.assertRaises(ValueError):
            records.model_digest("set", self.ONE)

    def test_every_model_declares_its_form(self):
        forms = {m: spec["form"] for m, spec in convert.MODELS.items()}
        self.assertEqual(forms, {"parakeet-tdt-0.6b-v2": "files", "wav2vec2-base-960h": "files",
                                 "whisper-large-v3-turbo": "files", "silero-vad": "url"})

    def test_identity_block_is_named_by_form(self):
        files = self.ONE
        self.assertEqual(records.identity("files", files), {"form": "files", "set": {"sha256": records.set_digest(files)[0], "bytes": 7}})
        self.assertEqual(records.identity("url", files), {"form": "url", "file": {"name": "a.onnx", "sha256": self.Z, "bytes": 7}})
        self.assertEqual(records.record_id({"form": "url", "file": {"name": "a.onnx", "sha256": self.Z, "bytes": 7}}), (self.Z, 7))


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
        self.record = {"model": "m", "outputs": files, **records.identity("url", files), "licence": "MIT",
                       "attribution": "a", "upstream": {}, "source": "upstream", "script": {}, "tools": {}, "export": None}

    def tearDown(self):
        records.make_writable(self.root)
        shutil.rmtree(self.root)

    def model_json(self, sha):
        with open(os.path.join(self.store, sha, "model.json")) as f:
            return json.load(f)

    def test_layout_is_read_only_with_provenance_inside_the_store(self):
        records.install(self.record, self.out, self.store)
        final = os.path.join(self.store, self.sha)
        self.assertEqual(sorted(os.listdir(final)), ["a.onnx", "model.json"])
        self.assertEqual(stat.S_IMODE(os.stat(final).st_mode), 0o555)
        for name in os.listdir(final):
            self.assertEqual(stat.S_IMODE(os.stat(os.path.join(final, name)).st_mode), 0o444)
        self.assertTrue(os.path.exists(os.path.join(self.store, ".provenance", self.sha + ".json")))
        self.assertEqual(self.model_json(self.sha)["sha256"], self.sha)

    def test_model_json_names_the_scoped_plugin(self):
        records.install(self.record, self.out, self.store)
        self.assertEqual(self.model_json(self.sha)["plugin"], "@finisher/speech")

    def test_a_one_file_set_installs_under_its_set_digest(self):
        record = {**{k: v for k, v in self.record.items() if k not in ("form", "file")}, **records.identity("files", self.record["outputs"])}
        records.install(record, self.out, self.store)
        sha, total = records.set_digest(self.record["outputs"])
        self.assertNotEqual(sha, self.sha)
        self.assertEqual(sorted(os.listdir(self.store)), [".provenance", sha])
        self.assertEqual((self.model_json(sha)["sha256"], self.model_json(sha)["bytes"]), (sha, total))

    def test_reinstall_over_the_read_only_layout(self):
        records.install(self.record, self.out, self.store)
        records.install(self.record, self.out, self.store)
        self.assertEqual(sorted(os.listdir(os.path.join(self.store, self.sha))), ["a.onnx", "model.json"])
        self.assertFalse(any(n.startswith(".tmp-") for n in os.listdir(self.store)))


class Producer(unittest.TestCase):
    def test_graph_producer_is_read_from_the_saved_graph(self):
        import onnx
        from onnx import TensorProto, helper
        node = helper.make_node("Identity", ["x"], ["y"])
        graph = helper.make_graph([node], "g", [helper.make_tensor_value_info("x", TensorProto.FLOAT, [1])],
                                  [helper.make_tensor_value_info("y", TensorProto.FLOAT, [1])])
        model = helper.make_model(graph, producer_name="pytorch", producer_version="9.9.9")
        d = tempfile.mkdtemp()
        try:
            onnx.save_model(model, os.path.join(d, "g.onnx"))
            self.assertEqual(records.graph_producer(os.path.join(d, "g.onnx")), {"name": "pytorch", "version": "9.9.9"})
        finally:
            shutil.rmtree(d)

    def test_each_converted_model_names_its_exporter(self):
        self.assertEqual(sorted(convert.EXPORTERS), sorted(convert.EXPORTS))
        self.assertIn("NeMo", convert.EXPORTERS["parakeet-tdt-0.6b-v2"])
        self.assertIn("dynamo=False", convert.EXPORTERS["whisper-large-v3-turbo"])


class Record(unittest.TestCase):
    def test_dirty_is_present_when_git_fails(self):
        with mock.patch.object(records.subprocess, "run", side_effect=OSError("no git")):
            rec = records.script_record(convert.SCRIPT)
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

    def test_nemo_loads_with_the_locked_lightning(self):
        # NeMo 3.0.0 caps lightning below the locked (overridden) version (#458); it must load
        # with the stand-ins. A child process keeps NeMo out of this one.
        code = ("import importlib.util, sys; s = importlib.util.spec_from_file_location('c', sys.argv[1]); "
                "c = importlib.util.module_from_spec(s); s.loader.exec_module(c); "
                "c.stand_in_excluded_modules(); c.stand_in_for_nemo(); import nemo.collections.asr\n"
                "from lightning.pytorch.loggers import NeptuneLogger\n"
                "try:\n    NeptuneLogger()\nexcept RuntimeError:\n    pass\nelse:\n    sys.exit('NeptuneLogger was built')")
        run = subprocess.run([sys.executable, "-I", "-c", code, os.path.join(HERE, "convert.py")],
                             capture_output=True, text=True, timeout=900)
        self.assertEqual(run.returncode, 0, run.stderr[-2000:])


class OrtTelemetry(unittest.TestCase):
    """ONNX Runtime's telemetry is off before any import of it (#157): the PyPI builds use 1DS."""

    def test_loading_the_script_turns_it_off_whatever_was_set(self):
        saved = os.environ.get("ORT_DISABLE_TELEMETRY")
        os.environ["ORT_DISABLE_TELEMETRY"] = "0"
        try:
            spec = importlib.util.spec_from_file_location("convert_again", os.path.join(HERE, "convert.py"))
            spec.loader.exec_module(importlib.util.module_from_spec(spec))
            self.assertEqual(os.environ["ORT_DISABLE_TELEMETRY"], "1")
        finally:
            if saved is None:
                os.environ.pop("ORT_DISABLE_TELEMETRY", None)
            else:
                os.environ["ORT_DISABLE_TELEMETRY"] = saved

    def test_set_before_any_onnxruntime_import(self):
        for name in ("convert.py", "convert_records.py"):
            with open(os.path.join(HERE, name)) as f:
                lines = f.read().splitlines()
            imports = [i for i, l in enumerate(lines) if "import onnxruntime" in l or "from onnxruntime" in l]
            if name == "convert_records.py":
                self.assertEqual(imports, [], "only convert.py imports onnxruntime")
                continue
            switch = lines.index('os.environ["ORT_DISABLE_TELEMETRY"] = "1"')
            self.assertTrue(imports and switch < min(imports), (switch, imports))


if __name__ == "__main__":
    unittest.main()
