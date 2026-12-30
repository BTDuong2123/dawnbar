# Draws the logo: a light above a bar, on a dark tile. Writes the icon of the program and the pictures for the Store.
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Drawing
$root = Split-Path $PSScriptRoot

function New-RoundPath([float]$x, [float]$y, [float]$w, [float]$h, [float]$r) {
    $p = New-Object Drawing.Drawing2D.GraphicsPath
    $d = 2 * [Math]::Min($r, [Math]::Min($w, $h) / 2)
    $p.AddArc($x, $y, $d, $d, 180, 90); $p.AddArc($x + $w - $d, $y, $d, $d, 270, 90)
    $p.AddArc($x + $w - $d, $y + $h - $d, $d, $d, 0, 90); $p.AddArc($x, $y + $h - $d, $d, $d, 90, 90)
    $p.CloseFigure()
    $p
}
function New-Logo([int]$n) {
    # Drawn larger and scaled down, so that small sizes are clean.
    $k = if ($n -lt 256) { 4 } else { 2 }
    $s = [float]($n * $k)
    $big = New-Object Drawing.Bitmap ([int]$s), ([int]$s)
    $g = [Drawing.Graphics]::FromImage($big)
    $g.SmoothingMode = 'AntiAlias'
    $tile = New-RoundPath 0 0 $s $s ($s * 0.23)
    $whole = New-Object Drawing.RectangleF 0, 0, $s, $s
    $ground = New-Object Drawing.Drawing2D.LinearGradientBrush $whole, ([Drawing.Color]::FromArgb(27, 34, 66)), ([Drawing.Color]::FromArgb(12, 14, 30)), 90
    $g.FillPath($ground, $tile)
    $g.SetClip($tile)
    # The light, and what it lights up.
    $cx = $s * 0.5; $cy = $s * 0.37
    $glow = New-Object Drawing.Drawing2D.GraphicsPath
    $glow.AddEllipse($cx - $s * 0.42, $cy - $s * 0.42, $s * 0.84, $s * 0.84)
    $halo = New-Object Drawing.Drawing2D.PathGradientBrush $glow
    $halo.CenterColor = [Drawing.Color]::FromArgb(150, 255, 190, 92)
    $halo.SurroundColors = @([Drawing.Color]::FromArgb(0, 255, 190, 92))
    $g.FillPath($halo, $glow)
    $r = $s * 0.125
    $light = New-Object Drawing.RectangleF ($cx - $r), ($cy - $r), (2 * $r), (2 * $r)
    $sun = New-Object Drawing.Drawing2D.LinearGradientBrush $light, ([Drawing.Color]::FromArgb(255, 236, 190)), ([Drawing.Color]::FromArgb(255, 178, 74)), 90
    $g.FillEllipse($sun, $light)
    $side = New-Object Drawing.SolidBrush ([Drawing.Color]::FromArgb(255, 205, 128))
    foreach ($x in 0.26, 0.74) { $g.FillEllipse($side, [float]($s * ($x - 0.05)), [float]($s * 0.43), [float]($s * 0.10), [float]($s * 0.10)) }
    $bar = New-Object Drawing.RectangleF ($s * 0.17), ($s * 0.62), ($s * 0.66), ($s * 0.17)
    $shine = New-Object Drawing.Drawing2D.LinearGradientBrush $bar, ([Drawing.Color]::FromArgb(143, 178, 255)), ([Drawing.Color]::FromArgb(111, 125, 246)), 0
    $g.FillPath($shine, (New-RoundPath $bar.X $bar.Y $bar.Width $bar.Height ($bar.Height / 2)))
    $g.Dispose()
    $out = New-Object Drawing.Bitmap $n, $n
    $g = [Drawing.Graphics]::FromImage($out)
    $g.InterpolationMode = 'HighQualityBicubic'; $g.PixelOffsetMode = 'HighQuality'
    $g.DrawImage($big, 0, 0, $n, $n)
    $g.Dispose(); $big.Dispose()
    $out
}
$sizes = 16, 20, 24, 32, 40, 48, 64, 128, 256
$pngs = foreach ($n in $sizes) {
    $b = New-Logo $n; $m = New-Object IO.MemoryStream
    $b.Save($m, [Drawing.Imaging.ImageFormat]::Png); $b.Dispose()
    , $m.ToArray()
}
$ico = New-Object IO.MemoryStream; $w = New-Object IO.BinaryWriter $ico
$w.Write([uint16]0); $w.Write([uint16]1); $w.Write([uint16]$sizes.Count)
$at = 6 + 16 * $sizes.Count
for ($i = 0; $i -lt $sizes.Count; $i++) {
    $e = [byte]($sizes[$i] % 256)
    $w.Write($e); $w.Write($e); $w.Write([uint16]0); $w.Write([uint16]1); $w.Write([uint16]32)
    $w.Write([uint32]$pngs[$i].Length); $w.Write([uint32]$at); $at += $pngs[$i].Length
}
foreach ($x in $pngs) { $w.Write([byte[]]$x) }
[IO.File]::WriteAllBytes((Join-Path $root 'crates\shell\res\dawnbar.ico'), $ico.ToArray())
New-Item -ItemType Directory -Force (Join-Path $PSScriptRoot 'images') | Out-Null
foreach ($n in 300, 1080) { $b = New-Logo $n; $b.Save((Join-Path $PSScriptRoot "images\logo-$n.png"), [Drawing.Imaging.ImageFormat]::Png); $b.Dispose() }
"icon $($ico.Length) bytes"
