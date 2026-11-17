"""convert.py's records: digests (plan 8C Decision 10), conversion.json's script and tool fields,
each graph's producer, and the read-only model store. Tooling only, as convert.py."""
import hashlib, json, os, platform, shutil, subprocess, sys
from datetime import datetime, timezone

PLUGIN = "@finisher/speech"  # the bundled plugin's scoped id, as manifests carry it
FORMS = ("files", "url")  # a ModelRef is a file set (`files`) or one upstream file (`url`)


def sha256_file(path):
    h = hashlib.sha256()
    with open(path, "rb") as f:
        while chunk := f.read(1 << 22):
            h.update(chunk)
    return h.hexdigest()


def canonical(value):
    return json.dumps(value, sort_keys=True, separators=(",", ":"), ensure_ascii=False)


def set_digest(files):
    """Decision 10: SHA-256 of the canonical JSON of [{name, sha256, bytes}] sorted by name, and
    the total size; the same for a set of one file."""
    rows = sorted(({"name": f["name"], "sha256": f["sha256"], "bytes": f["bytes"]} for f in files), key=lambda r: r["name"])
    return hashlib.sha256(canonical(rows).encode()).hexdigest(), sum(r["bytes"] for r in rows)


def model_digest(form, files):
    """A model's (sha256, bytes) by its form, never by its file count: a `files` set always takes
    the set digest; only the `url` form (one upstream file) is that file's own SHA-256."""
    if form == "files":
        return set_digest(files)
    if form != "url" or len(files) != 1:
        raise ValueError(f"model form {form!r} with {len(files)} file(s): `url` takes exactly one, else `files`")
    return files[0]["sha256"], files[0]["bytes"]


def identity(form, files):
    """conversion.json's identity block, named by form: `set` for a file set, `file` for a `url` model."""
    sha, total = model_digest(form, files)
    if form == "files":
        return {"form": "files", "set": {"sha256": sha, "bytes": total}}
    return {"form": "url", "file": {"name": files[0]["name"], "sha256": sha, "bytes": total}}


def record_id(record):
    """(sha256, bytes) of a conversion record's model: its store directory and model.json id."""
    block = record["set"] if record["form"] == "files" else record["file"]
    return block["sha256"], block["bytes"]


def graph_producer(path):
    """The saved graph's own producer_name / producer_version (who wrote it: torch.onnx, NeMo's export)."""
    import onnx
    proto = onnx.load(path, load_external_data=False)
    return {"name": proto.producer_name, "version": proto.producer_version}


def tool_versions():
    from importlib import metadata
    names = ("torch", "onnx", "onnxruntime", "numpy", "transformers", "safetensors", "nemo-toolkit", "sentencepiece")
    installed = {d.metadata["Name"].lower().replace("_", "-"): d.version for d in metadata.distributions()}
    return {"python": platform.python_version(), "platform": f"{platform.system()}-{platform.machine()}",
            **{n: installed[n] for n in names if n in installed}}


def script_record(script):
    here = os.path.dirname(script)
    rec = {"path": "scripts/models/convert/convert.py", "sha256": sha256_file(script),
           "recordsSha256": sha256_file(os.path.join(here, "convert_records.py")),
           "lockSha256": sha256_file(os.path.join(here, "requirements.lock")), "commit": None, "dirty": None}
    try:
        rec["commit"] = subprocess.run(["git", "rev-parse", "HEAD"], cwd=here, capture_output=True, text=True, check=True).stdout.strip()
        dirty = subprocess.run(["git", "status", "--porcelain", "--", "."], cwd=here, capture_output=True, text=True, check=True).stdout
        rec["dirty"] = bool(dirty.strip())
    except (OSError, subprocess.CalledProcessError):
        rec["commit"], rec["dirty"] = None, None  # unknown, recorded as such
    return rec


def make_writable(path):
    """Undo the store's read-only modes (0444 files, 0555 directories) so `path` can be replaced."""
    for root, _dirs, files in os.walk(path):  # top-down: a directory is opened before its children
        os.chmod(root, 0o755)
        for f in files:
            os.chmod(os.path.join(root, f), 0o644)


def install(record, out, store, log=print):
    """<store>/<sha256>/ with every file at its name and model.json, files 0444 in a 0555
    directory (Decision 10); conversion.json goes inside the store root, <store>/.provenance/<sha256>.json."""
    files = record["outputs"]
    sha, total = record_id(record)
    final, tmp = os.path.join(store, sha), os.path.join(store, ".tmp-" + sha)
    for d in (tmp, final):  # a re-install over the read-only layout
        make_writable(d)
    shutil.rmtree(tmp, ignore_errors=True)
    os.makedirs(tmp)
    for f in files:
        shutil.copyfile(os.path.join(out, f["name"]), os.path.join(tmp, f["name"]))
        if sha256_file(os.path.join(tmp, f["name"])) != f["sha256"]:
            sys.exit(f"store copy of {f['name']} does not match")
    model_json = {
        "id": record["model"], "sha256": sha, "bytes": total, "files": files,
        "licence": record["licence"], "attribution": record["attribution"],
        "provenance": {"upstream": record["upstream"], "conversion": None if record["source"] == "upstream" else
                       {"script": record["script"], "tools": record["tools"], "export": record["export"]}},
        "source": record["source"], "plugin": PLUGIN,
        "fetchedAt": datetime.now(timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ"),
    }
    with open(os.path.join(tmp, "model.json"), "w") as f:
        f.write(json.dumps(model_json, indent=2, sort_keys=True) + "\n")
    for name in os.listdir(tmp):
        os.chmod(os.path.join(tmp, name), 0o444)
    os.chmod(tmp, 0o555)
    shutil.rmtree(final, ignore_errors=True)
    os.replace(tmp, final)
    os.makedirs(prov := os.path.join(store, ".provenance"), exist_ok=True)
    shutil.copyfile(os.path.join(out, "conversion.json"), os.path.join(prov, sha + ".json"))
    log(f"{record['model']}: installed {final} (conversion record {prov}/{sha}.json)")
