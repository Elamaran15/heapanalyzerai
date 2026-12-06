# Builds the desktop app and CLI and collects them in target\package\ for copying to another PC.
# Run from anywhere:  powershell -ExecutionPolicy Bypass -File scripts\package.ps1
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot -Parent
$out = Join-Path $root 'target\package'
# Windows can't overwrite a running exe (the open app, or `heapai mcp` started by an MCP client) but can
# rename it, so move running copies aside; the .old-*.exe files in target\release are safe to delete later.
foreach ($name in 'heap-analyzer-ai', 'heapai') {
    $exe = Join-Path $root "target\release\$name.exe"
    if (Test-Path $exe) {
        try { [IO.File]::OpenWrite($exe).Close() }
        catch { Move-Item $exe (Join-Path $root "target\release\$name.old-$([DateTime]::Now.Ticks).exe") }
    }
}

Push-Location (Join-Path $root 'apps\desktop')
try {
    pnpm.cmd install --frozen-lockfile; if ($LASTEXITCODE) { throw 'pnpm install failed' }
    # The Tauri CLI embeds the UI; plain cargo build would not (see CLAUDE.md).
    pnpm.cmd tauri build; if ($LASTEXITCODE) { throw 'tauri build failed' }
} finally { Pop-Location }

cargo build --release -p heapai --manifest-path (Join-Path $root 'Cargo.toml'); if ($LASTEXITCODE) { throw 'heapai build failed' }

Remove-Item $out -Recurse -Force -ErrorAction SilentlyContinue
New-Item -ItemType Directory $out | Out-Null
Copy-Item (Join-Path $root 'target\release\heap-analyzer-ai.exe'), (Join-Path $root 'target\release\heapai.exe') $out
Copy-Item (Join-Path $root 'target\release\bundle\nsis\*-setup.exe') $out
Get-ChildItem $out -File | Get-FileHash -Algorithm SHA256 |
    ForEach-Object { "$($_.Hash.ToLower())  $(Split-Path $_.Path -Leaf)" } |
    Set-Content (Join-Path $out 'SHA256SUMS.txt') -Encoding ascii
Get-ChildItem $out | Format-Table Name, @{n = 'MB'; e = { [math]::Round($_.Length / 1MB, 1) } }
Write-Host "Done: $out"
