//! What the demo answers to every call of `Os`: the mockup's state, changed in memory, and every call that would change
//! the machine written to the log.

use super::*;

impl Os for Demo {
    fn display_current(&self) -> Option<Mode> {
        self.with(|s| s.cur.get(s.sel).copied())
    }
    fn display_modes(&self) -> Vec<Mode> {
        self.with(|s| s.modes.get(s.sel).cloned().unwrap_or_default())
    }
    fn display_orientation(&self) -> Option<u32> {
        self.with(|s| s.orient.get(s.sel).copied())
    }
    fn display_set_orientation(&self, o: u32, save: bool) -> bool {
        self.note(format!("display_set_orientation {o} save={save}"));
        self.with(|s| {
            s.prev.get_or_insert_with(|| (s.cur.clone(), s.orient.clone(), s.topo));
            let i = s.sel;
            s.orient[i] = o;
        });
        true
    }
    fn display_apply(&self, m: Mode, save: bool) -> bool {
        self.note(format!("display_apply {}x{}@{} save={save}", m.w, m.h, m.hz));
        self.with(|s| {
            if !save {
                s.prev.get_or_insert_with(|| (s.cur.clone(), s.orient.clone(), s.topo));
            } else {
                s.prev = None;
            }
            let i = s.sel;
            s.cur[i] = m;
        });
        true
    }
    fn display_revert(&self) {
        self.note("display_revert");
        self.with(|s| {
            if let Some((cur, orient, topo)) = s.prev.take() {
                (s.cur, s.orient, s.topo) = (cur, orient, topo);
            }
        });
    }
    fn display_make_primary(&self) -> bool {
        self.note("display_make_primary");
        self.with(|s| {
            let i = s.sel;
            s.mons.iter_mut().enumerate().for_each(|(j, m)| m.primary = j == i);
        });
        true
    }
    fn display_topology(&self) -> Option<Topo> {
        Some(self.with(|s| s.topo))
    }
    fn display_connected(&self) -> usize {
        self.with(|s| s.mons.len())
    }
    fn display_set_topology(&self, t: Topo) -> bool {
        self.note(format!("display_set_topology {t:?}"));
        self.with(|s| {
            s.prev.get_or_insert_with(|| (s.cur.clone(), s.orient.clone(), s.topo));
            s.topo = t;
        });
        true
    }
    fn display_scales(&self) -> Option<(Vec<u32>, usize)> {
        Some((vec![100, 125, 150, 175, 200], self.with(|s| s.scales[s.sel])))
    }
    fn display_scale(&self) -> Option<u32> {
        self.with(|s| Some([100, 125, 150, 175, 200][s.scales[s.sel]]))
    }
    fn display_set_scale_index(&self, i: usize) -> bool {
        self.note(format!("display_set_scale_index {i}"));
        self.with(|s| {
            let k = s.sel;
            s.scales[k] = i.min(4);
        });
        true
    }
    fn display_hdr(&self) -> Option<bool> {
        self.with(|s| s.hdr.get(s.sel).copied().flatten())
    }
    fn display_set_hdr(&self, on: bool) -> bool {
        self.note(format!("display_set_hdr {on}"));
        self.with(|s| {
            let k = s.sel;
            s.hdr[k] = Some(on);
        });
        true
    }
    fn display_layout(&self) -> Vec<Mon> {
        self.with(|s| s.mons.clone())
    }
    fn display_move_monitor(&self, i: usize, x: i32, y: i32) -> bool {
        self.note(format!("display_move_monitor {i} {x} {y}"));
        self.with(|s| {
            if let Some(m) = s.mons.get_mut(i) {
                (m.x, m.y) = (x, y);
            }
        });
        true
    }
    fn display_monitor_info(&self) -> Option<(usize, usize, String, bool)> {
        self.with(|s| Some((s.sel + 1, s.mons.len(), s.names.get(s.sel).cloned().unwrap_or_default(), s.mons.get(s.sel).is_some_and(|m| m.primary))))
    }
    fn display_monitor_names(&self) -> Vec<String> {
        self.with(|s| s.names.clone())
    }
    fn display_selected(&self) -> usize {
        self.with(|s| s.sel)
    }
    fn display_select(&self, i: usize) {
        self.note(format!("display_select {i}"));
        self.with(|s| s.sel = i.min(s.mons.len().saturating_sub(1)));
    }

    fn audio_devices(&self, mic: bool) -> Vec<audio::Dev> {
        self.with(|s| {
            let (list, def) = if mic { (&s.inp, s.in_def) } else { (&s.out, s.out_def) };
            list.iter().enumerate().map(|(i, (id, name))| audio::Dev { id: id.clone(), name: name.clone(), default: i == def }).collect()
        })
    }
    fn audio_default_name(&self, mic: bool) -> String {
        self.with(|s| if mic { s.inp[s.in_def].1.clone() } else { s.out[s.out_def].1.clone() })
    }
    fn audio_set_default(&self, id: &str) -> bool {
        self.note(format!("audio_set_default {id}"));
        self.with(|s| {
            if let Some(i) = s.out.iter().position(|d| d.0 == id) {
                s.out_def = i;
            } else if let Some(i) = s.inp.iter().position(|d| d.0 == id) {
                s.in_def = i;
            }
        });
        true
    }
    fn audio_apps(&self) -> Vec<(u32, String)> {
        self.with(|s| s.apps.iter().map(|a| (a.0, a.1.clone())).collect())
    }
    fn audio_volume(&self, src: audio::Src) -> Option<f32> {
        self.with(|s| match src {
            audio::Src::Out => Some(s.vol[0]),
            audio::Src::Mic => Some(s.vol[1]),
            audio::Src::App(pid) => s.apps.iter().find(|a| a.0 == pid).map(|a| a.2),
        })
    }
    fn audio_set_volume(&self, src: audio::Src, v: f32) {
        self.note(format!("audio_set_volume {src:?} {v:.2}"));
        self.with(|s| match src {
            audio::Src::Out => (s.vol[0], s.mute[0]) = (v, false),
            audio::Src::Mic => (s.vol[1], s.mute[1]) = (v, false),
            audio::Src::App(pid) => {
                if let Some(a) = s.apps.iter_mut().find(|a| a.0 == pid) {
                    a.2 = v;
                }
            }
        });
    }
    fn audio_muted(&self, mic: bool) -> Option<bool> {
        Some(self.with(|s| s.mute[usize::from(mic)]))
    }
    fn audio_set_mute(&self, mic: bool, m: bool) {
        self.note(format!("audio_set_mute mic={mic} {m}"));
        self.with(|s| s.mute[usize::from(mic)] = m);
    }

    fn bt_state(&self) -> bt::State {
        self.with(|s| s.bt.clone())
    }
    fn bt_refresh(&self, _done: Ping) {}
    fn bt_set_bluetooth(&self, on: bool, _done: Ping) {
        self.note(format!("bt_set_bluetooth {on}"));
        self.with(|s| {
            s.bt.bt = Some(on);
            if !on {
                (s.bt.nearby, s.bt.scanning) = (Vec::new(), false);
            }
        });
    }
    fn bt_set_airplane(&self, on: bool, _done: Ping) {
        self.note(format!("bt_set_airplane {on}"));
        self.with(|s| s.bt.air = Some(on));
    }
    fn bt_scan(&self, _done: Ping) {
        self.note("bt_scan");
        self.with(|s| {
            s.bt.scanning = true;
            s.bt.nearby = vec![bt::Dev { id: "px".into(), name: "Pixel 8 Pro".into(), connected: false }];
        });
    }
    fn bt_pair(&self, id: String, session: u32, _notify: bt::Notify) {
        self.note(format!("bt_pair {id} #{session}"));
    }
    fn bt_pair_poll(&self) -> Vec<bt::PairEvent> {
        std::mem::take(&mut *self.said.borrow_mut())
    }
    fn bt_pair_accept(&self, session: u32, pin: Option<String>) {
        self.note(match pin {
            Some(p) => format!("bt_pair_accept #{session} pin={p}"),
            None => format!("bt_pair_accept #{session}"),
        });
    }
    fn bt_pair_cancel(&self, session: u32) {
        self.note(format!("bt_pair_cancel #{session}"));
    }
    fn bt_unpair(&self, id: String, _done: Ping) {
        self.note(format!("bt_unpair {id}"));
        self.with(|s| s.bt.paired.retain(|d| d.id != id));
    }
    fn bt_take_note(&self) -> Option<String> {
        None
    }

    fn power_battery(&self) -> Option<Battery> {
        self.with(|s| s.battery)
    }
    fn power_drives(&self) -> Vec<(char, u64, u64)> {
        vec![('C', 349 * GB, 953 * GB), ('D', 1126 * GB, 1843 * GB)]
    }
    fn power_plan_text(&self) -> String {
        self.with(|s| s.plans[s.plan].clone())
    }
    fn power_plans(&self) -> (Vec<String>, Option<usize>) {
        self.with(|s| (s.plans.clone(), Some(s.plan)))
    }
    fn power_set_plan(&self, i: usize) {
        self.note(format!("power_set_plan {i}"));
        self.with(|s| s.plan = i);
    }
    fn power_timeouts(&self, t: power::Timeout) -> (Vec<String>, Option<usize>) {
        let screen = matches!(t, power::Timeout::Screen);
        let list: Vec<String> = if screen { ["1 minute", "3 minutes", "5 minutes", "10 minutes", "15 minutes", "30 minutes", "Never"].map(String::from).to_vec() } else { ["5 minutes", "10 minutes", "15 minutes", "30 minutes", "1 hour", "Never"].map(String::from).to_vec() };
        let cur = self.with(|s| if screen { s.screen } else { s.sleep });
        (list, Some(cur))
    }
    fn power_timeout_text(&self, t: power::Timeout) -> String {
        let (l, c) = self.power_timeouts(t);
        c.and_then(|c| l.get(c).cloned()).unwrap_or_default()
    }
    fn power_set_timeout(&self, t: power::Timeout, i: usize) {
        let screen = matches!(t, power::Timeout::Screen);
        self.note(format!("power_set_timeout screen={screen} {i}"));
        self.with(|s| if screen { s.screen = i } else { s.sleep = i });
    }
    fn temp_text(&self) -> String {
        "2.4 GB".into()
    }
    fn temp_measured(&self) -> bool {
        self.with(|s| s.temp_ready)
    }
    fn temp_measure(&self, _done: Ping) {}
    fn temp_clean(&self, _done: Note) {
        self.note("temp_clean");
    }
    fn bin_bytes(&self) -> u64 {
        self.with(|s| s.bin)
    }
    fn bin_empty(&self, _owner: isize) -> bool {
        self.note("bin_empty");
        self.with(|s| s.bin = 0);
        true
    }

    fn net_adapters(&self) -> Vec<net::Adapter> {
        self.with(|s| {
            s.adapters
                .iter()
                .map(|a| net::Adapter { name: a.name.clone(), desc: a.desc.clone(), wifi: a.wifi, up: a.up, speed: a.speed, ipv4: a.ipv4.clone(), ipv6: a.ipv6.clone(), gateway: a.gateway.clone(), dns: a.dns.clone(), mac: a.mac.clone(), traffic: a.traffic, dhcp: a.dhcp, internet: a.internet })
                .collect()
        })
    }
    fn wifi_radio(&self) -> Option<(bool, bool)> {
        self.with(|s| s.radio)
    }
    fn wifi_list(&self) -> Vec<wifi::Net> {
        self.with(|s| s.nets.clone())
    }
    fn wifi_scan(&self) {
        self.note("wifi_scan");
    }
    fn wifi_set_radio(&self, on: bool) {
        self.note(format!("wifi_set_radio {on}"));
        self.with(|s| s.radio = s.radio.map(|r| (on, r.1)));
    }
    fn wifi_connect(&self, profile: &str, _iface: &GUID) -> bool {
        self.note(format!("wifi_connect {profile}"));
        true
    }
    fn wifi_disconnect(&self, _iface: &GUID) -> bool {
        self.note("wifi_disconnect");
        true
    }
    fn wifi_forget(&self, profile: &str, _iface: Option<&GUID>) -> bool {
        self.note(format!("wifi_forget {profile}"));
        true
    }
    fn wifi_add_and_connect(&self, ssid: &str, _raw: &[u8], sec: wifi::Sec, key: &str, hidden: bool, _iface: Option<&GUID>) -> Result<String, String> {
        // the key is not written to the log: it only says how long it was
        self.note(format!("wifi_add_and_connect {ssid} {sec:?} key_len={} hidden={hidden}", key.len()));
        if sec.needs_key() && !(8..=63).contains(&key.len()) {
            return Err("Password: 8 to 63 characters".into());
        }
        Ok(ssid.to_string())
    }
    fn wifi_add_eap_and_connect(&self, ssid: &str, _raw: &[u8], auth: &str, user: &str, pass: &str, hidden: bool, _iface: Option<&GUID>) -> Result<String, String> {
        self.note(format!("wifi_add_eap_and_connect {ssid} {auth} user={user} pass_len={} hidden={hidden}", pass.len()));
        Ok(ssid.to_string())
    }
    fn vpns(&self) -> Vec<ext::Vpn> {
        self.with(|s| s.vpns.clone())
    }
    fn vpn_dial(&self, name: String, _pbk: Option<String>, _done: Note) {
        self.note(format!("vpn_dial {name}"));
        self.with(|s| s.vpns.iter_mut().filter(|v| v.name == name).for_each(|v| v.on = true));
    }
    fn vpn_hang_up(&self, name: String, _done: Note) {
        self.note(format!("vpn_hang_up {name}"));
        self.with(|s| s.vpns.iter_mut().filter(|v| v.name == name).for_each(|v| v.on = false));
    }
    fn proxy_text(&self) -> String {
        self.with(|s| if s.proxy.is_empty() { "not set".into() } else { s.proxy.clone() })
    }
    fn pac_text(&self) -> String {
        self.with(|s| if s.pac.is_empty() { "not set".into() } else { s.pac.clone() })
    }
    fn proxy_set(&self, pac: bool, v: &str) -> bool {
        self.note(format!("proxy_set pac={pac} {v}"));
        self.with(|s| {
            if pac {
                s.pac = v.to_string();
            } else {
                s.proxy = v.to_string();
                if !v.is_empty() {
                    s.reg.insert((ext::INET.to_string(), "ProxyEnable".to_string()), 1);
                }
            }
        });
        true
    }
    fn proxy_changed(&self) {
        self.note("proxy_changed");
    }

    fn programs(&self) -> Vec<ext::App> {
        self.with(|s| s.programs.clone())
    }
    fn uninstall(&self, program: &ext::App) -> bool {
        self.note(format!("uninstall {}", program.uninstall));
        true
    }
    fn wu_state(&self) -> wu::State {
        self.with(|s| s.wu.clone())
    }
    fn wu_extra(&self) -> WuExtra {
        self.with(|s| s.wu_extra.clone())
    }
    fn wu_cancel(&self) {
        self.note("wu_cancel");
        self.with(|s| {
            s.wu.phase = wu::Phase::Idle;
            s.wu.pct = 0.0;
            if s.wu.found.is_none() {
                s.wu.found = Some(Vec::new());
            }
        });
    }
    fn wu_schedule(&self, sch: wu::Sched) -> bool {
        self.note(format!("wu_schedule {sch:?}"));
        self.with(|s| s.wu.sched = Some(wu::plan((17, 46), sch).1));
        true
    }
    fn wu_unschedule(&self) -> bool {
        self.note("wu_unschedule");
        self.with(|s| s.wu.sched = None);
        true
    }
    fn wu_admin(&self) -> bool {
        false
    }
    fn restart_apps(&self) -> Vec<String> {
        ["File manager", "Task Manager", "Telegram", "Discord", "Spotify", "Notepad"].map(String::from).to_vec()
    }
    fn open_link(&self, target: &str) {
        self.note(format!("open_link {target}"));
    }
    fn restart_now(&self) -> bool {
        self.note("restart_now");
        true
    }
    fn wu_check(&self, _done: Ping) {
        self.note("wu_check");
        // the demo's search is over at once
        self.with(|s| s.wu.found = Some(demo_updates()));
    }
    fn wu_install(&self, ids: Vec<String>, _done: Ping) {
        self.note(format!("wu_install {}", ids.join(",")));
        self.with(|s| {
            let list: Vec<wu::Upd> = s.wu.found.clone().unwrap_or_default().into_iter().filter(|u| ids.contains(&u.id)).collect();
            s.wu_extra.restart |= list.iter().any(|u| u.restart);
            s.wu.found = s.wu.found.take().map(|f| f.into_iter().filter(|u| !ids.contains(&u.id)).collect());
            s.wu.run = list;
        });
    }

    fn menu_exts(&self) -> Option<Vec<menu::Entry>> {
        self.with(|s| s.menu.clone())
    }
    fn menu_set(&self, clsid: &str, on: bool) -> bool {
        self.note(format!("menu_set {clsid} {on}"));
        self.with(|s| s.menu.iter_mut().flatten().find(|e| e.clsid == clsid && e.lock == menu::Lock::Free && e.on != on).map(|e| e.on = on).is_some())
    }

    fn night_kelvin(&self) -> u32 {
        self.with(|s| s.night)
    }
    fn night_text(&self) -> String {
        match self.night_kelvin() {
            0 => "Off".into(),
            k => format!("{k} K"),
        }
    }
    fn night_set(&self, k: u32) {
        self.note(format!("night_set {k}"));
        self.with(|s| s.night = k);
    }
    fn reg_dword(&self, key: &str, name: &str) -> Option<u32> {
        self.with(|s| s.reg.get(&(key.to_string(), name.to_string())).copied())
    }
    fn reg_set_dword(&self, key: &str, name: &str, v: u32) -> bool {
        self.note(format!("reg_set_dword {name} {v}"));
        self.with(|s| s.reg.insert((key.to_string(), name.to_string()), v));
        true
    }
    fn announce_theme(&self) {
        self.note("announce_theme");
    }
    fn wallpaper_name(&self) -> String {
        self.with(|s| s.walls[s.wall].0.clone())
    }
    fn wallpaper_picker(&self, cx: &mut winrust_ui::frame::Cx) -> winrust_ui::widgets::picker::Picker {
        winrust_ui::widgets::picker::Picker::preview_images("Choose wallpaper", "Pictures", &crate::sys::WALLPAPER_EXTS, cx)
    }
    fn wallpaper_apply(&self, path: &std::path::Path) -> Result<(), ()> {
        if !crate::sys::wallpaper_extension(path) { return Err(()); }
        self.note(format!("wallpaper_apply {}", path.display()));
        Ok(())
    }
    fn wallpaper_pick(&self, _owner: isize) -> Result<bool, ()> {
        self.note("wallpaper_pick");
        Ok(true)
    }
    fn wallpapers(&self) -> Vec<Wall> {
        self.with(|s| s.walls.iter().enumerate().map(|(i, (label, fill))| Wall { label: label.clone(), fill: *fill, on: i == s.wall, pic: None }).collect())
    }
    fn windows_value(&self, name: &str) -> String {
        match name {
            "ProductName" => "Windows 10 Pro".into(),
            "DisplayVersion" => "24H2".into(),
            "CurrentBuild" => "26100".into(),
            _ => String::new(),
        }
    }
    fn ram_text(&self) -> String {
        "32 GB (31.3 GB usable)".into()
    }
    fn computer_name(&self) -> String {
        "ALEX-PC".into()
    }
    fn assoc_apps(&self, a: &Assoc) -> (Vec<DefApp>, Option<usize>) {
        let Some((group, list)) = demo_assoc(a) else { return (Vec::new(), None) };
        let cur = self.with(|s| s.assoc.get(group).copied().unwrap_or(0));
        (list.iter().map(|n| DefApp { name: (*n).into(), exe: format!("{}.exe", n.to_lowercase().replace(' ', "")) }).collect(), Some(cur))
    }
    fn assoc_pick(&self, a: &Assoc, i: usize, _owner: isize, _done: Note) {
        // The demo records a request without touching the registry or pretending a policy has already applied.
        let _ = demo_assoc(a);
        self.note(format!("assoc_pick {} {i}", a.name));
    }
    fn own_default(&self, k: DefKind) -> String {
        if k == DefKind::Files { "WinRust Explorer" } else { "WinRust Terminal" }.into()
    }
    fn about_info(&self) -> crate::more::AboutInfo {
        crate::more::AboutInfo {
            cpu: "AMD Ryzen 7 7840HS \u{b7} 3.8 GHz".into(),
            ram: "32 GB (31.3 GB usable)".into(),
            gpus: vec!["AMD Radeon 780M".into()],
            sys_type: "64-bit, x64 processor".into(),
            build: "26100.2314".into(),
            winrust: "0.5.9".into(),
            pc_pending: self.with(|s| s.pc_pending.clone()),
        }
    }
    fn rename_pc(&self, name: &str) -> Result<(), String> {
        self.note(format!("rename_pc {name}"));
        self.with(|s| {
            if s.deny_admin {
                return Err("Administrator rights are needed: run Settings as administrator".to_string());
            }
            s.pc_pending = Some(name.to_string());
            Ok(())
        })
    }
    fn user_name(&self) -> String {
        "Alex".into()
    }
    fn set_lang(&self, l: winrust_common::Lang) -> bool {
        self.note(format!("set_lang {l:?}"));
        self.with(|s| s.lang = l);
        true
    }
    fn wallpaper_select(&self, k: usize, _done: Note) {
        self.note(format!("wallpaper_select {k}"));
        self.with(|s| s.wall = k.min(s.walls.len() - 1));
    }
    fn wall_prepare(&self, _done: Ping) {}
    fn accent(&self) -> usize {
        self.with(|s| s.accent)
    }
    fn accent_set(&self, i: usize) {
        self.note(format!("accent_set {i}"));
        self.with(|s| s.accent = i.min(winrust_common::style::Accent::ALL.len() - 1));
    }
    fn opt_list(&self, o: Opt) -> (Vec<String>, Option<usize>) {
        let sec = |n: &[u32]| -> Vec<String> { n.iter().map(|&v| if v >= 60 { format!("{} min", v / 60) } else { format!("{v} s") }).collect() };
        let list: Vec<String> = match o {
            Opt::Toast => sec(&[5, 7, 15, 30, 60, 300]),
            Opt::LangKey => ["Alt + Shift", "Ctrl + Shift", "Win + Space only"].map(String::from).to_vec(),
            Opt::Hand => ["Left", "Right"].map(String::from).to_vec(),
            Opt::Wheel => ["1 line", "3 lines", "5 lines", "A whole screen"].map(String::from).to_vec(),
            Opt::Clock => ["24-hour \u{b7} 21:30", "12-hour \u{b7} 9:30 PM"].map(String::from).to_vec(),
            Opt::Date => DATE_PATS.iter().map(|p| fmt_date(p, 2026, 11, 27)).collect(),
            Opt::Week => ["Monday", "Sunday", "Saturday"].map(String::from).to_vec(),
            Opt::VideoFps => ["15", "24", "30"].map(String::from).to_vec(),
            Opt::Zone => ["(UTC+03:00) Istanbul", "(UTC+03:00) Moscow, St. Petersburg", "(UTC+05:00) Almaty", "(UTC+00:00) London", "(UTC\u{2212}05:00) New York"].map(String::from).to_vec(),
        };
        (list, Some(self.with(|s| s.opts.get(&format!("{o:?}")).copied().unwrap_or(0))))
    }
    fn opt_set(&self, o: Opt, i: usize) -> bool {
        self.note(format!("opt_set {o:?} {i}"));
        self.with(|s| {
            if s.deny_admin && matches!(o, Opt::Zone) {
                return false;
            }
            s.opts.insert(format!("{o:?}"), i);
            true
        })
    }
    fn gauge(&self, g: Gauge) -> Option<f32> {
        Some(self.with(|s| s.gauges[g as usize]))
    }
    fn gauge_set(&self, g: Gauge, v: f32) {
        self.note(format!("gauge_set {g:?} {v:.2}"));
        // the delay has four steps, as the real one
        let v = if g == Gauge::KeyDelay { (v * 3.0).round() / 3.0 } else { v };
        self.with(|s| s.gauges[g as usize] = v);
    }
    fn flag(&self, f: &Flag) -> Option<bool> {
        // Do not disturb and the file-picker override start off; everything else the demo does not know is allowed
        // WinRust is not installed on the demo machine unless the state says so ("about-update")
        self.with(|s| s.flags.get(&format!("{f:?}")).copied().or((*f != Flag::AutoUpdate).then_some(!matches!(f, Flag::Dnd | Flag::FilePicker | Flag::VideoWall))))
    }
    fn flag_set(&self, f: &Flag, on: bool) -> bool {
        self.note(format!("flag_set {f:?} {on}"));
        self.with(|s| {
            if s.deny_admin && matches!(f, Flag::AutoTime | Flag::Access(_, Who::Pc)) {
                return false;
            }
            // the installer, and the file-picker override's elevation, ask for administrator rights themselves: a declined
            // prompt changes nothing and is no error
            if s.deny_admin && matches!(f, Flag::AutoUpdate | Flag::FilePicker) {
                return true;
            }
            s.flags.insert(format!("{f:?}"), on);
            true
        })
    }
    fn notify_apps(&self) -> Vec<NotifyApp> {
        self.with(|s| s.notify.clone())
    }
    fn notify_set(&self, id: &str, mode: usize) -> bool {
        self.note(format!("notify_set {id} {mode}"));
        self.with(|s| s.notify.iter_mut().filter(|a| a.id == id).for_each(|a| a.mode = mode));
        true
    }
    fn consent(&self, cap: Cap) -> Consent {
        Consent { apps: self.with(|s| s.consent.iter().find(|c| c.0 == cap).map(|c| c.1.clone()).unwrap_or_default()) }
    }
    fn security(&self) -> Security {
        self.with(|s| s.security.clone())
    }
    fn quick_scan(&self, _done: Ping) {
        self.note("quick_scan");
        // the demo's scan is over at once
        self.with(|s| (s.security.scanning, s.security.scanned) = (false, true));
    }
    fn open_security(&self) {
        self.note("open_security");
    }
    fn layouts(&self) -> Vec<Layout> {
        [("\u{420}\u{443}\u{441}\u{441}\u{43a}\u{438}\u{439}", "\u{419}\u{426}\u{423}\u{41a}\u{415}\u{41d}", "RU"), ("English (US)", "QWERTY", "EN")].map(|(name, sub, tag)| Layout { name: name.into(), sub: sub.into(), tag: tag.into() }).to_vec()
    }
    fn clock_text(&self) -> String {
        let (h24, date) = self.with(|s| (s.opts.get("Clock").copied().unwrap_or(0) == 0, s.opts.get("Date").copied().unwrap_or(0)));
        format!("{}  \u{b7}  {}", if h24 { "09:14" } else { "9:14 AM" }, fmt_date(DATE_PATS[date.min(DATE_PATS.len() - 1)], 2026, 11, 27))
    }
    fn region_text(&self) -> String {
        "Russia".into()
    }
    fn numbers_text(&self) -> String {
        "1\u{a0}234,56 \u{b7} 1\u{a0}234,56 \u{20bd}".into()
    }
    fn time_server(&self) -> String {
        "Server: time.windows.com".into()
    }
    fn time_sync(&self, done: Note) {
        self.note("time_sync");
        done("Clock synced".into());
    }
    fn init(&self) {}
    fn start(&self, _hwnd: isize) {}
    fn identify(&self, mons: &[Mon]) {
        self.note(format!("identify {}", mons.len()));
    }
}
