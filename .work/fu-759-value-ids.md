# fu-759-value-ids

Goal: #759, option (b). In the manifest freeze test, a closed-set value outside the feature-id
grammar is covered by `field:<path>.<value>`, with each character outside the grammar written as `.`.

Status: built. `encode_value` and `as_path` are in place. `covers` matches value ids exactly; a
field id still covers its values. The collision check is added, along with the media:write tests,
the fixture header and the sp8 rule.

Next step: review, then merge into sp4c-edit-breadth. After the first release, pin the fixture
(a hash, or a comparison with the release tag), as #759's own post-release item.

Blockers/questions: the owner hedge (an out-of-grammar `requires` entry read as missing) is with the owner.

Last verification: cargo test -p fin-plugin-api (all passed); pnpm gates (57 passed).
