# Fixed script. Rust validates all fields and sends data separately.
$fields = $env:WR_KEY.Split('|')
$id, $title, $direction, $decision, $scope, $transport, $number, $programPath, $localIps, $remoteIps, $svcName = $fields[0..10]
if ($fields.Count -ne $(if ($id) { 21 } else { 11 })) { throw 'Unexpected rule fields' }
if ($svcName -ne 'Any') {
    $installed = one @(Get-Service -Name $svcName)
    if ($installed.Name -ne $svcName) { throw 'Unknown service' }
}
function addressText($values) {
    [string[]]$parts = @($values | ForEach-Object {
        if ($_ -in 'Any','LocalSubnet') { $_ }
        else {
            $tokens = $_ -split '/'
            $hostIp = [System.Net.IPAddress]::Parse($tokens[0])
            $value = $hostIp.ToString()
            if ($tokens.Count -gt 1) {
                $prefix = $tokens[1]
                if ($prefix.Contains('.')) {
                    $mask = ([System.Net.IPAddress]::Parse($prefix).GetAddressBytes() | ForEach-Object {
                        [Convert]::ToString($_,2).PadLeft(8,'0')
                    }) -join ''
                    if ($mask -notmatch '^1+0*$') { throw 'Invalid network mask' }
                    $prefix = $mask.TrimEnd('0').Length
                }
                if ([int]$prefix -ne (8 * $hostIp.GetAddressBytes().Length)) { $value += '/' + $prefix }
            }
            $value
        }
    })
    [array]::Sort($parts, [StringComparer]::Ordinal)
    $parts -join ','
}
function snapshot($identity) {
    $r = one @(Get-NetFirewallRule -PolicyStore PersistentStore -Name $identity)
    if ($r.Name -cne $identity -or [string]$r.Enabled -ne 'False') { throw 'Rule unavailable or enabled' }
    $addr = one @($r | Get-NetFirewallAddressFilter)
    $svc = one @($r | Get-NetFirewallServiceFilter)
    $app = one @($r | Get-NetFirewallApplicationFilter)
    $ports = one @($r | Get-NetFirewallPortFilter)
    $port, $other = $ports.LocalPort, $ports.RemotePort
    if ([string]$r.Direction -eq 'Outbound') { $port, $other = $other, $port }
    if (($other -join ',') -ne 'Any') { throw 'Complex ports' }
    @($r.DisplayName, $r.Direction, $r.Action, $r.Profile, $ports.Protocol, (($port | Sort-Object { [int](($_ -split '-')[0]) }) -join ','), $app.Program,
        (addressText $addr.LocalAddress), (addressText $addr.RemoteAddress), $svc.Service) -join '|'
}
$options = @{
    Direction=$direction
    Action=$decision
    Profile=($scope -split ', ')
    Program=$programPath
    LocalAddress=$localIps.Split(',')
    RemoteAddress=$remoteIps.Split(',')
    Service=$svcName
    Protocol=$transport
    LocalPort='Any'
    RemotePort='Any'
    PolicyStore='PersistentStore'
}
if ($direction -eq 'Inbound') { $options.LocalPort = $number.Split(',') } else { $options.RemotePort = $number.Split(',') }
if ($id -eq '') {
    $id = 'WinRust-' + [guid]::NewGuid().ToString()
    $null = New-NetFirewallRule -Name $id -DisplayName $title -Enabled False @options
} else {
    if ((snapshot $id) -cne ($fields[11..20] -join '|')) { throw 'Rule changed' }
    $null = Set-NetFirewallRule -Name $id -NewDisplayName $title @options
}
if ((snapshot $id) -cne ($fields[1..10] -join '|')) { throw 'Verification failed' }
row 'Saved' $title 'Disabled' ('rule:'+$id)
