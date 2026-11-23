# plug-481-search-platforms

- Goal: #481: registry search marks a package whose signed platforms exclude this host (`Listing.platformExcluded`, plan Task 18).
- Status: implemented (fin-plugin-api platform_excluded, PLUGIN_PLATFORM details {platforms, platform}, fin-registry search, fin-node HostCaps, console line, generated types, spec §5.3/§13).
- Next step: test-hooks addon build; console-plugin integration vitest; file the Node-range issue; review; land.
- Blockers/questions: none.
- Last verification: cargo test -p fin-plugin-api, -p fin-registry ok; console-plugin listing_lines ok; finisherd typecheck ok.
