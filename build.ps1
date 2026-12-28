# Builds everything: the engine, the program in dist\Fotarka, and the setup in setup.
param([string]$Python = "python", [switch]$NoSetup)
$ErrorActionPreference = "Stop"
function Test-Last($what) { if ($LASTEXITCODE -ne 0) { throw "$what failed" } }
$root = $PSScriptRoot
$source = Join-Path $root "source"
$out = Join-Path $root "dist\Fotarka"

Push-Location (Join-Path $source "engine")
try { cargo build --release --workspace --locked; Test-Last "The engine" } finally { Pop-Location }
$made = Join-Path $(if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { Join-Path $source "engine\target" }) "release"
foreach ($f in "fka.exe", "fotarka-open.exe", "fotarka-drag.exe", "fotarka_thumbs.dll") { Copy-Item (Join-Path $made $f) $source }

Push-Location $source
try { & $Python -m PyInstaller -y --clean --log-level WARN --distpath (Join-Path $root "dist") --workpath (Join-Path $root "build") build.spec; Test-Last "PyInstaller" } finally { Pop-Location }
Copy-Item (Join-Path $source "fka.exe"), (Join-Path $root "README.md"), (Join-Path $root "LICENSE") $out
Copy-Item -Recurse -Force (Join-Path $root "docs") $out

# The licenses of what is packed along.
$to = (New-Item -ItemType Directory -Force (Join-Path $out "licenses")).FullName
$code = @"
import glob, os, shutil, sys, PIL, PyInstaller
to = sys.argv[1]
shutil.copy(os.path.join(sys.base_prefix, 'LICENSE.txt'), os.path.join(to, 'Python.txt'))
for name, module, pattern in (('Pillow', PIL, '[Pp]illow-*'), ('PyInstaller', PyInstaller, '[Pp]y[Ii]nstaller-*')):
    base = os.path.dirname(os.path.dirname(module.__file__))
    shutil.copy(glob.glob(os.path.join(base, pattern + '.dist-info', 'licenses', '*'))[0], os.path.join(to, name + '.txt'))
# Tcl and Tk have the same license.
shutil.copy(glob.glob(os.path.join(sys.base_prefix, 'tcl', 'tk8*', 'license.terms'))[0], os.path.join(to, 'Tcl and Tk.txt'))
"@
$script = New-TemporaryFile
Set-Content $script $code
& $Python $script $to; Test-Last "Collecting the licenses"
Remove-Item $script
$rust = Join-Path (rustc --print sysroot) "share\doc\rust\licenses"
foreach ($l in "MIT", "Apache-2.0") { if (Test-Path "$rust\$l.txt") { Copy-Item "$rust\$l.txt" (Join-Path $to "Rust $l.txt") } }

if (-not $NoSetup) {
    $iscc = "$env:LOCALAPPDATA\Programs\Inno Setup 6\ISCC.exe", "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe", "$env:ProgramFiles\Inno Setup 6\ISCC.exe" | Where-Object { Test-Path $_ } | Select-Object -First 1
    if ($iscc) { & $iscc /Q (Join-Path $root "setup\Fotarka.iss"); Test-Last "The setup" } else { Write-Warning "Inno Setup 6 was not found: no setup was made." }
}
"Ready: $out"
