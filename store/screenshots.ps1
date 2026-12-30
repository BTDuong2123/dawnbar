# Makes the pictures for the Store page: the program draws itself with made-up data (--render), in front of a sky of our own.
# Nothing of the computer it runs on is in them. Usage: screenshots.ps1 [-Languages en,vi] [-Only start]
param([string]$Exe = (Join-Path (Split-Path $PSScriptRoot) 'dist\Dawnbar-Setup.exe'), [string[]]$Languages = @('en', 'vi'), [string]$Only)
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Drawing
$W = 1920; $H = 1080
$tmp = Join-Path ([IO.Path]::GetTempPath()) ('dawnbar-shots-' + [guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory $tmp | Out-Null

function New-Canvas([int]$w, [int]$h) {
    $b = New-Object Drawing.Bitmap $w, $h, ([Drawing.Imaging.PixelFormat]::Format32bppArgb)
    $g = [Drawing.Graphics]::FromImage($b); $g.SmoothingMode = 'AntiAlias'; $g.InterpolationMode = 'HighQualityBicubic'
    return $b, $g
}
function Get-Colour([int]$rgb, [int]$a = 255) { [Drawing.Color]::FromArgb($a, ($rgb -shr 16) -band 255, ($rgb -shr 8) -band 255, $rgb -band 255) }

# The sky at dawn, with a few rows of hills.
$sky, $g = New-Canvas $W $H
$all = New-Object Drawing.Rectangle 0, 0, $W, $H
$fill = New-Object Drawing.Drawing2D.LinearGradientBrush (New-Object Drawing.Rectangle -2, -2, ($W + 4), ($H + 4)), (Get-Colour 0x1f2a4d), (Get-Colour 0xf3b27a), 90
$mix = New-Object Drawing.Drawing2D.ColorBlend 5
$mix.Colors = @((Get-Colour 0x1b2547), (Get-Colour 0x3d3f73), (Get-Colour 0x9a5f86), (Get-Colour 0xe58e78), (Get-Colour 0xf6c48c)); $mix.Positions = [single[]]@(0, 0.3, 0.55, 0.75, 1)
$fill.InterpolationColors = $mix; $g.FillRectangle($fill, -2, -2, ($W + 4), ($H + 4))
$sun = New-Object Drawing.Drawing2D.GraphicsPath; $sun.AddEllipse(760, 330, 900, 900)
$glow = New-Object Drawing.Drawing2D.PathGradientBrush $sun; $glow.CenterColor = Get-Colour 0xffe9c0 190; $glow.SurroundColors = @((Get-Colour 0xffd9a0 0)); $g.FillPath($glow, $sun)
$row = 0
foreach ($hill in @(0x8a5a7c, 700, 60, 0.0031), @(0x5d4670, 790, 70, 0.0043), @(0x3a3258, 880, 55, 0.0057), @(0x221f3d, 960, 45, 0.0071)) {
    $p = New-Object 'Collections.Generic.List[Drawing.PointF]'; $p.Add((New-Object Drawing.PointF -12, ($H + 2)))
    for ($x = -12; $x -le $W + 12; $x += 12) {
        $y = $hill[1] + $hill[2] * [math]::Sin($x * $hill[3] + $row * 1.7) + $hill[2] * 0.35 * [math]::Sin($x * $hill[3] * 2.6 + $row)
        $p.Add((New-Object Drawing.PointF $x, $y))
    }
    $p.Add((New-Object Drawing.PointF ($W + 12), ($H + 2))); $g.FillPolygon((New-Object Drawing.SolidBrush (Get-Colour $hill[0])), $p.ToArray()); $row++
}
$g.Dispose()

function Invoke-Render([string[]]$with) {
    $p = Start-Process $Exe -ArgumentList (@('--render') + $with) -PassThru -WindowStyle Hidden
    if (-not $p.WaitForExit(30000)) { $p.Kill(); throw "too long: $with" }
}
# A piece of the sky, for the program to draw in front of.
function Save-Piece([Drawing.Rectangle]$r, [string]$file) { $c = $sky.Clone($r, $sky.PixelFormat); $c.Save($file, [Drawing.Imaging.ImageFormat]::Png); $c.Dispose() }

# Name, what is open, further words for the renderer.
$scenes = @(
    @('1-bar', '', @()),
    @('2-start', 'start', @()),
    @('3-home', 'player', @()),
    @('4-clips', 'clips', @()),
    @('5-quick', 'quick', @()),
    @('6-calendar', 'month', @()),
    @('7-search', 'search', @()),
    @('8-look', 'settings-look', @())
)
# Icons for programs this computer may not have as apps.
$note, $g = New-Canvas 128 128
$g.FillRectangle((New-Object Drawing.SolidBrush (Get-Colour 0xffd166)), 20, 12, 88, 104)
foreach ($y in 36, 56, 76) { $g.FillRectangle((New-Object Drawing.SolidBrush (Get-Colour 0x9a6b1f)), 36, $y, 56, 7) }
$g.Dispose(); $note.Save("$tmp\note.png", [Drawing.Imaging.ImageFormat]::Png); $note.Dispose()
$sys = Join-Path $env:SystemRoot 'System32'
$icons = "'Notes'='$tmp\note.png','Microsoft.WindowsNotepad_8wekyb3d8bbwe!App'='$sys\notepad.exe','Microsoft.Paint_8wekyb3d8bbwe!App'='$sys\mspaint.exe','Microsoft.WindowsTerminal_8wekyb3d8bbwe!App'='$sys\cmd.exe'"
# Larger than on a real screen of that size, to be read on the Store page.
$always = @('accent=#e8927c', 'music', 'scale=1.25', 'screen=1536x864', "set=bar.icons={$icons}", "set=bar.order=['cpu','memory','status','pill','apps']")
foreach ($lang in $Languages) {
    $out = Join-Path $PSScriptRoot "images\$lang"; New-Item -ItemType Directory -Force $out | Out-Null
    foreach ($s in $scenes | Where-Object { -not $Only -or $_[0] -like "*$Only*" }) {
        $with = $always + @($lang) + $s[2]; if ($s[1]) { $with += "open=$($s[1])" }
        $file = Join-Path $tmp "$lang-$($s[0]).png"; $piece = Join-Path $tmp "$lang-$($s[0])-sky.png"
        # Once to learn how much of the screen it takes, once in front of just that part.
        Invoke-Render (@('bar', $file) + $with)
        $i = [Drawing.Image]::FromFile($file); $high = $i.Height; $i.Dispose()
        Save-Piece (New-Object Drawing.Rectangle 0, ($H - $high), $W, $high) $piece
        Invoke-Render (@('bar', $file) + $with + "wall=$piece")
        $b, $g = New-Canvas $W $H; $g.InterpolationMode = 'NearestNeighbor'; $g.PixelOffsetMode = 'Half'; $g.DrawImage($sky, 0, 0, $W, $H)
        $i = [Drawing.Image]::FromFile($file); $g.DrawImage($i, 0, ($H - $high), $W, $high); $i.Dispose(); $g.Dispose()
        $c = $b.Clone($all, [Drawing.Imaging.PixelFormat]::Format24bppRgb); $c.Save((Join-Path $out "$($s[0]).png"), [Drawing.Imaging.ImageFormat]::Png); $c.Dispose(); $b.Dispose()
        "$lang $($s[0]) $high"
    }
}
$sky.Dispose()
Remove-Item $tmp -Recurse
