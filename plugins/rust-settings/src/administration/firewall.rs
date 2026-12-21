use super::*;

const SCRIPT: &str = include_str!("firewall.ps1");
const NAME: Id = 701;
const PORT: Id = 702;
const CHOICE: Id = 703;
pub(super) const PROGRAM: Id = 707;
const ALL_PROGRAMS: Id = 708;
const LOCAL: Id = 714;
const REMOTE: Id = 715;
const SERVICE: Id = 716;
const REVIEW: Id = 710;
const SAVE: Id = 711;
const OPTIONS: [&[&str]; 4] = [
    &["Inbound", "Outbound"], &["Block", "Allow"],
    &["Private", "Public", "Domain", "Domain, Private", "Domain, Public", "Private, Public", "Any"], &["TCP", "UDP"],
];

#[derive(Default)]
pub(super) struct Editor {
    original: Option<(String, String)>,
    name: String,
    port: String,
    program: String,
    scopes: [String; 3],
    selected: [usize; 4],
    field: Id,
    review: bool,
}

pub(super) fn valid_program(path: &str) -> bool {
    let b = path.as_bytes();
    b.len() >= 8 && b.len() <= 500 && b[0].is_ascii_alphabetic() && &b[1..3] == b":\\"
        && path[3..].split('\\').all(|part| !part.is_empty() && !part.ends_with([' ', '.'])
            && !part.contains([':', '/', '|', '*', '?', '"', '<', '>', '%']))
        && !path.chars().any(|c| c.is_control() || matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}'))
        && std::path::Path::new(path).extension().is_some_and(|e| e.eq_ignore_ascii_case("exe"))
}

fn ports(text: &str) -> Result<String, &'static str> {
    if text.len() > 208 { return Err("Port list is too long.") }
    let parse = |s: &str| s.parse::<u16>().ok().filter(|&n| n != 0 && n.to_string() == s)
        .ok_or("Use ports 1 to 65535, for example 443, 8000-8010.");
    let mut spans = Vec::new();
    for item in text.split(',').map(str::trim) {
        if spans.len() == 16 { return Err("Choose up to 16 ports or ranges.") }
        if let Some((a,b)) = item.split_once('-') {
            let (a,b) = (parse(a)?,parse(b)?);
            if a >= b { return Err("A range must start below its end.") }
            spans.push((a,b));
        } else {
            let n = parse(item)?;
            spans.push((n,n));
        }
    }
    spans.sort_unstable();
    if spans.windows(2).any(|pair| pair[0].1 >= pair[1].0) {
        return Err("Remove duplicate or overlapping ports.")
    }
    Ok(spans.into_iter().map(|(a,b)| if a == b { a.to_string() } else { format!("{a}-{b}") })
        .collect::<Vec<_>>().join(","))
}

// Never turn missing or malformed restrictions into an unrestricted rule.
fn addresses(input: &str) -> Result<String, &'static str> {
    use std::net::IpAddr;
    if input.eq_ignore_ascii_case("Any") { return Ok("Any".into()) }
    if input.eq_ignore_ascii_case("LocalSubnet") { return Ok("LocalSubnet".into()) }
    if input.len() > 400 { return Err("Address list too long.") }
    let mut entries = Vec::new();
    for raw in input.split(',').map(str::trim) {
        let (host, prefix) = raw.split_once('/').map_or((raw, None), |(a,b)| (a, Some(b)));
        let ip = host.parse::<IpAddr>().map_err(|_| "Enter IP addresses, CIDR networks, LocalSubnet or Any.")?;
        let (width, bits) = match ip {
            IpAddr::V4(v) => (32u32, u32::from(v) as u128),
            IpAddr::V6(v) => (128u32, u128::from(v)),
        };
        let mut entry = ip.to_string();
        if let Some(raw) = prefix {
            let n = if width == 32 && raw.contains('.') {
                let mask = u32::from(raw.parse::<std::net::Ipv4Addr>().map_err(|_| "Invalid IPv4 mask.")?);
                if mask == 0 || mask.leading_ones() != mask.count_ones() { return Err("Use a contiguous IPv4 mask.") }
                mask.leading_ones()
            } else {
                raw.parse::<u32>().ok().filter(|&n| n > 0 && n <= width && n.to_string() == raw)
                    .ok_or("Invalid network prefix. Use Any for all addresses.")?
            };
            if bits.trailing_zeros() < width - n { return Err("Use the network address at the start of the subnet.") }
            if n != width { entry.push_str(&format!("/{n}")); }
        }
        if entries.len() >= 8 || entries.contains(&entry) { return Err("Use up to eight distinct addresses per side.") }
        entries.push(entry);
    }
    entries.sort();
    Ok(entries.join(","))
}

fn service_name(input: &str) -> Result<&str, &'static str> {
    if input.eq_ignore_ascii_case("Any") { return Ok("Any") }
    if input.is_empty() || input.len() > 256 || !input.bytes().all(|b| b.is_ascii_alphanumeric() || b"_.-$".contains(&b)) {
        return Err("Enter a service short name such as Spooler, or Any.")
    }
    Ok(input)
}

impl Editor {
    pub(super) fn can_browse(&self) -> bool { !self.review }

    pub(super) fn choose_program(&mut self, paths: &[std::path::PathBuf]) -> Result<(), &'static str> {
        let [path] = paths else { return Err("Select one executable.") };
        let program = path.to_str().filter(|s| valid_program(s)).ok_or("Choose a drive path ending in .exe.")?;
        if self.review || !path.is_file() { return Err("Executable unavailable.") }
        self.program = program.into();
        Ok(())
    }

    pub(super) fn new() -> Self { Self { scopes: std::array::from_fn(|_| "Any".into()), program: "Any".into(), field: NAME, ..Self::default() } }

    pub(super) fn load(key: &str, rows: &[Entry]) -> Option<Self> {
        let id = key.strip_prefix("rule:")?;
        if id.is_empty() || id.len() > 256 || !id.bytes().all(|b| b.is_ascii_alphanumeric() || b"{}._-".contains(&b)) { return None }
        let get = |k: &str| rows.iter().find(|r| r[0] == k).map(|r| r[1].as_str());
        if get("Source")? != "Local" || get("Enabled")? != "False" { return None }
        let mut e = Self::new();
        e.scopes = [get("Local addresses")?.into(), get("Remote addresses")?.into(), get("Service")?.into()];
        for (i, k) in ["Direction", "Action", "Profiles", "Protocol"].iter().enumerate() {
            let v = get(k)?;
            e.selected[i] = OPTIONS[i].iter().position(|&s| s == v)?;
        }
        let (port, other) = if e.selected[0] == 0 { ("Local port", "Remote port") } else { ("Remote port", "Local port") };
        if get(other)? != "Any" { return None }
        e.program = get("Program")?.into();
        e.name = get("Rule")?.into();
        e.port = get(port)?.into();
        e.original = Some((id.into(), e.values().ok()?));
        Some(e)
    }

    fn values(&self) -> Result<String, &'static str> {
        if self.name.trim().is_empty() || self.name.trim() != self.name || self.name.chars().count() > 80
            || self.name.contains('|') || self.name.starts_with('@') || self.name.chars().any(char::is_control) {
            return Err("Enter a name up to 80 characters without |, leading @ or outer spaces.")
        }
        if self.program != "Any" && !valid_program(&self.program) { return Err("Invalid executable.") }
        let port = ports(&self.port)?;
        let [direction, action, scope, protocol] = std::array::from_fn(|i| OPTIONS[i][self.selected[i]]);
        let local = addresses(&self.scopes[0])?;
        let remote = addresses(&self.scopes[1])?;
        let service = service_name(&self.scopes[2])?;
        Ok(format!("{}|{direction}|{action}|{scope}|{protocol}|{port}|{}|{local}|{remote}|{service}", self.name, self.program))
    }

    fn request(&self) -> Result<String, &'static str> {
        let values = self.values()?;
        match &self.original {
            Some((_, old)) if old == &values => Err("Change a field first."),
            Some((id, old)) => Ok(format!("{id}|{values}|{old}")),
            None => Ok(format!("|{values}")),
        }
    }

    pub(super) fn text(&mut self, s: &str) {
        if self.review { return }

        for ch in s.chars() {
            if (LOCAL..=SERVICE).contains(&self.field) {
                let field = &mut self.scopes[(self.field-LOCAL) as usize];
                if !ch.is_control() && field.len() <= 400 {
                    field.push(if ch.is_ascii() { ch } else { '?' });
                }
            } else if self.field == PORT {
                if !ch.is_control() && self.port.len() < 256 {
                    self.port.push(if ch.is_ascii() { ch } else { '?' });
                }
            } else if !ch.is_control() && self.name.chars().count() <= 80
                && !matches!(ch, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}') { self.name.push(ch); }
        }
    }

    pub(super) fn key(&mut self, vk: u32) -> bool {
        if vk == 27 {
            if !self.review { return true }
            self.review = false;
        } else if !self.review {
            match vk {
                8 => {
                    match self.field {
                        PORT => { self.port.pop(); }
                        LOCAL..=SERVICE => { self.scopes[(self.field-LOCAL) as usize].pop(); }
                        _ => { self.name.pop(); }
                    }
                }
                9 => self.field = match self.field { NAME => PORT, PORT => LOCAL, LOCAL => REMOTE, REMOTE => SERVICE, _ => NAME },
                _ => {}
            }
        }
        false
    }

    pub(super) fn click(&mut self, id: Id, cx: &mut Cx) -> Option<String> {
        if self.review {
            if id == SAVE { return self.request().ok() }
            if id == REVIEW { self.review = false; }
        } else {
            match id {
                ALL_PROGRAMS => self.program = "Any".into(),
                NAME | PORT | LOCAL | REMOTE | SERVICE => self.field = id,
                717..=719 => {
                    self.scopes[(id-717) as usize].clear();
                    self.field = id-717+LOCAL;
                }
                REVIEW => match self.request() {
                    Ok(_) => { self.review = true; cx.focus(CANCEL); }
                    Err(e) => cx.toast(e, None),
                },
                _ if (CHOICE..CHOICE+4).contains(&id) => {
                    let i = (id - CHOICE) as usize;
                    self.selected[i] = (self.selected[i]+1) % OPTIONS[i].len();
                }
                _ => {}
            }
        }
        None
    }

    pub(super) fn draw(&self, c: &mut Canvas<'_>, f: &mut Frame<'_>) {
        let (w,h) = f.size;
        let title = if self.review { "Review disabled firewall rule" }
            else if self.original.is_some() { "Edit disabled port rule" } else { "New disabled port rule" };
        c.text_fit(title, Rect::new(24.,50.,w-48.,36.), Font::new(21.,600), look::T1, Align::Start);
        let port = if self.selected[0] == 0 { "Local ports" } else { "Remote ports" };
        let step = ((h-254.)/10.).clamp(33.,52.);
        for (i, label) in ["Name", port, "Direction", "Action", "Profile", "Protocol"].iter().enumerate() {
            let y = 96. + step*i as f32;
            let id = NAME+i as Id;
            let value = match id {
                NAME => self.name.as_str(), PORT => self.port.as_str(),
                _ => OPTIONS[i-2][self.selected[i-2]],
            };
            c.text_fit(label, Rect::new(24.,y,140.,32.), look::BODY, look::T2, Align::Start);
            let rect = Rect::new(170.,y,w-196.,32.);
            if self.review {
                f.item(id,rect);
                f.tip(value.to_string());
                c.text_fit(value,rect,look::BODY,look::T1,Align::Start);
            } else {
                let display = if id == self.field { format!("{value}│") }
                    else if id >= CHOICE { format!("{value}  ›") } else { value.to_string() };
                button(c,f,id,rect,&display,if id==self.field {Kind::Accent} else {Kind::Quiet});
            }
        }
        let y = 96. + 6. * step;
        c.text_fit("Program", Rect::new(24.,y,140.,32.), look::BODY, look::T2, Align::Start);
        let rect = Rect::new(170.,y,w-if self.review {196.} else {286.},32.);
        if self.review {
            f.item(PROGRAM,rect);
            c.text_fit(&self.program, rect, look::BODY, look::T1, Align::Start);
        } else {
            let label = if self.program == "Any" { "Any program · Choose .exe…" } else { &self.program };
            button(c,f,PROGRAM,rect,label,Kind::Quiet);
        }
        f.tip(self.program.clone());
        if !self.review { button(c,f,ALL_PROGRAMS,Rect::new(w-108.,y,82.,32.),"Any",Kind::Quiet); }
        for (i,label) in ["Local IPs", "Remote IPs", "Service"].iter().enumerate() {
            let y = 96. + (7+i) as f32 * step;
            let id = LOCAL + i as Id;
            let value = &self.scopes[i];
            c.text_fit(label,Rect::new(24.,y,140.,32.),look::BODY,look::T2,Align::Start);
            let r = Rect::new(170.,y,w-if self.review {196.} else {286.},32.);
            if self.review {
                f.item(id,r);
                c.text_fit(value,r,look::BODY,look::T1,Align::Start);
            } else {
                let active = id == self.field;
                let display = if active { format!("{value}│") } else { value.clone() };
                button(c,f,id,r,&display,if active {Kind::Accent} else {Kind::Quiet});
            }
            f.tip(value.clone());
            if !self.review { button(c,f,717+i as Id,Rect::new(w-108.,y,82.,32.),"Clear",Kind::Quiet); }
        }
        let hint = match &self.original {
            Some((id,old)) => format!("Previous · {old} · {id}"),
            None => "Use Any for no restriction. The opposite port is unrestricted.".into(),
        };
        let r = Rect::new(24.,h-151.,w-48.,32.);
        f.item(713,r);
        f.tip(hint.clone());
        c.text_fit(&hint,r,look::BODY,look::T2,Align::Start);
        c.text_fit("Ports 443, 8000-8010 · IPv4, IPv6, CIDR or LocalSubnet · Service short name · Saved disabled",
            Rect::new(24.,h-112.,w-48.,34.),look::BODY,look::T1,Align::Start);
        button(c,f,CANCEL,Rect::new(24.,h-55.,120.,32.),"Cancel",Kind::Quiet);
        button(c,f,REVIEW,Rect::new(164.,h-55.,140.,32.),if self.review {"Back to edit"} else {"Review"},Kind::Quiet);
        if self.review { button(c,f,SAVE,Rect::new(w-206.,h-55.,180.,32.),"Save disabled",Kind::Accent); }
    }
}

pub(super) fn write(data: String) -> Result<Entry,String> {
    if !winrust_common::proc::elevated() { return Err("Administrator rights required.".into()) }
    let mut rows = ops::parse(&ops::powershell(SCRIPT,&data)
        .map_err(|_| "Save unverified. Check Windows for a changed rule or policy before retrying.")?)?;
    if rows.len()!=1 || rows[0][0]!="Saved" { return Err("Could not verify rule.".into()) }
    Ok(rows.remove(0))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Vec<Entry> {
        [("Rule","Example"), ("Source","Local"), ("Enabled","False"), ("Direction","Inbound"),
         ("Profiles","Private"), ("Protocol","TCP"), ("Action","Block"), ("Local port","8080"),
         ("Remote port","Any"), ("Program","Any"), ("Service","Any"), ("Local addresses","Any"),
         ("Remote addresses","Any")]
            .map(|(k,v)| [k.into(),v.into(),String::new(),String::new()]).to_vec()
    }

    #[test]
    fn review_freezes_input_and_escape_never_submits() {
        let mut e = Editor::new();
        let mut cx = Cx::default();
        e.text("Example");
        e.key(9);
        e.text("8080");
        assert_eq!(e.click(SAVE,&mut cx),None);
        assert_eq!(e.click(REVIEW,&mut cx),None);
        e.text("1");
        assert_eq!(e.click(SAVE,&mut cx).unwrap(),"|Example|Inbound|Block|Private|TCP|8080|Any|Any|Any|Any");
        assert!(!e.key(27));
        assert!(e.click(SAVE,&mut cx).is_none());
        assert!(e.key(27));
    }

    #[test]
    fn port_input_is_never_silently_shortened() {
        let mut e = Editor::new();
        e.text("Web");
        e.key(9);
        e.text("12345");
        e.text("6");
        assert!(e.request().is_err());
        e.port.clear();
        e.text("443, 80");
        e.selected[2] = 5;
        assert_eq!(e.request().unwrap(), "|Web|Inbound|Block|Private, Public|TCP|80,443|Any|Any|Any|Any");
        e.text(",443");
        assert!(e.request().is_err());
    }

    #[test]
    fn ranges_and_programs_are_checked_before_review() {
        assert_eq!(ports("8000-8010, 443,65535").unwrap(), "443,8000-8010,65535");
        for s in ["443-443", "1-2,2-4", "30-40,32", "1-65536", "2-3-4", "1,,2"] {
            assert!(ports(s).is_err());
        }
        assert!(valid_program(r"C:\Program Files\A B\APP.EXE"));
        for bad in [r"C:\..\a.exe", r"\\host\share\a.exe", r"C:\x|y.exe", r"C:\a:stream.exe", r"C:\a.cmd"] {
            assert!(!valid_program(bad));
        }
        let mut rows=sample();
        rows[9][1]=r"C:\Tools\net.exe".into();
        let mut e=Editor::load("rule:Example",&rows).unwrap();
        assert!(e.request().is_err());
        e.port="8000-8010".into();
        let request=e.request().unwrap();
        assert_eq!(request.matches(r"C:\Tools\net.exe").count(),2);
    }

    #[test]
    fn scopes_are_explicit_and_checked() {
        assert_eq!(addresses("2001:0db8::/32, 10.0.0.0/8").unwrap(), "10.0.0.0/8,2001:db8::/32");
        assert_eq!(addresses("10.0.0.0/255.0.0.0").unwrap(), "10.0.0.0/8");
        assert!(addresses("10.0.0.0/255.0.255.0").is_err());
        assert_eq!(addresses("192.0.2.1/32").unwrap(), "192.0.2.1");
        for invalid in ["", "Any,10.0.0.1","10.1.0.1/16","::/0","::1/129","1.2.3.4,1.2.3.4","*","10.0.0.1|Any"] {
            assert!(addresses(invalid).is_err(), "{invalid}");
        }
        for invalid in ["","*","A|B","Spooler; stop","?"] { assert!(service_name(invalid).is_err()); }
        let mut rows=sample();
        rows[10][1]="Spooler".into();
        rows[11][1]="192.0.2.1".into();
        rows[12][1]="LocalSubnet".into();
        let mut editor=Editor::load("rule:Example",&rows).unwrap();
        assert!(editor.request().is_err());
        editor.click(718,&mut Cx::default());
        assert!(editor.request().is_err());
        editor.text("2001:db8::1");
        let data=editor.request().unwrap();
        assert!(data.contains("|192.0.2.1|2001:db8::1|Spooler|"));
        assert!(data.ends_with("|192.0.2.1|LocalSubnet|Spooler"));
    }

    #[test]
    fn exact_target_and_port_only() {
        let rows = sample();
        for id in ["rule:", "rule:*", "rule:a|b", "profile:Private"] {
            assert!(Editor::load(id,&rows).is_none());
        }
        for (index, bad) in [(1,"GroupPolicy"), (2,"True"), (4,"Unknown"), (5,"ICMPv4"),
                              (7,"80, 80"), (8,"443"), (9,"app.exe")] {
            let mut changed = rows.clone();
            changed[index][1] = bad.into();
            assert!(Editor::load("rule:Example",&changed).is_none());
        }
        let mut e = Editor::load("rule:Example",&rows).unwrap();
        assert!(e.request().is_err());
        for port in ["0","01","65536","*", "2-1"] {
            e.port = port.into();
            assert!(e.request().is_err());
        }
        e.port = "65535".into();
        assert!(e.request().unwrap().ends_with("|65535|Any|Any|Any|Any|Example|Inbound|Block|Private|TCP|8080|Any|Any|Any|Any"));
        e.name = "a|b".into();
        assert!(e.request().is_err());
    }

    #[test]
    fn simulated_provider_checks_creation_edit_and_stale_state() {
        if std::env::var_os("GITHUB_ACTIONS").is_none() { return }
        let mock = r#"
$script:mock_port = '8080'
$script:mock_program = 'Any'
$script:mock_localIps = 'Any'
$script:mock_remoteIps = 'Any'
$script:mock_svc = 'Any'
function Get-Service($Name) { [pscustomobject]@{Name='Spooler'} }
function Get-NetFirewallRule($Name,$PolicyStore) {
    [pscustomobject]@{Name=$Name;Enabled='False';DisplayName='Example';Direction='Inbound';Action='Block';Profile='Private'}
}
function Get-NetFirewallPortFilter { [pscustomobject]@{LocalPort=$script:mock_port;RemotePort='Any';Protocol='TCP'} }
function Get-NetFirewallApplicationFilter { [pscustomobject]@{Program=$script:mock_program} }
function Get-NetFirewallServiceFilter { [pscustomobject]@{Service=$script:mock_svc} }
function Get-NetFirewallAddressFilter { [pscustomobject]@{LocalAddress=$script:mock_localIps;RemoteAddress=$script:mock_remoteIps} }
function New-NetFirewallRule($Name,$DisplayName,$Enabled,$LocalPort,$PolicyStore,$Program,$LocalAddress,$RemoteAddress,$Service) {
    if ($Enabled -ne 'False' -or $Name -notlike 'WinRust-*' -or $PolicyStore -ne 'PersistentStore') { throw 'unsafe create' }
    $script:mock_port = $LocalPort
    $script:mock_program = $Program
    $script:mock_localIps = $LocalAddress
    $script:mock_remoteIps = $RemoteAddress
    $script:mock_svc = $Service
}
function Set-NetFirewallRule($Name,$NewDisplayName,$LocalPort,$PolicyStore,$Program,$LocalAddress,$RemoteAddress,$Service) {
    if ($Name -ne 'Example' -or $PolicyStore -ne 'PersistentStore') { throw 'wrong target' }
    $script:mock_port = $LocalPort
    $script:mock_program = $Program
    $script:mock_localIps = $LocalAddress
    $script:mock_remoteIps = $RemoteAddress
    $script:mock_svc = $Service
}
"#;
        let run = |data: &str| ops::powershell(&format!("{mock}{SCRIPT}"),data);
        let mut e = Editor::load("rule:Example",&sample()).unwrap();
        e.port = "8443".into();
        e.scopes = ["10.0.0.0/8".into(), "192.0.2.3,192.0.2.1".into(), "Spooler".into()];
        let request = e.request().unwrap();
        let rows = ops::parse(&run(&request).unwrap()).unwrap();
        assert_eq!(rows[0][3],"rule:Example");
        assert!(run(&request.replace("8080","8090")).is_err());
        assert!(run(&request.replace("Spooler","Missing")).is_err());
        assert!(run(&request.replace("8080|Any|Any","8080|Any|LocalSubnet")).is_err());
        e.original = None;
        e.port = "8443-8445,443".into();
        e.program = r"C:\Program Files\Example\test.exe".into();
        let rows = ops::parse(&run(&e.request().unwrap()).unwrap()).unwrap();
        assert!(rows[0][3].starts_with("rule:WinRust-"));
    }
}
