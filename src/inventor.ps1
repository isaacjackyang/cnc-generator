# Run with Windows PowerShell 5.1 on an Inventor workstation.
$ErrorActionPreference = 'Stop'
[Console]::OutputEncoding = New-Object System.Text.UTF8Encoding($false)
$recipe = Get-Content -LiteralPath (Join-Path $PSScriptRoot 'assembly.json') -Raw -Encoding UTF8 | ConvertFrom-Json
$dst = Join-Path $PSScriptRoot 'Native'
if (Test-Path -LiteralPath $dst) { throw 'Native already exists. Move that folder or use a new revision.' }
try { $app = [Runtime.InteropServices.Marshal]::GetActiveObject('Inventor.Application') }
catch { $app = New-Object -ComObject Inventor.Application; $app.Visible = $true }
$geo = $app.TransientGeometry
$old = $app.SilentOperation
$asmDoc = $null
try {
    $app.SilentOperation = $true
    $null = New-Item -ItemType Directory -Path $dst
    $asmDoc = $app.Documents.Add(12291, $app.FileManager.GetTemplateFile(12291), $false)
    $occ = $asmDoc.ComponentDefinition.Occurrences
    $count = 0
    foreach ($row in $recipe.parts) {
        if ($row.id -notmatch '^P[0-9]{4,}$') { throw 'Invalid component number' }
        $ipt = Join-Path $dst ($row.id + '.ipt')
        $doc = $app.Documents.Open((Join-Path $PSScriptRoot ($row.id + '.stp')), $false)
        try {
            if ($doc.DocumentType -ne 12290 -or $doc.ComponentDefinition.SurfaceBodies.Count -lt 1) {
                throw ('Expected a solid component for ' + $row.id)
            }
            $doc.DisplayName = $row.name
            $doc.SaveAs($ipt, $false)
        } finally { $doc.Close($true) }
        foreach ($pose in $row.poses) {
            $p = $pose.origin_mm
            $o = $geo.CreatePoint(($p[0] / 10.0), ($p[1] / 10.0), ($p[2] / 10.0))
            $x = $geo.CreateVector($pose.x[0], $pose.x[1], $pose.x[2])
            $y = $geo.CreateVector($pose.y[0], $pose.y[1], $pose.y[2])
            $z = $geo.CreateVector($pose.z[0], $pose.z[1], $pose.z[2])
            $mat = $geo.CreateMatrix()
            $mat.SetCoordinateSystem($o, $x, $y, $z)
            $instance = $occ.Add($ipt, $mat)
            $instance.Grounded = $true
            $count++
        }
        Write-Output ("{0}  {1}" -f $row.id, $row.name)
    }
    if ($occ.Count -ne $recipe.instances -or $count -ne $recipe.instances) { throw 'Occurrence count mismatch' }
    $asmDoc.Update()
    $out = Join-Path $dst 'CNC.iam'
    $asmDoc.SaveAs($out, $false)
    Write-Output ("{0} instances in {1}" -f $count,$out)
} finally {
    try { if ($null -ne $asmDoc) { $asmDoc.Close($true) } }
    finally { $app.SilentOperation = $old }
}
