// Smoke fixture (6F Task 20), an audio worklet module loaded by a relative URL. An
// AudioWorkletGlobalScope has no `fetch` and no `TextDecoder`, so the page hands over the bytes of
// the import-free worklet wasm (`wasm/fin_wasm_worklet.wasm`) in `processorOptions.wasm`; the
// processor instantiates it and writes `fin_worklet_version() * n / 1024` as output frame `n`,
// so rendered samples prove the wasm ran. The production mixer worklet comes with Task 14.
class FinSmoke extends AudioWorkletProcessor {
  constructor(options) {
    super(options);
    try {
      const module = new WebAssembly.Module(options.processorOptions.wasm);
      const instance = new WebAssembly.Instance(module, {});
      this.version = instance.exports.fin_worklet_version;
      this.port.postMessage({ ok: true, exports: Object.keys(instance.exports), imports: WebAssembly.Module.imports(module).length });
    } catch (e) {
      this.port.postMessage({ ok: false, error: String(e), exports: [], imports: -1 });
    }
  }

  process(_inputs, outputs) {
    const out = outputs[0][0];
    const version = this.version();
    for (let i = 0; i < out.length; i++) out[i] = (version * (currentFrame + i)) / 1024;
    return true;
  }
}

registerProcessor("fin-smoke", FinSmoke);
