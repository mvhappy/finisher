#!/usr/bin/env python3
"""Reproducible fp32 ONNX conversion of the models Finisher's `@finisher/speech` plugin runs.
Tooling only: never shipped, never run by the product; README.md has the environment, licences
and commands.  python convert.py MODEL... --upstream DIR --out DIR [--store DIR] [--min-free-gib N]

Each upstream file is fetched at its pinned commit into --upstream and verified (size, SHA-256).
Each model lands in <out>/<model>/ as a file set plus conversion.json; every export is checked in
ONNX Runtime against PyTorch and the run fails above the limits. --store installs each set as
<store>/<set sha256>/ with model.json (plan 8C, Decision 10).
"""
import argparse, gc, hashlib, importlib.machinery, json, os, platform, resource, shutil, subprocess, sys, time, types
import urllib.error, urllib.request
from datetime import datetime, timezone

OPSET = 17  # fixed for every graph
EXTERNAL_DATA_ABOVE = 2 * 1024**3  # protobuf's 2 GiB limit: larger weights go to <graph>.data
SEED = 0
LIMIT_ABS = 1e-3  # self-check: ONNX Runtime vs PyTorch, fp32 logits, encoder outputs and states
LIMIT_CROSS = 1e-2  # self-check: whisper's cross-attention keys and values, 32 encoder layers deep
SCRIPT = os.path.abspath(__file__)
HF = "https://huggingface.co/{repo}/resolve/{commit}/{name}"
GH = "https://raw.githubusercontent.com/{repo}/{commit}/{path}"

# Every upstream file used, at its pinned commit: (name, bytes, sha256). Read 2026-11-16 from
# the Hugging Face tree API (LFS ids) and checked by git blob id for the small files.
MODELS = {
    "parakeet-tdt-0.6b-v2": {
        "repo": "nvidia/parakeet-tdt-0.6b-v2", "commit": "ae9ad07059c7c739ffaf932226a8fe64ae2620b0", "host": "hf",
        "licence": "CC-BY-4.0",
        "attribution": "Parakeet-TDT 0.6B v2 by NVIDIA Corporation (https://huggingface.co/nvidia/parakeet-tdt-0.6b-v2), "
        "licensed under CC BY 4.0 (https://creativecommons.org/licenses/by/4.0/). Changes: converted from the NeMo "
        "checkpoint to ONNX (fp32, encoder and decoder+joint graphs; the joint emits raw logits) by the Finisher project.",
        "files": [("parakeet-tdt-0.6b-v2.nemo", 2472222720, "d99e39955c9d3d0350d8fb7c75e40c64a2b2eaeb003883d7c941fd2e8747b28c")],
    },
    "wav2vec2-base-960h": {
        "repo": "facebook/wav2vec2-base-960h", "commit": "22aad52d435eb6dbaf354bdad9b0da84ce7d6156", "host": "hf",
        "licence": "Apache-2.0",
        "attribution": "wav2vec2-base-960h by Facebook AI Research (https://huggingface.co/facebook/wav2vec2-base-960h), "
        "licensed under the Apache License 2.0. Changes: converted from safetensors to ONNX (fp32, CTC logits graph) "
        "by the Finisher project.",
        "files": [
            ("config.json", 1596, "d3ec255c063d9f95057b553b19c20135b259875834a4fe9deb218a6be25b4cf3"),
            ("model.safetensors", 377607901, "8aa76ab2243c81747a1f832954586bc566090c83a0ac167df6f31f0fa917d74a"),
            ("preprocessor_config.json", 159, "b225d617c025463b9e157e06afea8b90dc7078fc70b013c533328423e0486b4a"),
            ("vocab.json", 291, "19727f8944fe6459fc3f240ae2c198395b740f6a029bd23e06656266b83bcf64"),
        ],
    },
    "whisper-large-v3-turbo": {
        "repo": "openai/whisper-large-v3-turbo", "commit": "41f01f3fe87f28c78e2fbf8b568835947dd65ed9", "host": "hf",
        "licence": "MIT",
        "attribution": "whisper-large-v3-turbo, Copyright (c) 2022 OpenAI (https://huggingface.co/openai/whisper-large-v3-turbo), "
        "MIT License. Changes: converted from fp16 safetensors to ONNX (fp32 encoder and KV-cache decoder graphs) by the "
        "Finisher project; tokenizer files unchanged.",
        "files": [
            ("added_tokens.json", 34648, "3c51f66c4c21f9e126970078f11ae77a78c74aee8df606ee9daba86e467108e0"),
            ("config.json", 1256, "c5b526b3e3cd64cd8940dabb45e8ba726629e22d8ed389c29b552f9140daf04a"),
            ("generation_config.json", 3772, "cce11bfe3aaa6ae9e072ea2637caaec8795e68d9b67e655a5af16ee509681a4c"),
            ("merges.txt", 493869, "2df2990a395e35e8dfbc7511e08c12d56018d8d04691e0133e5d63b21e154dc6"),
            ("model.safetensors", 1617824864, "542566a422ae4f3fd23f1ba11add198fca01bbf82e66e6a2857b3f608b1eb9d1"),
            ("preprocessor_config.json", 340, "7ccc62c6f2765af1f3b46c00c9b5894426835a05021c8b9c01eecb6dfb542711"),
            ("special_tokens_map.json", 2186, "baea4ea09372eb4fca86b4e4346139fd73cb807d5087e9de0948e971739c3e74"),
            ("tokenizer_config.json", 282843, "844b642c73a91359722f47b35705f7174686df33d252695d8572cf9ac03a6389"),
            ("vocab.json", 1036558, "e2aa043ef015641d363d8288e7c241c85e36a5c761fb303598e0710233344387"),
        ],
    },
    "silero-vad": {
        "repo": "snakers4/silero-vad", "commit": "5cd7945676eb32225748052e2e6a0580e4686a08", "host": "gh",  # tag v6.2.3
        "licence": "MIT",
        "attribution": "Silero VAD, Copyright (c) 2020-present Silero Team (https://github.com/snakers4/silero-vad), MIT License.",
        "files": [("src/silero_vad/data/silero_vad.onnx", 2327524, "1a153a22f4509e292a94e67d6f9b85e8deb25b4988682b7e174c65279d8788e3")],
    },
}
# Upstream files copied into a set unchanged (whisper's tokenizer, wav2vec2's CTC vocabulary).
COPIED = {m: [n for n, _, _ in MODELS[m]["files"] if n != "model.safetensors"] for m in ("wav2vec2-base-960h", "whisper-large-v3-turbo")}
EXCLUDED_MODULES = ("soundfile", "soxr")  # licence (README.md); unused by the export


def log(msg):
    print(f"[convert {time.strftime('%H:%M:%S')}] {msg}", flush=True)


def sha256_file(path):
    h = hashlib.sha256()
    with open(path, "rb") as f:
        while chunk := f.read(1 << 22):
            h.update(chunk)
    return h.hexdigest()


def canonical(value):
    return json.dumps(value, sort_keys=True, separators=(",", ":"), ensure_ascii=False)


def set_digest(files):
    """Decision 10: SHA-256 of the canonical JSON of [{name, sha256, bytes}] sorted by name."""
    rows = sorted(({"name": f["name"], "sha256": f["sha256"], "bytes": f["bytes"]} for f in files), key=lambda r: r["name"])
    return hashlib.sha256(canonical(rows).encode()).hexdigest(), sum(r["bytes"] for r in rows)


def upstream_url(spec, name):
    pattern = HF if spec["host"] == "hf" else GH
    return pattern.format(repo=spec["repo"], commit=spec["commit"], name=name, path=name)


def verify(path, size, digest, what):
    """None when `path` has the pinned size and SHA-256, else the mismatch as a message."""
    got_size = os.path.getsize(path)
    got = sha256_file(path) if got_size == size else None
    return None if got == digest else f"{what}: got {got_size} bytes sha256 {got}, pinned {size} {digest}"


def fetch(model, upstream):
    """Every pinned upstream file of `model`, downloaded (resumable) into `<file>.part`, verified
    there and only then renamed to its name, so a name in the cache is always a verified file.
    -> {name: path}"""
    spec, out = MODELS[model], {}
    for name, size, digest in spec["files"]:
        path = os.path.join(upstream, spec["repo"], spec["commit"], name)
        what = f"upstream {spec['repo']} {name}"
        if not os.path.exists(path):
            os.makedirs(os.path.dirname(path), exist_ok=True)
            part = path + ".part"
            if os.path.exists(part) and os.path.getsize(part) > size:  # longer than the pinned file: not a prefix of it
                os.remove(part)
            have = os.path.getsize(part) if os.path.exists(part) else 0
            if have < size:
                req = urllib.request.Request(upstream_url(spec, name), headers={"User-Agent": "finisher-model-convert"})
                if have:
                    req.add_header("Range", f"bytes={have}-")
                log(f"fetch {spec['repo']}@{spec['commit'][:8]} {name} ({size} bytes, from {have})")
                try:
                    with urllib.request.urlopen(req, timeout=60) as res, open(part, "ab" if have and res.status == 206 else "wb") as f:
                        shutil.copyfileobj(res, f, 1 << 22)
                except urllib.error.HTTPError as e:
                    if e.code != 416:  # 416: nothing left past `have`; the hash below decides
                        raise
            if err := verify(part, size, digest, what):
                os.remove(part)  # a wrong prefix would otherwise be resumed forever
                sys.exit(err)
            os.replace(part, path)
        if err := verify(path, size, digest, what):
            sys.exit(err)
        out[name] = path
    return out


def wait_for_memory(min_gib):
    while True:
        with open("/proc/meminfo") as f:
            avail = next(int(l.split()[1]) for l in f if l.startswith("MemAvailable:")) / 1024**2
        if avail >= min_gib:
            log(f"MemAvailable {avail:.1f} GiB (need {min_gib})")
            return
        log(f"MemAvailable {avail:.1f} GiB < {min_gib} GiB; waiting")
        time.sleep(60)


def stand_in_excluded_modules():
    """lhotse and NeMo import soundfile, and transformers soxr (librosa present), at load; the
    export never decodes audio, so an inert module stands in for each and refuses any call."""
    def refused(qual):
        def fail(*_a, **_k):
            raise RuntimeError(f"{qual}: excluded from the conversion environment for licence reasons")
        return fail
    def lookup(attr, _n):
        if attr.startswith("__"):  # module protocol (__file__, __path__, …): absent, as inspect and importlib expect
            raise AttributeError(attr)
        return refused(f"{_n}.{attr}")
    for name in EXCLUDED_MODULES:
        mod = types.ModuleType(name)
        mod.__spec__ = importlib.machinery.ModuleSpec(name, None)  # importlib.util.find_spec refuses a None spec
        mod.__getattr__ = lambda attr, _n=name: lookup(attr, _n)
        sys.modules[name] = mod
    sys.modules["soundfile"].available_formats = lambda: {}


def deterministic_torch():
    import torch
    torch.manual_seed(SEED)
    torch.use_deterministic_algorithms(True)
    torch.set_num_threads(1)
    return torch


def save_graph(proto_or_path, out_dir, name):
    """Write `name` (fp32 ONNX) into out_dir, its weights in `<name>.data` beside it when the
    initializers exceed 2 GiB (the location is stored in the graph). -> written file names"""
    import onnx
    from onnx.external_data_helper import convert_model_to_external_data
    proto = onnx.load(proto_or_path, load_external_data=True) if isinstance(proto_or_path, str) else proto_or_path
    weights = sum(t.ByteSize() for t in proto.graph.initializer)
    target, data = os.path.join(out_dir, name), os.path.join(out_dir, name + ".data")
    for p in (target, data):
        if os.path.exists(p):
            os.remove(p)  # onnx appends to an existing data file
    written = [name]
    if weights > EXTERNAL_DATA_ABOVE:
        convert_model_to_external_data(proto, all_tensors_to_one_file=True, location=name + ".data", size_threshold=1024)
        written.append(name + ".data")
    onnx.save_model(proto, target)
    onnx.checker.check_model(target)
    return written


def ort_session(path):
    import onnxruntime as ort
    opts = ort.SessionOptions()
    opts.intra_op_num_threads, opts.inter_op_num_threads = 4, 1
    opts.execution_mode = ort.ExecutionMode.ORT_SEQUENTIAL
    return ort.InferenceSession(path, opts, providers=["CPUExecutionProvider"])


def compare(got, ref, limit=LIMIT_ABS):
    """One self-check row: the largest absolute difference, the reference's largest magnitude and
    the limit the run is held to (`enforce`)."""
    import numpy as np
    got, ref = np.asarray(got, dtype=np.float64), np.asarray(ref, dtype=np.float64)
    return {"maxAbsDiff": float(np.max(np.abs(got - ref))), "maxAbsRef": float(np.max(np.abs(ref))), "limit": limit}


def enforce(model, check):
    """Fail the run when a self-check row exceeds its limit (NaN fails too)."""
    bad = [f"{k} {v['maxAbsDiff']:.3g} > {v['limit']:g}" for k, v in check.items() if "limit" in v and not v["maxAbsDiff"] <= v["limit"]]
    require(not bad, f"{model}: " + ", ".join(bad))


def require(ok, msg):
    if not ok:
        sys.exit(f"self-check failed: {msg}")


def session_io(session):
    """ONNX Runtime's own view of a graph: [name, type, shape] of every input and output."""
    return {k: [[x.name, x.type, x.shape] for x in xs] for k, xs in (("inputs", session.get_inputs()), ("outputs", session.get_outputs()))}


# ---------------------------------------------------------------- Parakeet-TDT (NeMo)

def export_parakeet(src, out, work):
    stand_in_excluded_modules()
    torch = deterministic_torch()
    import tarfile
    import nemo.collections.asr as nemo_asr
    nemo = src["parakeet-tdt-0.6b-v2.nemo"]
    with tarfile.open(nemo) as tar:  # the tokenizer's piece table and the config, as they are
        members = {m.name.lstrip("./"): m for m in tar.getmembers() if m.isfile()}
        for suffix, target in (("_tokenizer.vocab", "tokenizer.vocab"), ("model_config.yaml", "model_config.yaml")):
            (member,) = [m for n, m in members.items() if n.endswith(suffix)]
            with tar.extractfile(member) as f, open(os.path.join(out, target), "wb") as g:
                shutil.copyfileobj(f, g)
    model = nemo_asr.models.ASRModel.restore_from(nemo, map_location="cpu")
    model.eval()
    model.joint.log_softmax = False  # raw logits: [vocab 1024 + blank | 5 durations], split by the analyzer
    cfg = model.cfg  # the .nemo's own model_config.yaml
    durations = [int(d) for d in cfg.model_defaults.tdt_durations]
    mel, hidden = int(cfg.preprocessor.features), int(cfg.model_defaults.pred_hidden)
    frame_ms = round(float(cfg.preprocessor.window_stride) * int(cfg.encoder.subsampling_factor) * 1000)
    meta = {"vocabSize": model.tokenizer.vocab_size, "blankId": model.tokenizer.vocab_size, "durations": durations,
            "maxSymbolsPerStep": int(cfg.decoding.greedy.max_symbols), "encoderFrameMs": frame_ms, "melBins": mel,
            "features": f"log-mel, {mel} bins, NeMo {cfg.preprocessor.normalize} normalisation (model_config.yaml preprocessor)",
            "jointOutputs": "raw logits: [0, vocabSize] tokens then blank, then one per duration; previous token = blank at the start",
            "tokenizer": "tokenizer.vocab (SentencePiece pieces in id order)"}
    model.export(os.path.join(work, "model.onnx"), onnx_opset_version=OPSET, check_trace=False, do_constant_folding=True)
    # Reference outputs for the runtime check, from the same modules in PyTorch.
    feats = torch.randn(1, mel, 400, generator=torch.Generator().manual_seed(SEED))
    lengths = torch.tensor([400], dtype=torch.int64)
    with torch.inference_mode():
        enc, enc_len = model.encoder(audio_signal=feats, length=lengths)
        frame = enc[:, :, :1]
        target = torch.tensor([[17]], dtype=torch.int64)
        h = torch.zeros(2, 1, hidden)
        dec, _, (h1, c1) = model.decoder(targets=target, target_length=torch.tensor([1]), states=(h, h.clone()))
        joint = model.joint.joint(frame.transpose(1, 2), dec.transpose(1, 2))  # the unfused joint the export traces
    ref = {"enc": enc.numpy(), "enc_len": enc_len.numpy(), "joint": joint.numpy(), "h1": h1.numpy(), "c1": c1.numpy()}
    feats_np, frame_np = feats.numpy(), frame.numpy()
    width = meta["vocabSize"] + 1 + len(durations)
    require(ref["joint"].shape[-1] == width, f"PyTorch joint width {ref['joint'].shape[-1]} != vocab + blank + durations {width}")
    del model, enc, dec, joint
    gc.collect()
    names = save_graph(os.path.join(work, "encoder-model.onnx"), out, "encoder.onnx")
    names += save_graph(os.path.join(work, "decoder_joint-model.onnx"), out, "decoder_joint.onnx")
    import numpy as np
    def feed(session, values):  # integer inputs take the dtype the graph declares (recorded in graphs)
        types = {i.name: i.type for i in session.get_inputs()}
        return {k: v.astype(np.int32 if types[k] == "tensor(int32)" else np.int64) if v.dtype.kind == "i" else v for k, v in values.items()}

    s = ort_session(os.path.join(out, "encoder.onnx"))
    e, el = s.run(None, feed(s, {"audio_signal": feats_np, "length": np.array([400])}))
    graphs = {"encoder.onnx": session_io(s)}
    del s
    s = ort_session(os.path.join(out, "decoder_joint.onnx"))
    z = np.zeros((2, 1, hidden), dtype=np.float32)
    j, _, o1, o2 = s.run(None, feed(s, {"encoder_outputs": frame_np, "targets": np.array([[17]]), "target_length": np.array([1]),
                                        "input_states_1": z, "input_states_2": z}))
    graphs["decoder_joint.onnx"] = session_io(s)
    log(f"parakeet graph I/O: {graphs}")
    require(e.shape == ref["enc"].shape and (el == ref["enc_len"]).all(), f"encoder shape {e.shape} or lengths {el} differ")
    require(j.shape[-1] == width, f"ONNX joint width {j.shape[-1]} != {width}")
    check = {"encoder": compare(e, ref["enc"]), "joint": compare(j, ref["joint"]),
             "stateH": compare(o1, ref["h1"]), "stateC": compare(o2, ref["c1"])}
    return names + ["tokenizer.vocab", "model_config.yaml"], graphs, check, meta


# ---------------------------------------------------------------- wav2vec2-base-960h (CTC)

def export_wav2vec2(src, out, work):
    stand_in_excluded_modules()  # transformers' audio_utils imports soxr whenever librosa is installed
    torch = deterministic_torch()
    from transformers import Wav2Vec2ForCTC
    model = Wav2Vec2ForCTC.from_pretrained(os.path.dirname(src["model.safetensors"]), torch_dtype=torch.float32,
                                           attn_implementation="eager", local_files_only=True).eval()

    class Logits(torch.nn.Module):
        def __init__(self, m):
            super().__init__()
            self.m = m

        def forward(self, input_values):
            return self.m(input_values).logits

    wrapper = Logits(model).eval()
    x = torch.randn(1, 48000, generator=torch.Generator().manual_seed(SEED))
    with torch.inference_mode():
        ref = wrapper(x).numpy()
    path = os.path.join(work, "model.onnx")
    with torch.inference_mode():
        torch.onnx.export(wrapper, (x,), path, input_names=["input_values"], output_names=["logits"],
                          dynamic_axes={"input_values": {1: "samples"}, "logits": {1: "frames"}},
                          opset_version=OPSET, do_constant_folding=True, dynamo=False)
    del model, wrapper
    gc.collect()
    names = save_graph(path, out, "model.onnx")
    s = ort_session(os.path.join(out, "model.onnx"))
    (got,) = s.run(None, {"input_values": x.numpy()})
    require(got.shape == ref.shape == (1, 149, 32), f"logits shape {got.shape}, PyTorch {ref.shape}")
    graphs = {"model.onnx": session_io(s)}
    meta = {"frameRateHz": 50, "blankId": 0, "vocabulary": "vocab.json (CTC logits over it)",
            "input": "16 kHz mono, zero-mean unit-variance per input (preprocessor_config.json do_normalize)"}
    return names + COPIED["wav2vec2-base-960h"], graphs, {"logits": compare(got, ref)}, meta


# ---------------------------------------------------------------- whisper large-v3-turbo

def export_whisper(src, out, work):
    stand_in_excluded_modules()
    torch = deterministic_torch()
    from transformers import WhisperForConditionalGeneration
    model = WhisperForConditionalGeneration.from_pretrained(os.path.dirname(src["model.safetensors"]), torch_dtype=torch.float32,
                                                            attn_implementation="eager", local_files_only=True).eval()
    cfg = model.config
    L, D, H = cfg.decoder_layers, cfg.d_model, cfg.decoder_attention_heads
    layers = model.model.decoder.layers

    class Encoder(torch.nn.Module):
        """input_features -> each decoder layer's cross-attention keys and values, computed once per chunk."""
        def __init__(self):
            super().__init__()
            self.enc, self.layers = model.model.encoder, layers

        def forward(self, input_features):
            h = self.enc(input_features).last_hidden_state
            return (torch.stack([l.encoder_attn.k_proj(h) for l in self.layers]),
                    torch.stack([l.encoder_attn.v_proj(h) for l in self.layers]))

    def attend(attn, x, k, v, mask):
        b, n, _ = x.shape
        q = (attn.q_proj(x) * attn.scaling).view(b, n, H, D // H).transpose(1, 2)
        k = k.view(b, k.shape[1], H, D // H).transpose(1, 2)
        v = v.view(b, v.shape[1], H, D // H).transpose(1, 2)
        w = q @ k.transpose(-1, -2)
        if mask is not None:
            w = w + mask
        return attn.out_proj((w.softmax(-1) @ v).transpose(1, 2).reshape(b, n, D))

    class Decoder(torch.nn.Module):
        """tokens [1, n] after P cached ones -> logits [1, n, V] and the cache grown to P + n."""
        def __init__(self):
            super().__init__()
            self.dec = model.model.decoder

        def forward(self, tokens, self_k, self_v, cross_k, cross_v):
            n, p = tokens.shape[1], self_k.shape[2]
            pos = torch.arange(n) + p
            x = self.dec.embed_tokens(tokens) + self.dec.embed_positions.weight[pos].unsqueeze(0)
            keys = torch.arange(n + p).unsqueeze(0)
            mask = torch.where(keys <= pos.unsqueeze(1), 0.0, float("-inf")).to(x.dtype)
            new_k, new_v = [], []
            for i, layer in enumerate(self.dec.layers):
                h = layer.self_attn_layer_norm(x)
                k = torch.cat([self_k[i], layer.self_attn.k_proj(h)], 1)
                v = torch.cat([self_v[i], layer.self_attn.v_proj(h)], 1)
                new_k.append(k)
                new_v.append(v)
                x = x + attend(layer.self_attn, h, k, v, mask)
                x = x + attend(layer.encoder_attn, layer.encoder_attn_layer_norm(x), cross_k[i], cross_v[i], None)
                x = x + layer.fc2(layer.activation_fn(layer.fc1(layer.final_layer_norm(x))))
            logits = model.proj_out(self.dec.layer_norm(x))
            return logits, torch.stack(new_k), torch.stack(new_v)

    gen = torch.Generator().manual_seed(SEED)
    feats = torch.randn(1, cfg.num_mel_bins, 3000, generator=gen) * 0.5
    prompt = torch.tensor([[50258, 50259, 50360, 50364]], dtype=torch.int64)  # <|sot|><|en|><|transcribe|><|notimestamps|>
    nxt = torch.tensor([[440]], dtype=torch.int64)
    empty = torch.zeros(L, 1, 0, D)
    enc, dec = Encoder().eval(), Decoder().eval()
    with torch.inference_mode():
        ck, cv = enc(feats)
        l1, k1, v1 = dec(prompt, empty, empty, ck, cv)
        l2, _, _ = dec(nxt, k1, v1, ck, cv)
        hf = model(input_features=feats, decoder_input_ids=torch.cat([prompt, nxt], 1)).logits
    ref = {"ck": ck.numpy(), "cv": cv.numpy(), "l1": l1.numpy(), "l2": l2.numpy()}
    wrapper_vs_hf = compare(torch.cat([l1, l2], 1).numpy(), hf.numpy())  # our Decoder vs transformers' own forward
    with torch.inference_mode():
        torch.onnx.export(enc, (feats,), os.path.join(work, "encoder.onnx"), input_names=["input_features"],
                          output_names=["cross_k", "cross_v"], opset_version=OPSET, do_constant_folding=True, dynamo=False)
        torch.onnx.export(dec, (prompt, empty, empty, ck, cv), os.path.join(work, "decoder.onnx"),
                          input_names=["tokens", "self_k", "self_v", "cross_k", "cross_v"], output_names=["logits", "new_self_k", "new_self_v"],
                          dynamic_axes={"tokens": {1: "n"}, "self_k": {2: "past"}, "self_v": {2: "past"},
                                        "logits": {1: "n"}, "new_self_k": {2: "total"}, "new_self_v": {2: "total"}},
                          opset_version=OPSET, do_constant_folding=True, dynamo=False)
    feats_np, ck_np, cv_np = feats.numpy(), ck.numpy(), cv.numpy()
    del model, enc, dec, ck, cv, hf
    gc.collect()
    names = save_graph(os.path.join(work, "encoder.onnx"), out, "encoder.onnx")
    names += save_graph(os.path.join(work, "decoder.onnx"), out, "decoder.onnx")
    import numpy as np
    s = ort_session(os.path.join(out, "encoder.onnx"))
    gk, gv = s.run(None, {"input_features": feats_np})
    graphs = {"encoder.onnx": session_io(s)}
    del s
    s = ort_session(os.path.join(out, "decoder.onnx"))
    e = np.zeros((L, 1, 0, D), dtype=np.float32)
    g1, gk1, gv1 = s.run(None, {"tokens": prompt.numpy(), "self_k": e, "self_v": e, "cross_k": ck_np, "cross_v": cv_np})
    g2, gk2, _ = s.run(None, {"tokens": nxt.numpy(), "self_k": gk1, "self_v": gv1, "cross_k": ck_np, "cross_v": cv_np})
    graphs["decoder.onnx"] = session_io(s)
    require(gk.shape == (L, 1, 1500, D) and g1.shape == (1, 4, cfg.vocab_size) and gk2.shape == (L, 1, 5, D),
            f"shapes cross_k {gk.shape}, prompt logits {g1.shape}, grown cache {gk2.shape}")
    check = {"wrapperVsTransformers": wrapper_vs_hf, "crossK": compare(gk, ref["ck"], LIMIT_CROSS), "crossV": compare(gv, ref["cv"], LIMIT_CROSS),
             "promptLogits": compare(g1, ref["l1"]), "cachedStepLogits": compare(g2, ref["l2"])}
    meta = {"vocabSize": cfg.vocab_size, "maxTargetPositions": cfg.max_target_positions, "decoderLayers": L, "dModel": D,
            "input": "input_features: whisper log-mel, 128 bins x 3000 frames (30 s, padded)",
            "cache": "self_k/self_v [layers, 1, P, dModel], P = 0 at the start; new_self_* = P + n; cross_k/cross_v from encoder.onnx",
            "forcedPrompt": "<|startoftranscript|> <|lang|> <|transcribe|> <|notimestamps|> (ids in added_tokens.json, generation_config.json)",
            "suppression": "decoding must apply generation_config.json's suppress_tokens at every step and its begin_suppress_tokens "
            "at the first generated step (the graph returns raw logits)"}
    return names + COPIED["whisper-large-v3-turbo"], graphs, check, meta


def check_silero(path):
    """The upstream graph, unchanged: open it in ONNX Runtime, record its I/O and run one window
    (64 samples of context + 512 new ones at 16 kHz, as silero-vad's own wrapper feeds it)."""
    import numpy as np
    s = ort_session(path)
    x = (np.random.default_rng(SEED).standard_normal((1, 576)) * 0.1).astype(np.float32)
    prob, state = s.run(None, {"input": x, "state": np.zeros((2, 1, 128), dtype=np.float32), "sr": np.array(16000, dtype=np.int64)})
    require(prob.shape == (1, 1) and 0.0 <= float(prob[0, 0]) <= 1.0 and state.shape == (2, 1, 128) and np.isfinite(state).all(),
            f"silero window: probability {prob!r} shape {prob.shape}, state {state.shape}")
    meta = {"file": "the upstream file, unchanged", "window": "input [B, 576] = 64 samples of context + 512 new ones (16 kHz)",
            "state": "[2, B, 128], zeros at the start, then stateN", "sr": "int64 scalar, 16000"}
    return {"silero_vad.onnx": session_io(s)}, {"smokeWindow": {"samples": 576, "speechProbability": float(prob[0, 0])}}, meta


EXPORTS = {"parakeet-tdt-0.6b-v2": export_parakeet, "wav2vec2-base-960h": export_wav2vec2, "whisper-large-v3-turbo": export_whisper}


def tool_versions():
    from importlib import metadata
    names = ("torch", "onnx", "onnxruntime", "numpy", "transformers", "safetensors", "nemo-toolkit", "sentencepiece")
    installed = {d.metadata["Name"].lower().replace("_", "-"): d.version for d in metadata.distributions()}
    return {"python": platform.python_version(), "platform": f"{platform.system()}-{platform.machine()}",
            **{n: installed[n] for n in names if n in installed}}


def script_record():
    rec = {"path": "scripts/models/convert/convert.py", "sha256": sha256_file(SCRIPT),
           "lockSha256": sha256_file(os.path.join(os.path.dirname(SCRIPT), "requirements.lock")), "commit": None, "dirty": None}
    try:
        cwd = os.path.dirname(SCRIPT)
        rec["commit"] = subprocess.run(["git", "rev-parse", "HEAD"], cwd=cwd, capture_output=True, text=True, check=True).stdout.strip()
        dirty = subprocess.run(["git", "status", "--porcelain", "--", "."], cwd=cwd, capture_output=True, text=True, check=True).stdout
        rec["dirty"] = bool(dirty.strip())
    except (OSError, subprocess.CalledProcessError):
        rec["commit"], rec["dirty"] = None, None  # unknown, recorded as such
    return rec


def convert(model, args):
    spec = MODELS[model]
    src = fetch(model, args.upstream)
    out = os.path.join(args.out, model)
    work = os.path.join(args.out, ".work-" + model)
    for d in (out, work):
        shutil.rmtree(d, ignore_errors=True)
        os.makedirs(d)
    if model == "silero-vad":
        (path,) = src.values()
        shutil.copyfile(path, os.path.join(out, "silero_vad.onnx"))
        graphs, check, meta = check_silero(os.path.join(out, "silero_vad.onnx"))
        names, settings = ["silero_vad.onnx"], None
    else:
        wait_for_memory(args.min_free_gib)
        os.environ["TMPDIR"] = work  # NeMo unpacks the .nemo there; keep it off a RAM-backed /tmp
        import tempfile
        tempfile.tempdir = work
        for name in COPIED.get(model, []):
            shutil.copyfile(src[name], os.path.join(out, name))
        t0 = time.time()
        names, graphs, check, meta = EXPORTS[model](src, out, work)
        log(f"{model}: self-check {json.dumps(check, sort_keys=True)}")
        enforce(model, check)
        log(f"{model}: exported in {time.time() - t0:.0f} s, peak RSS {resource.getrusage(resource.RUSAGE_SELF).ru_maxrss / 1024**2:.2f} GiB")
        settings = {"dtype": "float32", "opset": OPSET, "exporter": "torch.onnx.export (TorchScript, dynamo=False)",
                    "doConstantFolding": True, "seed": SEED, "torchThreads": 1, "externalDataAboveBytes": EXTERNAL_DATA_ABOVE,
                    "externalData": "one file, <graph>.data beside the graph, named in the graph"}
    shutil.rmtree(work, ignore_errors=True)
    files = [{"name": n, "sha256": sha256_file(os.path.join(out, n)), "bytes": os.path.getsize(os.path.join(out, n))} for n in sorted(set(names))]
    digest, total = set_digest(files)
    if len(files) == 1:  # a one-file model is identified by its file (Decision 10)
        digest = files[0]["sha256"]
    record = {
        "schema": 2, "model": model, "source": "upstream" if model == "silero-vad" else "converted",
        "upstream": {"repo": spec["repo"], "commit": spec["commit"],
                     "files": [{"name": n, "url": upstream_url(spec, n), "sha256": h, "bytes": b} for n, b, h in spec["files"]]},
        "licence": spec["licence"], "attribution": spec["attribution"],
        "script": script_record(), "tools": tool_versions(), "export": settings, "graphs": graphs,
        "selfCheck": check, "meta": meta, "outputs": files, "set": {"sha256": digest, "bytes": total},
    }
    with open(os.path.join(out, "conversion.json"), "w") as f:
        f.write(json.dumps(record, indent=2, sort_keys=True) + "\n")
    log(f"{model}: set {digest} ({total} bytes): " + ", ".join(f"{x['name']}={x['sha256'][:12]}" for x in files))
    if args.store:
        install(record, out, args.store)
    return record


def make_writable(path):
    """Undo the store's read-only modes (0444 files, 0555 directories) so `path` can be replaced."""
    for root, _dirs, files in os.walk(path):  # top-down: a directory is opened before its children
        os.chmod(root, 0o755)
        for f in files:
            os.chmod(os.path.join(root, f), 0o644)


def install(record, out, store):
    """<store>/<set sha256>/ with every file at its name and model.json, files 0444 in a 0555
    directory (Decision 10); conversion.json goes beside the store, <store>/.provenance/<sha256>.json."""
    files = record["outputs"]
    sha = record["set"]["sha256"]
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
        "id": record["model"], "sha256": sha, "bytes": record["set"]["bytes"], "files": files,
        "licence": record["licence"], "attribution": record["attribution"],
        "provenance": {"upstream": record["upstream"], "conversion": None if record["source"] == "upstream" else
                       {"script": record["script"], "tools": record["tools"], "export": record["export"]}},
        "source": record["source"], "plugin": "finisher/speech",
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


def main(argv=None):
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("models", nargs="+", choices=sorted(MODELS) + ["all"])
    p.add_argument("--upstream", required=True, help="cache of upstream files, <repo>/<commit>/<file>")
    p.add_argument("--out", required=True, help="output directory, one sub-directory per model")
    p.add_argument("--store", help="model store to install each set into, <store>/<sha256>/")
    p.add_argument("--min-free-gib", type=float, default=9.0, help="MemAvailable needed before each export")
    args = p.parse_args(argv)
    models = sorted(MODELS) if "all" in args.models else list(dict.fromkeys(args.models))
    os.environ.setdefault("HF_HUB_OFFLINE", "1")
    os.environ.setdefault("TRANSFORMERS_OFFLINE", "1")
    if any(m != "silero-vad" for m in models) and len(models) > 1:
        # One export per process keeps the peak memory to one model's.
        for m in models:
            subprocess.run([sys.executable, "-I", SCRIPT, m] + sum(([f"--{k.replace('_', '-')}", str(v)] for k, v in vars(args).items()
                                                                   if k != "models" and v is not None), []), check=True)
        return
    for m in models:
        convert(m, args)


if __name__ == "__main__":
    main()
