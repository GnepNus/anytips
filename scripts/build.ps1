$ErrorActionPreference = "Stop"
. (Join-Path $PSScriptRoot "env.ps1")

npm.cmd run build
npx.cmd tauri build --no-bundle

