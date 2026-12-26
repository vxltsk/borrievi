param(
    [string]$LogName = "bench4",
    [int]$InWorldSeconds = 75
)

Add-Type @"
using System;
using System.Runtime.InteropServices;
public static class WinInput {
    [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr hWnd);
    [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr hWnd, int nCmdShow);
    [DllImport("user32.dll")] public static extern void keybd_event(byte bVk, byte bScan, uint dwFlags, UIntPtr dwExtraInfo);
    public static void PressEnter(IntPtr hwnd) {
        if (hwnd != IntPtr.Zero) {
            ShowWindow(hwnd, 9);
            SetForegroundWindow(hwnd);
        }
        System.Threading.Thread.Sleep(300);
        keybd_event(0x0D, 0x1C, 0, UIntPtr.Zero);
        System.Threading.Thread.Sleep(120);
        keybd_event(0x0D, 0x1C, 2, UIntPtr.Zero);
    }
}
"@

$logDir = "C:\Users\borrie\scarlett-recomp\runtime\logs"
New-Item -ItemType Directory -Force -Path $logDir | Out-Null
$outLog = Join-Path $logDir "$LogName.out"
$errLog = Join-Path $logDir "$LogName.err"
Remove-Item $outLog, $errLog -ErrorAction SilentlyContinue

$p = Start-Process -FilePath "C:\Users\borrie\scarlett-recomp\target\release\scarlett-recomp.exe" `
    -ArgumentList 'run', 'C:\Users\borrie\Downloads\borrie\game_scarlett_master.exe' `
    -RedirectStandardOutput $outLog -RedirectStandardError $errLog -PassThru

$inWorldAt = $null
$lastEnterAt = -999
$startupDrainedAt = $null

for ($sec = 0; $sec -lt 360; $sec++) {
    if ($p.HasExited) {
        Write-Output "Process exited early at ${sec}s with code $($p.ExitCode)"
        break
    }
    Start-Sleep -Seconds 1
    if (Test-Path $errLog) {
        $tail = Get-Content $errLog -Tail 35 -ErrorAction SilentlyContinue | Out-String
        if ($null -eq $startupDrainedAt -and $tail -match "startup queue drained") {
            $startupDrainedAt = $sec
            Write-Output "Startup pipeline queue drained at ${sec}s!"
        }
        # Detect in-world gameplay (>500 draws/frame)
        if ($null -eq $inWorldAt -and $tail -match "(\d+) draws/frame") {
            $draws = [int]$Matches[1]
            if ($draws -ge 500) {
                $inWorldAt = $sec
                Write-Output "Entered playable world at ${sec}s ($draws draws/frame)!"
            }
        }
        # Press Enter only after startup queue drained (+5s) or after 55s if still on menu, retry every 20s until in-world
        $readyForEnter = (($null -ne $startupDrainedAt -and $sec -ge ($startupDrainedAt + 5)) -or $sec -ge 55)
        if ($null -eq $inWorldAt -and $readyForEnter -and ($sec - $lastEnterAt) -ge 20) {
            $eng = Get-Process -Name "scarlett-engine" -ErrorAction SilentlyContinue | Select-Object -First 1
            $hwnd = if ($eng) { $eng.MainWindowHandle } else { [IntPtr]::Zero }
            [WinInput]::PressEnter($hwnd)
            $lastEnterAt = $sec
            Write-Output "Pressed Enter at ${sec}s (hwnd=$hwnd)"
        }
    }
    if ($null -ne $inWorldAt -and ($sec - $inWorldAt) -ge $InWorldSeconds) {
        Write-Output "Completed ${InWorldSeconds}s in-world measurement at ${sec}s."
        break
    }
}

$eng = Get-Process -Name "scarlett-engine" -ErrorAction SilentlyContinue | Select-Object -First 1
if ($eng) {
    $null = $eng.CloseMainWindow()
    Write-Output "Sent WM_CLOSE to scarlett-engine for clean PGO/shutdown flush..."
    for ($w = 0; $w -lt 12; $w++) {
        if ($eng.HasExited) { break }
        Start-Sleep -Seconds 1
    }
}
Get-Process -Name "scarlett-engine","scarlett-recomp" -ErrorAction SilentlyContinue | Stop-Process -Force
Start-Sleep -Seconds 1
Write-Output "=== FPS TELEMETRY ($LogName) ==="
(Select-String -Path $errLog -Pattern "fps,|startup queue drained|host pipeline workers|card memory summary|upscaler:|ERROR|panic" -ErrorAction SilentlyContinue | Select-Object -Last 35 | ForEach-Object { $_.Line }) -join "`n"
