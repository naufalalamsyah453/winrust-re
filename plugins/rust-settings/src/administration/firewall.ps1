# Fixed script. Rust validates all fields and sends data separately.
$fields = $env:WR_KEY.Split('|')
$id, $title, $direction, $decision, $scope, $transport, $number = $fields[0..6]
function snapshot($identity) {
    $r = one @(Get-NetFirewallRule -PolicyStore PersistentStore -Name $identity)
    if ($r.Name -cne $identity -or [string]$r.Enabled -ne 'False') { throw 'Rule unavailable or enabled' }
    $addr = one @($r | Get-NetFirewallAddressFilter)
    if (($addr.LocalAddress -join ',') -ne 'Any' -or ($addr.RemoteAddress -join ',') -ne 'Any' -or
        ($r | Get-NetFirewallApplicationFilter).Program -ne 'Any' -or
        ($r | Get-NetFirewallServiceFilter).Service -ne 'Any') { throw 'Scoped rule' }
    $ports = one @($r | Get-NetFirewallPortFilter)
    $port, $other = $ports.LocalPort, $ports.RemotePort
    if ([string]$r.Direction -eq 'Outbound') { $port, $other = $other, $port }
    if (($other -join ',') -ne 'Any') { throw 'Complex ports' }
    @($r.DisplayName, $r.Direction, $r.Action, $r.Profile, $ports.Protocol, (($port | Sort-Object { [int]$_ }) -join ',')) -join '|'
}
$options = @{
    Direction=$direction
    Action=$decision
    Profile=($scope -split ', ')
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
    if ((snapshot $id) -cne ($fields[7..12] -join '|')) { throw 'Rule changed' }
    $null = Set-NetFirewallRule -Name $id -NewDisplayName $title @options
}
if ((snapshot $id) -cne ($fields[1..6] -join '|')) { throw 'Verification failed' }
row 'Saved' $title 'Disabled' ('rule:'+$id)
