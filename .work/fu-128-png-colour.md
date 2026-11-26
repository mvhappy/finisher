# fu-128-png-colour

Goal: PNG `cICP`/`gAMA`/`cHRM` colour honoured or reported; the wasm32 T0 run of PNG/WebP decode recorded; `COLOUR_PROFILE_UNSUPPORTED` reaches a look's `skipped` (#128).
Status: all three committed; not merged.
Next step: review, then merge into sp4c-edit-breadth and close #128.
Blockers/questions: `sRGB` beside `iCCP` now loses to the profile (PNG spec order), reversing the 6D Task 13 review choice.
Last verification: fin-graphics image 31 pass (incl. a cICP png 0.18 refuses); fin-workers media_images (look test) + bins pass; wasm32 raster T0 9/9 equal; pnpm gates pass.
