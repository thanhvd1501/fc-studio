$ErrorActionPreference = 'Stop'

# pnpm can pass PowerShell 7's module paths to powershell.exe (Windows PowerShell).
# Use the executing shell's built-in modules, not paths inherited via Node/cmd.
$env:PSModulePath = [IO.Path]::Combine($PSHOME, 'Modules')
$stage = Join-Path $PSScriptRoot 'src-tauri/binaries'
$cache = Join-Path $PSScriptRoot '../../.tools'
New-Item -ItemType Directory -Force -Path $stage,$cache | Out-Null
function Install-NativeLibrary($package,$version,$hash,$entry,$license) {
    $file = "$package.$version"
    $zip = Join-Path $cache "$file.zip"
    if (Test-Path -LiteralPath $zip -PathType Leaf) {
        # Even local or restored packages must pass the pinned checksum.
        if ((Get-FileHash -LiteralPath $zip -Algorithm SHA256).Hash -ne $hash) { throw "Invalid SHA-256 for $file" }
    } else {
        # Windows PowerShell 5.1 progress reporting slows large binary downloads.
        # Never promote a partial or unverified response to the shared cache.
        $url = "https://api.nuget.org/v3-flatcontainer/$package/$version/$file.nupkg"
        $part = Join-Path $cache ([IO.Path]::GetRandomFileName())
        $curl = Join-Path $env:SystemRoot 'System32\curl.exe'
        try {
            if (Test-Path -LiteralPath $curl -PathType Leaf) {
                & $curl -fLsS --retry 3 --proto '=https' --proto-redir '=https' -o $part $url
                if ($LASTEXITCODE) { throw "Download failed: $file" }
            } else {
                $ProgressPreference = 'SilentlyContinue'
                Invoke-WebRequest -UseBasicParsing $url -OutFile $part
            }
            if ((Get-FileHash -LiteralPath $part -Algorithm SHA256).Hash -ne $hash) { throw "Invalid SHA-256 for $file" }
            [IO.File]::Move($part, $zip)
        } finally {
            if (Test-Path -LiteralPath $part) { Remove-Item -LiteralPath $part -Force }
        }
    }
    tar.exe -xf $zip -C $cache $entry $license
    if ($LASTEXITCODE) { throw "Cannot extract $file" }
    Copy-Item (Join-Path $cache $entry) $stage -Force
    Copy-Item (Join-Path $cache $license) (Join-Path $stage "$package.txt") -Force
}
Install-NativeLibrary microsoft.ml.onnxruntime.directml 1.24.4 57E9F11B73437BEF7A309496135D4C1F96B1A8E9DDBA60013FA27BFC1D788681 runtimes/win-x64/native/onnxruntime.dll LICENSE
Install-NativeLibrary microsoft.ai.directml 1.15.4 4E7CB7DDCE8CF837A7A75DC029209B520CA0101470FCDF275C1F49736A3615B9 bin/x64-win/DirectML.dll LICENSE.txt
$bin = Split-Path (Get-Command ffmpeg.exe).Source
foreach ($name in 'ffmpeg','ffprobe') {
    Copy-Item (Join-Path $bin "$name.exe") (Join-Path $stage "$name-x86_64-pc-windows-msvc.exe") -Force
}
