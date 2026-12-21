use super::*;

const SCRIPT: &str = include_str!("firewall.ps1");
const NAME: Id = 701;
const PORT: Id = 702;
const CHOICE: Id = 703;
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
    selected: [usize; 4],
    field: Id,
    review: bool,
}

impl Editor {
    pub(super) fn new() -> Self { Self { field: NAME, ..Self::default() } }

    pub(super) fn load(key: &str, rows: &[Entry]) -> Option<Self> {
        let id = key.strip_prefix("rule:")?;
        if id.is_empty() || id.len() > 256 || !id.bytes().all(|b| b.is_ascii_alphanumeric() || b"{}._-".contains(&b)) { return None }
        let get = |k: &str| rows.iter().find(|r| r[0] == k).map(|r| r[1].as_str());
        if get("Source")? != "Local" || get("Enabled")? != "False" { return None }
        for label in ["Program", "Service", "Local addresses", "Remote addresses"] {
            if get(label)? != "Any" { return None }
        }
        let mut e = Self::new();
        for (i, k) in ["Direction", "Action", "Profiles", "Protocol"].iter().enumerate() {
            let v = get(k)?;
            e.selected[i] = OPTIONS[i].iter().position(|&s| s == v)?;
        }
        let (port, other) = if e.selected[0] == 0 { ("Local port", "Remote port") } else { ("Remote port", "Local port") };
        if get(other)? != "Any" { return None }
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
        if self.port.len() > 112 { return Err("Port list is too long.") }
        let mut ports = Vec::new();
        for item in self.port.split(',').map(str::trim) {
            let number = item.parse::<u16>().ok().filter(|&n| n != 0 && n.to_string() == item)
                .ok_or("Enter comma-separated ports from 1 to 65535 without leading zeros.")?;
            if ports.len() >= 16 || ports.contains(&number) {
                return Err("Choose up to 16 distinct ports.")
            }
            ports.push(number);
        }
        ports.sort_unstable();
        let port = ports.iter().map(u16::to_string).collect::<Vec<_>>().join(",");
        let [direction, action, scope, protocol] = std::array::from_fn(|i| OPTIONS[i][self.selected[i]]);
        Ok(format!("{}|{direction}|{action}|{scope}|{protocol}|{port}", self.name))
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
            if self.field == PORT {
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
                8 => { if self.field == PORT { self.port.pop(); } else { self.name.pop(); } }
                9 => self.field = if self.field == NAME { PORT } else { NAME },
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
                NAME | PORT => self.field = id,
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
        let step = ((h-265.)/6.).clamp(35.,52.);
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
        let hint = match &self.original {
            Some((id,old)) => format!("Previous · {old} · {id}"),
            None => "All programs and addresses. The opposite port is unrestricted.".into(),
        };
        let r = Rect::new(24.,h-151.,w-48.,32.);
        f.item(713,r);
        f.tip(hint.clone());
        c.text_fit(&hint,r,look::BODY,look::T2,Align::Start);
        c.text_fit("Separate up to 16 ports with commas. Saved disabled. Tab switches text fields.",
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
        assert_eq!(e.click(SAVE,&mut cx).unwrap(),"|Example|Inbound|Block|Private|TCP|8080");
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
        assert_eq!(e.request().unwrap(), "|Web|Inbound|Block|Private, Public|TCP|80,443");
        e.text(",443");
        assert!(e.request().is_err());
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
        for port in ["0","01","65536","*", "1-2"] {
            e.port = port.into();
            assert!(e.request().is_err());
        }
        e.port = "65535".into();
        assert!(e.request().unwrap().ends_with("|65535|Example|Inbound|Block|Private|TCP|8080"));
        e.name = "a|b".into();
        assert!(e.request().is_err());
    }

    #[test]
    fn simulated_provider_checks_creation_edit_and_stale_state() {
        if std::env::var_os("GITHUB_ACTIONS").is_none() { return }
        let mock = r#"
$script:port = '8080'
function Get-NetFirewallRule($Name,$PolicyStore) {
    [pscustomobject]@{Name=$Name;Enabled='False';DisplayName='Example';Direction='Inbound';Action='Block';Profile='Private'}
}
function Get-NetFirewallPortFilter { [pscustomobject]@{LocalPort=$script:port;RemotePort='Any';Protocol='TCP'} }
function Get-NetFirewallApplicationFilter { [pscustomobject]@{Program='Any'} }
function Get-NetFirewallServiceFilter { [pscustomobject]@{Service='Any'} }
function Get-NetFirewallAddressFilter { [pscustomobject]@{LocalAddress='Any';RemoteAddress='Any'} }
function New-NetFirewallRule($Name,$DisplayName,$Enabled,$LocalPort,$PolicyStore) {
    if ($Enabled -ne 'False' -or $Name -notlike 'WinRust-*' -or $PolicyStore -ne 'PersistentStore') { throw 'unsafe create' }
    $script:port = $LocalPort
}
function Set-NetFirewallRule($Name,$NewDisplayName,$LocalPort,$PolicyStore) {
    if ($Name -ne 'Example' -or $PolicyStore -ne 'PersistentStore') { throw 'wrong target' }
    $script:port = $LocalPort
}
"#;
        let run = |data: &str| ops::powershell(&format!("{mock}{SCRIPT}"),data);
        let mut e = Editor::load("rule:Example",&sample()).unwrap();
        e.port = "8443".into();
        let request = e.request().unwrap();
        let rows = ops::parse(&run(&request).unwrap()).unwrap();
        assert_eq!(rows[0][3],"rule:Example");
        assert!(run(&request.replace("8080","8090")).is_err());
        e.original = None;
        e.port = "8443,443".into();
        let rows = ops::parse(&run(&e.request().unwrap()).unwrap()).unwrap();
        assert!(rows[0][3].starts_with("rule:WinRust-"));
    }
}
