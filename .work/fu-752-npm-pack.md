# fu-752-npm-pack
Goal: #752 codex-pin npm pack quoted for the Windows shell.
Status: npmPack builds the command (shellArg from run-pnpm.mjs, #738); stacked on fu-738-skew-win.
Next step: Windows run; land after #738.
Blockers/questions: none (#738 landed).
Last verification: Windows 11: real npm pack into a folder with a space, no DEP0190; Linux codex-pin + run-pnpm pass.
