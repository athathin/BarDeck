# Draws the pictures of the README with what build.ps1 has built: BarDeck paints its views with made-up data, and they are put on a wallpaper made here.
param([string]$Root = (Join-Path $PSScriptRoot '..'), [string]$Exe = (Join-Path $PSScriptRoot '..\target\dist\release\bardeck.exe'))
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Drawing
$tmp = Join-Path ([IO.Path]::GetTempPath()) "bardeck-pictures-$PID"
$null = New-Item -ItemType Directory $tmp
$env:BARDECK_HOME = $tmp   # nothing of the settings of whoever runs this

function New-Wall([int]$w, [int]$h, [string]$base, $glows) {
  $b = New-Object Drawing.Bitmap $w, $h
  $g = [Drawing.Graphics]::FromImage($b)
  $g.Clear([Drawing.ColorTranslator]::FromHtml($base))
  foreach ($q in $glows) {
    $r = $q[2] * $w; $x = $q[0] * $w; $y = $q[1] * $h; $c = [Drawing.ColorTranslator]::FromHtml($q[3])
    $p = New-Object Drawing.Drawing2D.GraphicsPath
    $p.AddEllipse([float]($x - $r), [float]($y - $r), [float]($r * 2), [float]($r * 2))
    $f = New-Object Drawing.Drawing2D.PathGradientBrush $p
    $f.CenterColor = [Drawing.Color]::FromArgb(230, $c); $f.SurroundColors = @([Drawing.Color]::FromArgb(0, $c))
    $f.SetSigmaBellShape(1)
    $g.FillPath($f, $p)
  }
  $g.Dispose(); $b
}
# A view with the middle of its lower edge at (x, y), over the part of the wallpaper that is behind it.
function Add-View($wall, [string]$view, [int]$x, [int]$y, [string[]]$with) {
  $png = Join-Path $tmp 'v.png'; $part = Join-Path $tmp 'w.png'
  & $Exe --render $view $png @with | Out-Null
  $i = [Drawing.Image]::FromFile($png); $w = $i.Width; $h = $i.Height; $i.Dispose()
  $to = New-Object Drawing.Rectangle ($x - [int]($w / 2)), ($y - $h), $w, $h
  $c = New-Object Drawing.Bitmap $w, $h
  $g = [Drawing.Graphics]::FromImage($c); $g.DrawImage($wall, (New-Object Drawing.Rectangle 0, 0, $w, $h), $to, 'Pixel'); $g.Dispose()
  $c.Save($part); $c.Dispose()
  & $Exe --render $view $png "wall=$part" @with | Out-Null
  $i = [Drawing.Image]::FromFile($png)
  $g = [Drawing.Graphics]::FromImage($wall); $g.DrawImage($i, $to); $g.Dispose(); $i.Dispose()
}
function Save-Jpeg($b, [string]$name) {
  $q = New-Object Drawing.Imaging.EncoderParameters 1
  $q.Param[0] = New-Object Drawing.Imaging.EncoderParameter ([Drawing.Imaging.Encoder]::Quality), ([long]92)
  $b.Save((Join-Path $Root "docs\images\$name.jpg"), ([Drawing.Imaging.ImageCodecInfo]::GetImageEncoders() | Where-Object MimeType -eq 'image/jpeg'), $q)
  $b.Dispose()
}

$night = @(@(0.1, 0.1, 0.5, '#1E4C9A'), @(0.95, 0.15, 0.45, '#6A48D8'), @(0.6, 1.0, 0.45, '#4A2E8A'), @(0.25, 1.0, 0.3, '#12707A'))
$day = @(@(0.1, 0.1, 0.5, '#BFD8FF'), @(0.95, 0.15, 0.45, '#CDBFFF'), @(0.6, 1.0, 0.45, '#E3CCF5'), @(0.25, 1.0, 0.3, '#BFEBE4'))
$dark = 'accent=#7c5cff'; $light = @('light', 'accent=#7c5cff')   # the purple of the Deck apps

$b = New-Wall 2400 1040 '#0D1020' $night
Add-View $b 'quick' 270 950 @($dark); Add-View $b 'home' 780 950 @($dark); Add-View $b 'calendar' 1290 950 @($dark); Add-View $b 'start' 1950 950 @($dark); Add-View $b 'bar' 1200 1040 @($dark)
Save-Jpeg $b 'dark'
$b = New-Wall 1920 1040 '#EEF0F6' $day
Add-View $b 'weather' 280 950 $light; Add-View $b 'home' 810 950 $light; Add-View $b 'start' 1480 950 $light; Add-View $b 'bar' 960 1040 $light
Save-Jpeg $b 'light'
$b = New-Wall 1500 694 '#0D1020' $night
Add-View $b 'clips' 470 690 @($dark); Add-View $b 'colour' 1190 690 @($dark)
Save-Jpeg $b 'clipboard'

$b = New-Wall 1920 400 '#0D1020' $night
Add-View $b 'bar' 960 400 @($dark)
$g = [Drawing.Graphics]::FromImage($b)
$g.SmoothingMode = 'AntiAlias'; $g.InterpolationMode = 'HighQualityBicubic'; $g.TextRenderingHint = 'AntiAlias'
$font = New-Object Drawing.Font 'Segoe UI Semibold', 104, ([Drawing.FontStyle]::Regular), ([Drawing.GraphicsUnit]::Pixel)
$wide = $g.MeasureString('BarDeck', $font).Width + 170; $x = (1920 - $wide) / 2
$i = [Drawing.Image]::FromFile((Resolve-Path (Join-Path $Root 'docs\icon.png')))
$g.DrawImage($i, [float]$x, [float]90, [float]150, [float]150); $i.Dispose()
$g.DrawString('BarDeck', $font, [Drawing.Brushes]::White, [float]($x + 170), [float]92)
$g.Dispose()
Save-Jpeg $b 'banner'
Remove-Item -Recurse -Force $tmp
