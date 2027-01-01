param(
  [string]$Action = "dump",
  [string]$Name = "",
  [string]$Role = "",
  [int]$Depth = 8,
  [int]$TargetPid = 0
)
Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes
$AE = [System.Windows.Automation.AutomationElement]
$TS = [System.Windows.Automation.TreeScope]
$CT = [System.Windows.Automation.ControlType]

if ($TargetPid -eq 0) {
  $p = Get-Process nextcraft-launcher -ErrorAction SilentlyContinue | Select-Object -First 1
  if (-not $p) { Write-Output "NO PROCESS"; exit 1 }
  $TargetPid = $p.Id
}
$root = $AE::RootElement
$cond = New-Object System.Windows.Automation.PropertyCondition($AE::ProcessIdProperty, $TargetPid)
$win = $root.FindFirst($TS::Children, $cond)
if (-not $win) { Write-Output "NO WINDOW pid=$TargetPid"; exit 1 }

function Show-Tree($el, $d) {
  if ($d -gt $Depth) { return }
  $ct = $el.Current.ControlType.ProgrammaticName -replace 'ControlType\.',''
  $n = $el.Current.Name
  if ($n.Length -gt 80) { $n = $n.Substring(0,80) }
  try { $r = $el.Current.BoundingRectangle } catch { $r = $null }
  $pos = "@?"
  if ($r -and -not $r.IsEmpty) { $pos = "@{0},{1} {2}x{3}" -f $r.X,$r.Y,$r.Width,$r.Height }
  Write-Output ("{0}{1} '{2}' {3}" -f ('  ' * $d), $ct, $n, $pos)
  $kids = $el.FindAll($TS::Children, [System.Windows.Automation.Condition]::TrueCondition)
  foreach ($k in $kids) { Show-Tree $k ($d+1) }
}

function Find-ByName($el, $target, $roleFilter) {
  if ($el.Current.Name -eq $target -and ($roleFilter -eq "" -or $el.Current.ControlType.ProgrammaticName -match $roleFilter)) { return $el }
  $kids = $el.FindAll($TS::Children, [System.Windows.Automation.Condition]::TrueCondition)
  foreach ($k in $kids) {
    $f = Find-ByName $k $target $roleFilter
    if ($f) { return $f }
  }
  return $null
}

switch ($Action) {
  "dump" { Show-Tree $win 0 }
  "click" {
    $el = Find-ByName $win $Name $Role
    if (-not $el) { Write-Output "NOT FOUND: $Name"; exit 2 }
    try {
      $ip = $el.GetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern)
      $ip.Invoke()
      Write-Output "INVOKED: $Name"
    } catch {
      try {
        $lp = $el.GetCurrentPattern([System.Windows.Automation.LegacyIAccessiblePattern]::Pattern)
        $lp.DoDefaultAction()
        Write-Output "DO-DEFAULT: $Name"
      } catch {
        # fallback: click center via cursor
        $r = $el.Current.BoundingRectangle
        Add-Type -AssemblyName System.Windows.Forms
        [System.Windows.Forms.Cursor]::Position = New-Object System.Drawing.Point([int]($r.X+$r.Width/2),[int]($r.Y+$r.Height/2))
        Start-Sleep -m 80
        Add-Type -MemberDefinition '[DllImport("user32.dll")] public static extern void mouse_event(int f,int x,int y,int d,int e);' -Name U32 -Namespace W
        [W.U32]::mouse_event(0x0002,0,0,0,0); [W.U32]::mouse_event(0x0004,0,0,0,0)
        Write-Output "MOUSE-CLICK: $Name"
      }
    }
  }
  "setvalue" {
    $el = Find-ByName $win $Name $Role
    if (-not $el) { Write-Output "NOT FOUND: $Name"; exit 2 }
    $vp = $el.GetCurrentPattern([System.Windows.Automation.ValuePattern]::Pattern)
    $vp.SetValue($env:UIA_VALUE)
    Write-Output "SET: $Name"
  }
}
