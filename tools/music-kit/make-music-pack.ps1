# Makes my-music.ssdpack from the audio files in tracks\ (see README.txt).
# Runs on Windows PowerShell 5.1 and later. Nothing is installed and no admin rights are needed.
$ErrorActionPreference = 'Stop'

$themes = 'title', 'recap', 'story', 'field', 'battle', 'boss', 'tension', 'menace', 'hype', 'sad', 'victory', 'cell', 'room', 'games', 'awakening'
$formats = '.ogg', '.mp3', '.wav', '.flac', '.m4a', '.opus'
$here = $PSScriptRoot
$tracks = Join-Path $here 'tracks'
$output = Join-Path $here 'my-music.ssdpack'
$invariant = [System.Globalization.CultureInfo]::InvariantCulture

function Stop-Kit([string]$Message) {
    Write-Host ''
    Write-Host "ERROR: $Message" -ForegroundColor Red
    Write-Host 'No pack was written.'
    exit 1
}

# 'vorbis' (mono or stereo, usable as it is) or 'other'
function Get-OggKind([string]$Path) {
    $stream = [System.IO.File]::OpenRead($Path)
    try {
        $head = New-Object byte[] 320
        $read = $stream.Read($head, 0, $head.Length)
    }
    finally { $stream.Dispose() }
    if ($read -lt 28 -or [System.Text.Encoding]::ASCII.GetString($head, 0, 4) -cne 'OggS') { return 'other' }
    $start = 27 + $head[26]
    if ($read -lt $start + 12 -or $head[$start] -ne 1) { return 'other' }
    if ([System.Text.Encoding]::ASCII.GetString($head, $start + 1, 6) -cne 'vorbis') { return 'other' }
    if ($head[$start + 11] -gt 2) { return 'other' }
    return 'vorbis'
}

function Find-Ffmpeg {
    $local = Join-Path $here 'ffmpeg.exe'
    if (Test-Path -LiteralPath $local) { return $local }
    $found = Get-Command ffmpeg -CommandType Application -ErrorAction SilentlyContinue | Select-Object -First 1
    if ($found) { return $found.Source }
    return $null
}

# A number of loops.txt, or $null for '-'. A comma is read as the decimal point.
function Read-Number([string]$Word, [double]$Max, [string]$Where) {
    if ($Word -eq '-') { return $null }
    $value = 0.0
    $style = [System.Globalization.NumberStyles]::AllowDecimalPoint
    if (-not [double]::TryParse($Word.Replace(',', '.'), $style, $invariant, [ref]$value) -or $value -gt $Max) {
        Stop-Kit "${Where}: '$Word' is not a number from 0 to $Max (or -)."
    }
    return $value
}

if (-not (Test-Path -LiteralPath $tracks -PathType Container)) { Stop-Kit "There is no 'tracks' folder next to this script." }

$chosen = @{}
foreach ($file in Get-ChildItem -LiteralPath $tracks -File) {
    $extension = $file.Extension.ToLowerInvariant()
    if ($file.Name.StartsWith('.') -or $extension -eq '.txt' -or $extension -eq '.ini') { continue }
    if ($formats -notcontains $extension) {
        Write-Host "Skipped $($file.Name): not one of $($formats -join ' ')"
        continue
    }
    $theme = $file.BaseName.ToLowerInvariant()
    if ($themes -notcontains $theme) {
        Stop-Kit "'$($file.Name)' is not named after a theme. The themes are: $($themes -join ', ')."
    }
    if ($chosen.ContainsKey($theme)) {
        Stop-Kit "Two files for the theme '$theme': $($chosen[$theme].Name) and $($file.Name). Keep one."
    }
    $chosen[$theme] = $file
}
if ($chosen.Count -eq 0) { Stop-Kit "No audio files in the 'tracks' folder (see README.txt)." }

$loops = @{}
$loopFile = Join-Path $here 'loops.txt'
if (Test-Path -LiteralPath $loopFile) {
    $number = 0
    foreach ($line in Get-Content -LiteralPath $loopFile) {
        $number++
        $words = @($line.Trim() -split '\s+' | Where-Object { $_ })
        if ($words.Count -eq 0 -or $words[0].StartsWith('#')) { continue }
        $where = "loops.txt line $number"
        $theme = $words[0].ToLowerInvariant()
        if ($themes -notcontains $theme) { Stop-Kit "${where}: no theme '$theme'. The themes are: $($themes -join ', ')." }
        if ($words.Count -gt 4) { Stop-Kit "${where}: write 'theme start end volume'." }
        if ($loops.ContainsKey($theme)) { Stop-Kit "${where}: '$theme' is listed twice." }
        while ($words.Count -lt 4) { $words += '-' }
        $start = Read-Number $words[1] 3600 $where
        $end = Read-Number $words[2] 3600 $where
        $volume = Read-Number $words[3] 200 $where
        $from = 0.0
        if ($null -ne $start) { $from = $start }
        if ($null -ne $end -and $end -le $from) { Stop-Kit "${where}: the end must be after the start." }
        if ($null -ne $volume -and $volume -ne [math]::Floor($volume)) { Stop-Kit "${where}: the volume is a whole number." }
        $loops[$theme] = @{ start = $start; end = $end; volume = $volume }
        if (-not $chosen.ContainsKey($theme)) { Write-Host "Note: ${where} names '$theme', which has no file in tracks." }
    }
}

$work = Join-Path ([System.IO.Path]::GetTempPath()) ('music-kit-' + [guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $work | Out-Null
try {
    $ffmpeg = Find-Ffmpeg
    $names = @($themes | Where-Object { $chosen.ContainsKey($_) })
    foreach ($theme in $names) {
        $file = $chosen[$theme]
        $ogg = Join-Path $work "$theme.ogg"
        if ($file.Extension -eq '.ogg' -and (Get-OggKind $file.FullName) -eq 'vorbis') {
            Write-Host "$theme  <-  $($file.Name)"
            Copy-Item -LiteralPath $file.FullName -Destination $ogg
            continue
        }
        if (-not $ffmpeg) {
            Stop-Kit "$($file.Name) must be converted to Ogg Vorbis, and ffmpeg was not found. Get it from https://ffmpeg.org/download.html and put ffmpeg.exe next to this script (or use Ogg Vorbis files)."
        }
        Write-Host "$theme  <-  $($file.Name) (converting)"
        & $ffmpeg -nostdin -hide_banner -loglevel error -y -i $file.FullName -map '0:a:0' -map_metadata -1 -ac 2 -c:a libvorbis -q:a 5 $ogg
        if ($LASTEXITCODE -ne 0 -or -not (Test-Path -LiteralPath $ogg)) { Stop-Kit "ffmpeg could not convert $($file.Name)." }
    }

    # A new version at every build, so the game takes the new files when the pack is installed again
    $seconds = [int64][math]::Floor(([DateTime]::UtcNow - [DateTime]'1970-01-01').TotalSeconds)
    $day = [math]::Floor($seconds / 86400)
    $version = '1.{0}.{1}' -f ($day - 18262), [math]::Floor(($seconds - $day * 86400) / 2)

    $toml = New-Object System.Text.StringBuilder
    [void]$toml.Append("[pack]`nid = `"my.music`"`nname = `"My music`"`nversion = `"$version`"`ngame = `"A8CF4F2A`"`n")
    foreach ($theme in $names) {
        [void]$toml.Append("`n[[track]]`ntheme = `"$theme`"`nfile = `"$theme.ogg`"`n")
        if ($loops.ContainsKey($theme)) {
            $loop = $loops[$theme]
            if ($null -ne $loop.start) { [void]$toml.Append('loop_start = ' + $loop.start.ToString('0.###', $invariant) + "`n") }
            if ($null -ne $loop.end) { [void]$toml.Append('loop_end = ' + $loop.end.ToString('0.###', $invariant) + "`n") }
            if ($null -ne $loop.volume) { [void]$toml.Append('volume = ' + [int]$loop.volume + "`n") }
        }
    }
    $manifest = Join-Path $work 'pack.toml'
    [System.IO.File]::WriteAllText($manifest, $toml.ToString(), (New-Object System.Text.UTF8Encoding($false)))

    Add-Type -AssemblyName System.IO.Compression
    Add-Type -AssemblyName System.IO.Compression.FileSystem
    $zipped = Join-Path $work 'pack.zip'
    $zip = [System.IO.Compression.ZipFile]::Open($zipped, [System.IO.Compression.ZipArchiveMode]::Create)
    try {
        [void][System.IO.Compression.ZipFileExtensions]::CreateEntryFromFile($zip, $manifest, 'pack.toml')
        foreach ($theme in $names) {
            [void][System.IO.Compression.ZipFileExtensions]::CreateEntryFromFile(
                $zip, (Join-Path $work "$theme.ogg"), "$theme.ogg", [System.IO.Compression.CompressionLevel]::NoCompression)
        }
    }
    finally { $zip.Dispose() }
    Move-Item -LiteralPath $zipped -Destination $output -Force
}
finally {
    Remove-Item -LiteralPath $work -Recurse -Force -ErrorAction SilentlyContinue
}

Write-Host ''
Write-Host "Done: $output ($($names.Count) theme(s))"
Write-Host 'Install it from the game: Data packs (Y on the title) > Install a pack...'
exit 0
