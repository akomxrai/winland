# Copies the working project into the clean GitHub folder (without build output, node_modules, installers).
# Usage:  powershell -ExecutionPolicy Bypass -File .\scripts\sync-github.ps1
param([string]$Dest = "E:\Projects\WinLand-github")

$src = Split-Path -Parent $PSScriptRoot
if (-not (Test-Path (Join-Path $Dest ".git"))) { throw "No git repository in $Dest" }

robocopy $src $Dest /MIR /XD .git node_modules target dist logs .vscode gen /XF *.exe *.log cleanup.bat /NFL /NDL /NJH /NJS /NP | Out-Null
if ($LASTEXITCODE -ge 8) { throw "robocopy failed (code $LASTEXITCODE)" }

# GitHub Actions workflow lives in a hidden folder: put it in place from the template.
$wf = Join-Path $Dest ".github\workflows"
New-Item -ItemType Directory -Force $wf | Out-Null
Copy-Item (Join-Path $src "scripts\release.yml.template") (Join-Path $wf "release.yml") -Force

Write-Host "Done. Now in ${Dest}:  git status  ->  git add -A  ->  git commit  ->  git push"
