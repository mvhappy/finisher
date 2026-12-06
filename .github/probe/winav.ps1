# The #823 probe: how often tests/all.rs crashes on WARP with parallel and serial test threads,
# with a WER full dump of the first crashes (uploaded with the exe and PDB), then one crash under cdb.
$ErrorActionPreference = 'Continue'
$out = New-Item -ItemType Directory -Force winav-out
$exe = (Get-ChildItem target/release/deps/all-*.exe | Sort-Object LastWriteTime -Descending | Select-Object -First 1).FullName
"exe: $exe" | Tee-Object -Append "$out/summary.txt"
# WER LocalDumps: a full dump of each crash (at most 2) into winav-out/dumps, with the exe and
# its PDB beside it, for the stack offline.
$dumps = New-Item -ItemType Directory -Force "$out/dumps"
$key = 'HKLM:\SOFTWARE\Microsoft\Windows\Windows Error Reporting\LocalDumps'
New-Item -Force -Path $key | Out-Null
New-ItemProperty -Force -Path $key -Name DumpFolder -PropertyType ExpandString -Value $dumps.FullName | Out-Null
New-ItemProperty -Force -Path $key -Name DumpType -PropertyType DWord -Value 2 | Out-Null
New-ItemProperty -Force -Path $key -Name DumpCount -PropertyType DWord -Value 2 | Out-Null
Copy-Item $exe $dumps
Copy-Item ($exe -replace '\.exe$', '.pdb') $dumps -ErrorAction SilentlyContinue
Get-CimInstance Win32_Processor | Select-Object Name, NumberOfLogicalProcessors | Out-String | Tee-Object -Append "$out/summary.txt"

function Run-Rate($label, $n, $extra) {
  $crashes = 0
  for ($i = 1; $i -le $n; $i++) {
    & $exe @extra *> "$out/$label-$i.txt"
    $code = $LASTEXITCODE
    if ($code -eq -1073741819) { $crashes++ }
    "$label run $i exit=$code" | Tee-Object -Append "$out/summary.txt"
  }
  "$label crashes: $crashes of $n" | Tee-Object -Append "$out/summary.txt"
}

Run-Rate 'parallel' 10 @()
Run-Rate 'serial' 10 @('--test-threads=1')

$cdb = @(
  "${env:ProgramFiles(x86)}\Windows Kits\10\Debuggers\x64\cdb.exe",
  "${env:ProgramFiles}\Windows Kits\10\Debuggers\x64\cdb.exe"
) | Where-Object { Test-Path $_ } | Select-Object -First 1
if (-not $cdb) {
  "no cdb on this image" | Tee-Object -Append "$out/summary.txt"
  exit 0
}
"cdb: $cdb" | Tee-Object -Append "$out/summary.txt"
$sym = Split-Path $exe
$cmds = 'sxe -c2 ".echo SECOND-CHANCE-AV;.ecxr;r;kpn 80;.echo ALL-THREADS;~*kn 60;lm;q" av;g;q'
for ($i = 1; $i -le 12; $i++) {
  & $cdb -g -G -lines -y "$sym" -c $cmds $exe *> "$out/cdb-$i.txt"
  "cdb run $i exit=$LASTEXITCODE" | Tee-Object -Append "$out/summary.txt"
  if (Select-String -Quiet -Path "$out/cdb-$i.txt" -Pattern 'SECOND-CHANCE-AV') {
    "cdb caught the crash on run $i" | Tee-Object -Append "$out/summary.txt"
    break
  }
}
exit 0
