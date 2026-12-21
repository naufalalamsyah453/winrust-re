# A daily, interactive, least-privilege task. Data never enters command text.
$fields = $env:WR_KEY.Split('|')
$name,$clock,$program = $fields[0..2]
$marker = 'WinRust daily application v1'
$me = [Security.Principal.WindowsIdentity]::GetCurrent()
if ($name -notmatch '^WinRust-[a-zA-Z0-9 _.-]{1,60}$' -or $fields.Count -notin @(3,5)) { throw 'Invalid task' }
function readDaily {
    $task = one @(Get-ScheduledTask -TaskPath '\' -TaskName $name)
    $a = one @($task.Actions)
    $t = one @($task.Triggers)
    if ($task.TaskName -cne $name -or $task.Description -cne $marker -or
        $task.Principal.UserId -notin @($me.Name,$me.User.Value) -or
        [string]$task.Principal.LogonType -ne 'Interactive' -or
        [string]$task.Principal.RunLevel -ne 'Limited' -or
        [string]$task.State -ne 'Disabled' -or
        $a.CimClass.CimClassName -ne 'MSFT_TaskExecAction' -or $a.Arguments -or $a.WorkingDirectory -or
        $t.CimClass.CimClassName -ne 'MSFT_TaskDailyTrigger' -or $t.DaysInterval -ne 1 -or
        $t.EndBoundary -or $t.Repetition.Interval -or !$t.Enabled) { throw 'Unsupported task' }
    $task
}
function matchesDaily($task,$at,$exe) {
    $actual = ([datetime]$task.Triggers[0].StartBoundary).ToString('HH:mm')
    if ($actual -ne $at -or $task.Actions[0].Execute -cne $exe) { throw 'Unexpected task state' }
}
$time = [datetime]::ParseExact($clock,'HH:mm',[Globalization.CultureInfo]::InvariantCulture)
if ($time -lt (Get-Date)) { $time = $time.AddDays(1) }
$action = New-ScheduledTaskAction -Execute $program
$trigger = New-ScheduledTaskTrigger -Daily -At $time
if ($fields.Count -eq 3) {
    $principal = New-ScheduledTaskPrincipal -UserId $me.Name -LogonType Interactive -RunLevel Limited
    $settings = New-ScheduledTaskSettingsSet -Disable
    $null = Register-ScheduledTask -TaskPath '\' -TaskName $name -Description $marker -Principal $principal -Settings $settings -Action $action -Trigger $trigger
} else {
    $before = readDaily
    matchesDaily $before $fields[3] $fields[4]
    $null = Set-ScheduledTask -TaskPath '\' -TaskName $name -Action $action -Trigger $trigger
}
matchesDaily (readDaily) $clock $program
row 'Saved' $name 'Disabled' ('\'+$name)
