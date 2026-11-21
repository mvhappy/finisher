# Preview harness

Playwright drives the engine in headless Chromium (SwiftShader-backed WebGPU on Linux CI): the
page, its runner and the rows land with 6F Task 20. Browser rows skip with a notice where an
API is missing; `FIN_REQUIRE_BROWSER_GPU=1` and `FIN_REQUIRE_HW_DECODE=1` make them fail.

Playwright and its browsers are test tooling, never shipped. Test data is generated in code.
