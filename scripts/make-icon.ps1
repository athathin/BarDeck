# Draws BarDeck's icon (an orange tile with a panel over a floating bar) as docs/icon.png and crates/shell/res/bardeck.ico.
param([string]$Root = (Join-Path $PSScriptRoot '..'))
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Drawing

function New-RoundRect([float]$x, [float]$y, [float]$w, [float]$h, [float]$r) {
  $p = New-Object Drawing.Drawing2D.GraphicsPath
  $d = $r * 2
  $p.AddArc($x, $y, $d, $d, 180, 90); $p.AddArc($x + $w - $d, $y, $d, $d, 270, 90)
  $p.AddArc($x + $w - $d, $y + $h - $d, $d, $d, 0, 90); $p.AddArc($x, $y + $h - $d, $d, $d, 90, 90)
  $p.CloseFigure(); $p
}
function New-Frame([int]$s) {
  $bmp = New-Object Drawing.Bitmap $s, $s
  $g = [Drawing.Graphics]::FromImage($bmp)
  $g.SmoothingMode = 'AntiAlias'; $g.Clear([Drawing.Color]::Transparent)
  $f = $s / 256.0
  $top = [Drawing.Color]::FromArgb(255, 0xFF, 0xA9, 0x4D); $low = [Drawing.Color]::FromArgb(255, 0xEE, 0x5A, 0x36)
  $grad = New-Object Drawing.Drawing2D.LinearGradientBrush (New-Object Drawing.PointF 0, 0), (New-Object Drawing.PointF 0, ([float]$s)), $top, $low
  $g.FillPath($grad, (New-RoundRect (8 * $f) (8 * $f) (240 * $f) (240 * $f) (52 * $f)))
  $white = New-Object Drawing.SolidBrush ([Drawing.Color]::White)
  $glass = New-Object Drawing.SolidBrush ([Drawing.Color]::FromArgb(130, 255, 255, 255))
  # The panel, and the bar it came out of. Small icons have no room for more.
  $g.FillPath($glass, (New-RoundRect (76 * $f) (52 * $f) (104 * $f) (84 * $f) (22 * $f)))
  $g.FillPath($white, (New-RoundRect (36 * $f) (152 * $f) (184 * $f) (52 * $f) (26 * $f)))
  if ($s -ge 32) {
    $g.FillPath($white, (New-RoundRect (92 * $f) (70 * $f) (72 * $f) (13 * $f) (6 * $f)))
    $g.FillPath($white, (New-RoundRect (92 * $f) (95 * $f) (44 * $f) (13 * $f) (6 * $f)))
    $dot = New-Object Drawing.SolidBrush $low
    foreach ($x in 72, 116, 160) { $g.FillEllipse($dot, [float]($x * $f), [float]((178 - 12) * $f), [float](24 * $f), [float](24 * $f)) }
  }
  $g.Dispose(); $bmp
}

(New-Frame 256).Save((Join-Path $Root 'docs\icon.png'), [Drawing.Imaging.ImageFormat]::Png)
$sizes = 16, 20, 24, 32, 40, 48, 64, 128, 256
$pngs = foreach ($s in $sizes) { $ms = New-Object IO.MemoryStream; (New-Frame $s).Save($ms, [Drawing.Imaging.ImageFormat]::Png); , $ms.ToArray() }
$w = New-Object IO.BinaryWriter ([IO.File]::Create((Join-Path $Root 'crates\shell\res\bardeck.ico')))
$w.Write([uint16]0); $w.Write([uint16]1); $w.Write([uint16]$sizes.Count)
$at = 6 + 16 * $sizes.Count
for ($i = 0; $i -lt $sizes.Count; $i++) {
  $d = $sizes[$i] % 256
  $w.Write([byte]$d); $w.Write([byte]$d); $w.Write([uint16]0); $w.Write([uint16]1); $w.Write([uint16]32)
  $w.Write([uint32]$pngs[$i].Length); $w.Write([uint32]$at); $at += $pngs[$i].Length
}
foreach ($p in $pngs) { $w.Write($p) }
$w.Close()
