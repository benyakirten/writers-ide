# Verify a Windows ARM64 executable with no developer tools on the child's PATH.
param(
    [Parameter(Mandatory = $true)]
    [string]$Binary
)

$ErrorActionPreference = 'Stop'
$executable = Get-Item -LiteralPath $Binary
if ($executable.PSIsContainer -or $executable.Extension -ne '.exe') {
    throw 'Expected the path to the Windows trial executable.'
}

$reader = [IO.BinaryReader]::new([IO.File]::OpenRead($executable.FullName))
try {
    if ($reader.ReadUInt16() -ne 0x5a4d) {
        throw 'Expected a Windows PE executable.'
    }
    $reader.BaseStream.Position = 0x3c
    $reader.BaseStream.Position = $reader.ReadUInt32()
    if ($reader.ReadUInt32() -ne 0x4550 -or $reader.ReadUInt16() -ne 0xaa64) {
        throw 'Expected a Windows ARM64 executable.'
    }
} finally {
    $reader.Dispose()
}

function Invoke-TrialPhase($phase, $work) {
    $start = [Diagnostics.ProcessStartInfo]::new($executable.FullName)
    $start.UseShellExecute = $false
    $start.WorkingDirectory = $work
    $start.RedirectStandardInput = $true
    $start.RedirectStandardOutput = $true
    $start.RedirectStandardError = $true
    $start.EnvironmentVariables['PATH'] = Join-Path $work 'no-tools'
    $start.EnvironmentVariables['WIDE_GIT2_PACKAGE_TRIAL_DIR'] = Join-Path $work 'sample'
    $start.EnvironmentVariables['WIDE_GIT2_PACKAGE_TRIAL_PHASE'] = $phase

    $process = [Diagnostics.Process]::Start($start)
    try {
        $process.StandardInput.Close()
        $stdout = $process.StandardOutput.ReadToEndAsync()
        $stderr = $process.StandardError.ReadToEndAsync()
        if (-not $process.WaitForExit(30000)) {
            $process.Kill()
            $process.WaitForExit()
            throw "Trial phase '$phase' timed out."
        }
        $stdoutText = $stdout.GetAwaiter().GetResult()
        $stderrText = $stderr.GetAwaiter().GetResult()
        if ($stderrText) {
            Write-Host $stderrText
        }
        if ($stdoutText) {
            Write-Host $stdoutText.TrimEnd()
        }
        $receipt = "Embedded Git packaging trial: $phase passed."
        if ($process.ExitCode -ne 0 -or $stdoutText.Trim() -ne $receipt) {
            throw "Trial phase '$phase' did not pass (exit $($process.ExitCode))."
        }
    } finally {
        $process.Dispose()
    }
}

$work = Join-Path ([IO.Path]::GetTempPath()) "wide-git2-package-$([guid]::NewGuid())"
New-Item -ItemType Directory -Path $work | Out-Null
try {
    New-Item -ItemType Directory -Path (Join-Path $work 'no-tools') | Out-Null
    Invoke-TrialPhase 'save' $work
    Invoke-TrialPhase 'reopen' $work
} finally {
    Remove-Item -LiteralPath $work -Recurse -Force
}
