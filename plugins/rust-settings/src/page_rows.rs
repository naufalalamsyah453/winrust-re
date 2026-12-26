//! The groups of the first pages, built from what `os()` says now: Display, Sound, Power & storage, Network, Bluetooth,
//! Apps, Personalization, About (the second round's pages are more.rs, Windows Update is wupage.rs), and what they keep
//! between two builds: the adapter whose details show, the radio, the programs read, the Apps page's order and search.

use super::*;

use std::cell::RefCell;

thread_local! { static EXPANDED: RefCell<Option<String>> = const { RefCell::new(None) } } // the adapter whose details show
thread_local! { pub(crate) static RADIO: std::cell::Cell<Option<(bool, bool)>> = const { std::cell::Cell::new(None) } }
thread_local! { static PROGRAMS: RefCell<Option<Vec<ext::App>>> = const { RefCell::new(None) } } // read when the Apps page opens
/// The times the "Pick a time" list of a scheduled restart offers.
pub const WU_TIMES: [&str; 6] = ["18:00", "20:00", "22:00", "23:30", "01:00", "04:00"];

thread_local! { pub(crate) static APP_SORT: std::cell::Cell<usize> = const { std::cell::Cell::new(0) } } // 0 name, 1 size, 2 install date

/// The ways the Apps page orders its list.
pub(crate) const APP_SORTS: [fn() -> &'static str; 3] = [|| t!("Названию", "Name"), || t!("Размеру", "Size"), || t!("Дате установки", "Install date")];

/// "612 MB", "1.2 GB" (KB in); empty when the installer did not say.
fn size_text(kb: u64) -> String {
    match kb {
        0 => String::new(),
        k if k >= 1 << 20 => format!("{:.1} GB", k as f64 / f64::from(1 << 20)),
        k => format!("{} MB", (k / 1024).max(1)),
    }
}

thread_local! { pub(crate) static APP_QUERY: RefCell<String> = const { RefCell::new(String::new()) } } // what the Apps page's own search box holds

/// The Apps page's own search box now holds `q` (the page shows the programs whose name or publisher has it).
pub fn set_app_query(q: &str) {
    APP_QUERY.with_borrow_mut(|a| *a = q.to_string());
}

/// Shows or hides the details of the adapter named `name`.
pub fn toggle_adapter(name: &str) {
    EXPANDED.with_borrow_mut(|e| *e = if e.as_deref() == Some(name) { None } else { Some(name.to_string()) });
}

/// The Apps page reads the installed programs again the next time it is built.
pub fn forget_programs() {
    PROGRAMS.with_borrow_mut(|p| *p = None);
}

/// The Wi-Fi switch: None (drawn disabled) without an adapter or with the hardware switch off.
fn radio_on() -> Option<bool> {
    RADIO.get().filter(|r| r.1).map(|r| r.0)
}

fn sound_muted() -> Option<bool> {
    os().audio_muted(false)
}

fn mic_muted() -> Option<bool> {
    os().audio_muted(true)
}

/// Lit bars (1..=4) for a WLAN signal quality (0..=100).
pub fn bars(q: u32) -> u32 {
    match q {
        0..=19 => 1,
        20..=44 => 2,
        45..=69 => 3,
        _ => 4,
    }
}

fn wifi_note(n: &wifi::Net) -> String {
    use wifi::Sec::*;
    match (n.connected, &n.profile, n.sec) {
        (true, ..) => t!("Подключено  ·  интернет", "Connected  ·  Internet", ja: "接続済み  ·  インターネット", pt: "Conectado  ·  Internet", zh: "已连接  ·  Internet").into(),
        (_, Some(_), _) => t!("Сохранена", "Saved", ja: "保存済み", pt: "Salva", zh: "已保存").into(),
        (_, _, None) if n.eap.is_some() => t!("Корпоративная (802.1X)  ·  имя и пароль", "Enterprise (802.1X)  ·  user name and password", ja: "エンタープライズ (802.1X)  ·  ユーザー名とパスワード", pt: "Empresarial (802.1X)  ·  nome de usuário e senha", zh: "企业级 (802.1X)  ·  用户名和密码").into(),
        (_, _, None) => t!("Корпоративная, сертификатом: не поддерживается", "Enterprise with certificates: not supported", ja: "証明書を使うエンタープライズ: 非対応", pt: "Empresarial com certificados: sem suporte", zh: "证书认证的企业级网络：不支持").into(),
        (_, _, Some(Open | Owe)) => t!("Открытая сеть", "Open network", ja: "オープン ネットワーク", pt: "Rede aberta", zh: "开放网络").into(),
        (_, _, Some(s)) => {
            let kind = match s {
                Wep { .. } => "WEP",
                Wpa { .. } => "WPA",
                Wpa3 => "WPA3",
                _ => "WPA2",
            };
            tf!("Защищена  ·  {}", "Secured  ·  {}", ja: "セキュリティ保護あり  ·  {}", pt: "Protegida  ·  {}", zh: "已加密  ·  {}", kind)
        }
    }
}

/// The status card of the Network page: how this PC is connected, or what to do about it.
#[must_use]
pub fn network_hero(adapters: &[net::Adapter], radio: Option<(bool, bool)>, connected: Option<&wifi::Net>, air: Option<bool>) -> Hero {
    let online = |a: &&net::Adapter| a.up && a.internet != Some(false);
    let line = |a: &net::Adapter, first: &str| {
        let ip = a.ipv4.first().map(|(ip, _)| ip.to_string());
        [Some(first.to_string()), net::speed_text(a.speed), ip, Some(t!("Интернет", "Internet").to_string())].into_iter().flatten().collect::<Vec<_>>().join(" \u{b7} ")
    };
    if let Some(a) = adapters.iter().filter(|a| !a.wifi).find(online) {
        return Hero { d: look::ETHERNET, tone: Tone::Good, title: t!("Подключено по Ethernet", "Connected via Ethernet").into(), sub: line(a, &a.desc), act: None };
    }
    if let Some(a) = adapters.iter().filter(|a| a.wifi).find(online) {
        let first = connected.map_or_else(|| a.name.clone(), |n| n.ssid.clone());
        return Hero { d: look::WIFI, tone: Tone::Good, title: t!("Подключено по Wi-Fi", "Connected via Wi-Fi").into(), sub: line(a, &first), act: None };
    }
    let (sub, act) = if air == Some(true) {
        (t!("Включён режим «в самолёте»", "Airplane mode is on").to_string(), Some((t!("Выключить режим «в самолёте»", "Turn off airplane mode").to_string(), Op::Air)))
    } else if radio.is_none() {
        (t!("Подключите сетевой кабель", "Plug in a network cable").to_string(), None)
    } else if radio.is_some_and(|r| r.0 && r.1) {
        (t!("Выберите сеть Wi-Fi ниже или подключите кабель", "Pick a Wi-Fi network below or plug in a cable").to_string(), None)
    } else {
        (t!("Включите Wi-Fi или подключите сетевой кабель", "Turn on Wi-Fi or plug in a network cable").to_string(), radio.is_some_and(|r| r.1).then(|| (t!("Включить Wi-Fi", "Turn on Wi-Fi").to_string(), Op::Radio)))
    };
    Hero { d: look::WIFI_OFF, tone: Tone::Bad, title: t!("Нет подключения", "Not connected").into(), sub, act }
}

pub(crate) fn network_rows() -> Vec<Group> {
    let o = os();
    let (adapters, radio) = (o.net_adapters(), o.wifi_radio());
    RADIO.set(radio);
    let nets = if radio.is_some() { o.wifi_list() } else { vec![] };
    let air = o.bt_state().air;
    let mut gs = vec![Group::new(t!("Состояние", "Status")).extra(Extra::Hero(network_hero(&adapters, radio, nets.iter().find(|n| n.connected), air)))];
    if !adapters.is_empty() {
        let rows = adapters
            .into_iter()
            .map(|a| {
                let open = EXPANDED.with_borrow(|e| e.as_deref() == Some(a.name.as_str()));
                let (tone, tile) = if a.up && a.internet != Some(false) { (Tone::Good, Tile::Lit(if a.wifi { look::WIFI } else { look::ETHERNET })) } else { (Tone::Dim, Tile::Quiet(if a.wifi { look::WIFI } else { look::ETHERNET })) };
                let sub = format!("{}  ·  {}", a.status(), a.summary());
                Line::new(Row::Adapter(a, open)).subtitle(sub).tone(tone).tile(tile)
            })
            .collect();
        gs.push(Group::new(t!("Подключения", "Connections", ja: "接続", pt: "Conexões", zh: "连接")).rows(rows));
    }
    if let Some((_, hw)) = radio {
        let label: String = if hw { "Wi-Fi".into() } else { t!("Wi-Fi выключен кнопкой на устройстве", "Wi-Fi is off by the hardware switch", ja: "Wi-Fi がハードウェア スイッチでオフになっています", pt: "O Wi-Fi está desligado pela chave de hardware", zh: "Wi-Fi 已被硬件开关关闭").into() };
        let on = radio_on().unwrap_or(false) && air != Some(true);
        let sub = if air == Some(true) { t!("Включён режим «в самолёте»", "Airplane mode is on").to_string() } else if on { nets.iter().find(|n| n.connected).map_or_else(|| t!("Нет подключения", "Not connected").to_string(), |n| tf!("Подключено к {}", "Connected to {}", n.ssid)) } else { t!("Выключен", "Off").to_string() };
        let mut g = Group::new("Wi-Fi").rows(vec![Line::new(Row::Switch(label, radio_on, Op::Radio)).key("wifi-radio").subtitle(sub).tile(Tile::Solid(look::WIFI, 0x2f7bf6))]);
        if air == Some(true) {
            g = g.note(t!("Выключен в режиме «в самолёте»", "Off in airplane mode"));
        }
        gs.push(g);
        if on {
            let mut rows: Vec<Line> = nets
                .into_iter()
                .take(12)
                .map(|n| {
                    let note = wifi_note(&n);
                    let (tile, tone) = if n.connected { (Tile::Lit(look::WIFI), Tone::Good) } else { (Tile::Quiet(look::WIFI), Tone::Dim) };
                    let (q, lock, w, key) = (bars(n.quality), n.sec.is_none_or(|s| s.needs_key()), if n.connected { 600 } else { 500 }, format!("wifi:{}", n.ssid));
                    let mut l = Line::new(Row::Wifi(n, note.clone())).key(key).subtitle(note).tone(tone).tile(tile).weight(w);
                    (l.bars, l.lock) = (Some(q), lock);
                    l
                })
                .collect();
            rows.sort_by_key(|l| !matches!(&l.row, Row::Wifi(n, _) if n.connected));
            if radio.is_some_and(|r| r.0 && r.1) {
                rows.push(Line::new(Row::Cycle(t!("Другая сеть…", "Other network…", ja: "その他のネットワーク…", pt: "Outra rede…", zh: "其他网络…").into(), String::new, Op::Hidden)).key("wifi:other").subtitle(t!("Скрытая сеть: введите её имя", "Hidden network: type its name")).tile(Tile::Quiet(look::PLUS)));
            }
            gs.push(Group::new(t!("Сети", "Networks")).note(t!("Правый клик по сохранённой сети: забыть", "Right click a saved network to forget it")).act(t!("Обновить", "Refresh"), false, GAct::WifiRefresh).rows(rows));
        }
    } else {
        gs.push(Group::new("Wi-Fi").empty(t!("В этом ПК нет адаптера Wi-Fi · USB-адаптер добавит его", "No Wi-Fi adapter in this PC \u{b7} a USB Wi-Fi adapter adds one")));
    }
    let vpns = o.vpns();
    let mut g = Group::new(t!("VPN-подключения", "VPN connections", ja: "VPN 接続", pt: "Conexões VPN", zh: "VPN 连接"));
    if vpns.is_empty() {
        g = g.empty(t!("не настроены", "none set up", ja: "未設定", pt: "nenhuma configurada", zh: "尚未设置"));
    }
    let rows = vpns
        .into_iter()
        .map(|v| {
            let state = if v.on { t!("Подключено", "Connected", ja: "接続済み", pt: "Conectado", zh: "已连接") } else { t!("Отключено", "Disconnected", ja: "切断", pt: "Desconectado", zh: "已断开") };
            let (tone, tile) = if v.on { (Tone::Good, Tile::Lit(look::SHIELD)) } else { (Tone::Dim, Tile::Quiet(look::SHIELD)) };
            Line::new(Row::Item(v.name.clone(), state.into(), Cmd::Vpn(v))).subtitle(state).tone(tone).tile(tile)
        })
        .collect();
    gs.push(g.rows(rows));
    let proxy_row = toggle_row(t!("Использовать прокси-сервер", "Use a proxy server", ja: "プロキシ サーバーを使う", pt: "Usar um servidor proxy", zh: "使用代理服务器"), ext::INET, "ProxyEnable", 1, 0);
    let proxy_on = is_on(o.reg_dword(ext::INET, "ProxyEnable"), 1, 0);
    let mut rows = vec![Line::new(proxy_row).key("proxy").subtitle(if proxy_on { o.proxy_text() } else { t!("Выключен", "Off").to_string() })];
    if proxy_on {
        rows.push(Line::new(Row::Cycle(t!("Адрес прокси-сервера", "Proxy address", ja: "プロキシ アドレス", pt: "Endereço do proxy", zh: "代理地址").into(), proxy_text, Op::Proxy)).key("proxy-addr"));
        rows.push(Line::new(Row::Cycle(t!("Скрипт настройки (PAC)", "Setup script (PAC)", ja: "セットアップ スクリプト (PAC)", pt: "Script de configuração (PAC)", zh: "设置脚本 (PAC)").into(), pac_text, Op::Pac)).key("pac-addr"));
    }
    gs.push(Group::new(t!("Прокси-сервер", "Proxy", ja: "プロキシ", pt: "Proxy", zh: "代理")).rows(rows));
    gs
}

pub(crate) fn toggle_row(label: &str, key: &'static str, name: &'static str, on_when: u32, default: u32) -> Row {
    Row::Toggle { label: label.into(), key, name, on_when, default }
}

pub(crate) fn display_rows() -> Vec<Group> {
    let o = os();
    let layout = o.display_layout();
    let mut gs = vec![];
    if layout.len() > 1 {
        gs.push(Group::new(t!("Дисплеи", "Displays", ja: "ディスプレイ", pt: "Telas", zh: "显示器")).note(tf!("подключено: {}", "{} connected", layout.len())).extra(Extra::Arrange));
    }
    if o.display_connected() > 1 {
        gs.push(Group::new(t!("Несколько экранов", "Multiple displays", ja: "複数のディスプレイ", pt: "Várias telas", zh: "多显示器")).rows(vec![Line::new(Row::Cycle(t!("Когда подключено два экрана", "When two displays are connected").into(), topo_text, Op::Topology)).key("topology")]));
    }
    let (n, name) = o.display_monitor_info().map_or((1, String::new()), |(n, _, name, _)| (n, name));
    let mut rows = vec![
        Line::new(Row::Cycle(t!("Разрешение", "Resolution", ja: "解像度", pt: "Resolução", zh: "分辨率").into(), res_text, Op::Res)),
        Line::new(Row::Cycle(t!("Частота обновления", "Refresh rate", ja: "リフレッシュ レート", pt: "Taxa de atualização", zh: "刷新率").into(), hz_text, Op::Hz)),
        Line::new(Row::Cycle(t!("Масштаб", "Scale", ja: "拡大縮小", pt: "Escala", zh: "缩放").into(), scale_text, Op::Scale)),
        Line::new(Row::Cycle(t!("Ориентация", "Orientation", ja: "向き", pt: "Orientação", zh: "方向").into(), orient_text, Op::Orient)),
    ];
    if o.display_hdr().is_some() {
        rows.push(Line::new(Row::Switch(t!("HDR", "HDR", ja: "HDR", pt: "HDR", zh: "HDR").into(), hdr_on, Op::Hdr)).subtitle(t!("Ярче блики в играх и видео, которые это поддерживают", "Brighter highlights in games and videos that support it")));
    }
    let mut main = Line::new(Row::Cycle(t!("Основной дисплей", "Main display", ja: "メイン ディスプレイ", pt: "Tela principal", zh: "主显示器").into(), primary_text, Op::Primary));
    if matches!(o.display_monitor_info(), Some((_, _, _, true))) {
        main.badge = Some((main.val.clone(), Tone::Accent));
    }
    rows.push(main);
    gs.push(Group::new(tf!("Дисплей {}", "Display {}", ja: "ディスプレイ {}", pt: "Tela {}", zh: "显示器 {}", n)).note(name).rows(rows));
    let mut colour = vec![Line::new(Row::Switch(t!("Ночной свет", "Night light", ja: "夜間モード", pt: "Luz noturna", zh: "夜间模式").into(), night_on, Op::Night)).subtitle(t!("Тёплые цвета меньше утомляют глаза вечером", "Warmer colours that are easier on the eyes at night")).tile(Tile::Soft(look::MOON, Tone::Warn))];
    if o.night_kelvin() != 0 {
        colour.push(Line::new(Row::Cycle(t!("Сила", "Strength").into(), night_text, Op::Night)).key("night-strength"));
    }
    gs.push(Group::new(t!("Цвет", "Colour", ja: "色", pt: "Cor", zh: "颜色")).rows(colour));
    gs
}

pub(crate) fn sound_rows() -> Vec<Group> {
    let o = os();
    let mut gs = vec![
        Group::new(t!("Вывод", "Output", ja: "出力", pt: "Saída", zh: "输出")).rows(vec![
            Line::new(Row::Cycle(t!("Устройство вывода", "Output device", ja: "出力デバイス", pt: "Dispositivo de saída", zh: "输出设备").into(), out_dev_text, Op::OutDev)),
            Line::new(Row::Slider(t!("Громкость", "Volume", ja: "音量", pt: "Volume", zh: "音量").into(), audio::Src::Out)).mute(Op::Mute, sound_muted().unwrap_or(false)),
        ]),
        Group::new(t!("Ввод", "Input", ja: "入力", pt: "Entrada", zh: "输入")).rows(vec![
            Line::new(Row::Cycle(t!("Устройство ввода", "Input device", ja: "入力デバイス", pt: "Dispositivo de entrada", zh: "输入设备").into(), in_dev_text, Op::InDev)),
            {
                let muted = mic_muted().unwrap_or(false);
                let l = Line::new(Row::Slider(t!("Микрофон", "Microphone", ja: "マイク", pt: "Microfone", zh: "麦克风").into(), audio::Src::Mic)).mute(Op::MicMute, muted);
                if muted { l.subtitle(t!("Выключен · приложения слышат тишину", "Muted \u{b7} apps hear silence")) } else { l }
            },
        ]),
    ];
    let apps = o.audio_apps();
    let mut g = Group::new(t!("Громкость приложений", "Volume per app", ja: "アプリごとの音量", pt: "Volume por app", zh: "应用音量")).note(t!("Приложения со звуком сейчас", "Apps with sound right now"));
    if apps.is_empty() {
        g = g.empty(t!("Приложений со звуком сейчас нет", "No apps are playing sound right now"));
    }
    g = g.rows(apps.into_iter().map(|(pid, name)| Line::new(Row::Slider(name, audio::Src::App(pid))).key(format!("app:{pid}")).tile(Tile::Quiet(look::SPEAKER))).collect());
    gs.push(g);
    gs
}

pub(crate) fn power_rows() -> Vec<Group> {
    let o = os();
    let bat = o.power_battery();
    let plan = Line::new(Row::Cycle(t!("Схема питания", "Power plan", ja: "電源プラン", pt: "Plano de energia", zh: "电源计划").into(), plan_text, Op::Plan));
    let drives = o
        .power_drives()
        .into_iter()
        .map(|(l, free, total)| {
            let used = total.saturating_sub(free);
            let share = if total == 0 { 0.0 } else { used as f32 / total as f32 };
            Drive {
                name: tf!("Диск {}:", "Drive {}:", ja: "ドライブ {}:", pt: "Unidade {}:", zh: "驱动器 {}:", l),
                txt: tf!("{} свободно из {}", "{} free of {}", ja: "{} 空き / {}", pt: "{} livres de {}", zh: "{} 可用，共 {}", power::size(free), power::size(total)),
                parts: vec![(share, Hue::Accent, tf!("Занято {}", "Used {}", power::size(used)))],
            }
        })
        .collect();
    let bin = o.bin_bytes();
    let temp_ready = o.temp_measured();
    let mut temp = Line::new(Row::Item(t!("Временные файлы (старше суток)", "Temporary files (older than a day)", ja: "一時ファイル (1 日以上前)", pt: "Arquivos temporários (com mais de um dia)", zh: "临时文件（超过一天）").into(), o.temp_text(), Cmd::CleanTemp)).subtitle(t!("Старше суток", "Older than a day"));
    temp.busy = !temp_ready;
    let recycle = Line::new(Row::Item(t!("Корзина", "Recycle Bin", ja: "ごみ箱", pt: "Lixeira", zh: "回收站").into(), if bin == 0 { t!("пуста", "empty", ja: "空", pt: "vazia", zh: "空").into() } else { power::size(bin) }, Cmd::EmptyBin)).subtitle(if bin == 0 { String::new() } else { power::size(bin) });
    vec![
        Group::new(if bat.is_some() { t!("Батарея", "Battery", ja: "バッテリー", pt: "Bateria", zh: "电池") } else { t!("Источник питания", "Power source") }).extra(Extra::Battery(bat)),
        Group::new(t!("Питание", "Power", ja: "電源", pt: "Energia", zh: "电源")).rows(vec![
            plan,
            Line::new(Row::Cycle(t!("Отключать экран через", "Turn screen off after", ja: "ディスプレイの電源を切るまでの時間", pt: "Desligar a tela após", zh: "在此时间后关闭屏幕").into(), screen_text, Op::Screen)),
            Line::new(Row::Cycle(t!("Переходить в сон через", "Sleep after", ja: "スリープするまでの時間", pt: "Suspender após", zh: "在此时间后进入睡眠").into(), sleep_text, Op::Sleep)),
        ]),
        Group::new(t!("Хранилище", "Storage", ja: "ストレージ", pt: "Armazenamento", zh: "存储")).extra(Extra::Drives(drives)),
        Group::new(t!("Очистка", "Clean up", ja: "ディスク クリーンアップ", pt: "Limpeza de disco", zh: "磁盘清理")).rows(vec![
            Line::new(toggle_row(t!("Контроль памяти (автоочистка)", "Storage Sense (auto cleanup)", ja: "ストレージ センサー (自動クリーンアップ)", pt: "Sensor de Armazenamento (limpeza automática)", zh: "存储感知（自动清理）"), STORAGE_SENSE, "01", 1, 0)).key("storage-sense").subtitle(t!("Сам удаляет временные файлы и старое из корзины", "Removes temporary files and old Recycle Bin items on its own")),
            temp,
            recycle,
        ]),
    ]
}

/// A glyph for a Bluetooth device, guessed from its name (the radio API gives no kind).
#[must_use]
pub fn device_icon(name: &str) -> &'static str {
    let n = name.to_lowercase();
    let has = |ks: &[&str]| ks.iter().any(|k| n.contains(k));
    if has(&["keyboard", "keychron", "k3", "mx keys"]) {
        "M3 7h18v10H3zM7 11h.01M11 11h.01M15 11h.01M8 14h8"
    } else if has(&["mouse", "master", "mx "]) {
        "M12 3a6 6 0 0 1 6 6v6a6 6 0 0 1-12 0V9a6 6 0 0 1 6-6zM12 7v3"
    } else if has(&["car", "jvc", "auto"]) {
        "M5 16l1.5-5h11L19 16M4 16h16v3H4zM7.5 17.5h.01M16.5 17.5h.01"
    } else if has(&["tab", "ipad"]) {
        "M6 3h12v18H6zM11.5 18h1"
    } else if has(&["buds", "airpods", "pods"]) {
        "M8 6a3 3 0 0 1 3 3v6H8a3 3 0 0 1 0-6zM16 6a3 3 0 0 0-3 3v6h3a3 3 0 0 0 0-6z"
    } else if has(&["wh-", "head", "wf-", "bose"]) {
        "M4 14v-2a8 8 0 0 1 16 0v2M4 14h3v6H5a1 1 0 0 1-1-1zM20 14h-3v6h2a1 1 0 0 0 1-1z"
    } else if has(&["speaker", "flip", "jbl", "boom"]) {
        "M7 3h10v18H7zM12 14a2.5 2.5 0 1 0 0 .01M12 7h.01"
    } else if has(&["pixel", "iphone", "galaxy s", "phone"]) {
        "M8 3h8v18H8zM11.5 18h1"
    } else {
        look::BLUETOOTH
    }
}

/// What kind of device a Bluetooth device is, guessed from its name as `device_icon` guesses its glyph (the radio API gives no kind).
#[must_use]
pub fn device_kind(name: &str) -> &'static str {
    let n = name.to_lowercase();
    let has = |ks: &[&str]| ks.iter().any(|k| n.contains(k));
    if has(&["keyboard", "keychron", "k3", "mx keys"]) {
        t!("Клавиатура", "Keyboard", ja: "キーボード", pt: "Teclado", zh: "键盘")
    } else if has(&["mouse", "master", "mx "]) {
        t!("Мышь", "Mouse", ja: "マウス", pt: "Mouse", zh: "鼠标")
    } else if has(&["buds", "airpods", "pods"]) {
        t!("Наушники-вкладыши", "Earbuds", ja: "イヤホン", pt: "Fones intra-auriculares", zh: "耳塞式耳机")
    } else if has(&["wh-", "head", "wf-", "bose"]) {
        t!("Наушники", "Headphones", ja: "ヘッドホン", pt: "Fones de ouvido", zh: "耳机")
    } else if has(&["car", "jvc", "auto"]) {
        t!("Автомагнитола", "Car audio", ja: "カーオーディオ", pt: "Áudio automotivo", zh: "车载音响")
    } else if has(&["speaker", "flip", "jbl", "boom"]) {
        t!("Колонка", "Speaker", ja: "スピーカー", pt: "Caixa de som", zh: "扬声器")
    } else if has(&["tab", "ipad"]) {
        t!("Планшет", "Tablet", ja: "タブレット", pt: "Tablet", zh: "平板电脑")
    } else if has(&["pixel", "iphone", "galaxy s", "phone"]) {
        t!("Телефон", "Phone", ja: "スマートフォン", pt: "Telefone", zh: "手机")
    } else {
        t!("Устройство Bluetooth", "Bluetooth device", ja: "Bluetooth デバイス", pt: "Dispositivo Bluetooth", zh: "蓝牙设备")
    }
}

pub(crate) fn bt_rows() -> Vec<Group> {
    let o = os();
    let s = o.bt_state();
    let on = s.bt == Some(true) && s.air != Some(true);
    let label: String = if s.bt.is_some() { "Bluetooth".into() } else { t!("Bluetooth: адаптера нет", "Bluetooth: no adapter", ja: "Bluetooth: アダプターなし", pt: "Bluetooth: sem adaptador", zh: "蓝牙：没有适配器").into() };
    let pc = o.computer_name();
    let sub = if s.air == Some(true) { t!("Выключен в режиме «в самолёте»", "Off in airplane mode").to_string() } else if on { tf!("Виден устройствам рядом как {}", "Visible to nearby devices as {}", pc) } else { t!("Выключен", "Off").to_string() };
    let mut gs = vec![Group::new("").rows(vec![
        Line::new(Row::Switch(label, bt_on, Op::Bt)).key("bt-radio").subtitle(sub).tile(Tile::Solid(look::BLUETOOTH, 0x2563eb)),
        Line::new(Row::Switch(t!("Режим «в самолёте»", "Airplane mode", ja: "機内モード", pt: "Modo avião", zh: "飞行模式").into(), air_on, Op::Air)).subtitle(t!("Выключает Wi-Fi и Bluetooth", "Turns off Wi-Fi and Bluetooth")).tile(Tile::Solid(look::PLANE, 0xf08c1a)),
    ])];
    let paired: Vec<Line> = s
        .paired
        .iter()
        .map(|d| {
            let st = if !on {
                t!("Bluetooth выключен", "Bluetooth is off")
            } else if d.connected {
                t!("Подключено", "Connected", ja: "接続済み", pt: "Conectado", zh: "已连接")
            } else {
                t!("Сопряжено · не подключено", "Paired \u{b7} not connected")
            };
            let live = on && d.connected;
            Line::new(Row::Item(d.name.clone(), st.into(), Cmd::BtUnpair(d.id.clone()))).key(format!("bt:{}", d.id)).subtitle(st).tone(if live { Tone::Good } else { Tone::Dim }).tile(if live { Tile::Lit(device_icon(&d.name)) } else { Tile::Quiet(device_icon(&d.name)) })
        })
        .collect();
    let none = paired.is_empty();
    gs.push(Group::new(t!("Сопряжённые устройства", "Paired devices", ja: "ペアリング済みデバイス", pt: "Dispositivos pareados", zh: "已配对设备")).rows(paired).empty(if none { t!("Сопряжённых устройств пока нет", "No paired devices yet") } else { "" }));
    if on {
        let near: Vec<Line> = s
            .nearby
            .iter()
            .filter(|d| !s.paired.iter().any(|p| p.id == d.id))
            .map(|d| Line::new(Row::Item(d.name.clone(), t!("Сопрячь", "Pair", ja: "ペアリング", pt: "Parear", zh: "配对").into(), Cmd::BtPair(d.id.clone()))).key(format!("near:{}", d.id)).subtitle(t!("Готово к сопряжению", "Ready to pair", ja: "ペアリングの準備ができました", pt: "Pronto para parear", zh: "可以配对")).tile(Tile::Quiet(device_icon(&d.name))))
            .collect();
        let mut g = Group::new(t!("Устройства поблизости", "Nearby devices", ja: "近くのデバイス", pt: "Dispositivos próximos", zh: "附近的设备")).act(if s.scanning { t!("Поиск", "Searching") } else { t!("Найти устройства", "Find devices", ja: "デバイスを検索", pt: "Procurar dispositivos", zh: "查找设备") }, s.scanning, GAct::Cmd(Cmd::BtScan));
        g.radar = s.scanning;
        g.empty = if !s.scanning && near.is_empty() { t!("Нажмите «Найти устройства» и переведите своё в режим сопряжения", "Press Find devices and put yours in pairing mode").into() } else { String::new() };
        gs.push(g.rows(near));
    }
    gs
}

pub(crate) fn apps_rows(q: &str) -> Vec<Group> {
    let list = PROGRAMS.with_borrow_mut(|p| p.get_or_insert_with(|| os().programs()).clone());
    let q = q.trim().to_lowercase();
    let shown: Vec<&ext::App> = list.iter().filter(|a| q.is_empty() || format!("{} {}", a.name, a.publisher).to_lowercase().contains(&q)).collect();
    let mut shown = shown;
    match APP_SORT.get() {
        1 => shown.sort_by_key(|a| std::cmp::Reverse(a.size_kb)),
        2 => shown.sort_by_key(|a| std::cmp::Reverse(a.date)),
        _ => {}
    }
    let rows = shown
        .iter()
        .take(400)
        .map(|a| {
            let sub = if a.publisher.is_empty() { a.version.clone() } else { format!("{} · {}", a.publisher, a.version) };
            // "612 MB · 21 Jul" at the right, as the design has it
            let val = [Some(size_text(a.size_kb)).filter(|s| !s.is_empty()), a.date.map(|(_, m, d)| format!("{d} {}", more::month_name(m as u8)))].into_iter().flatten().collect::<Vec<_>>().join(" \u{b7} ");
            Line::new(Row::Item(a.name.clone(), val, Cmd::Uninstall(Box::new((*a).clone())))).subtitle(sub).tile(Tile::Solid(look::APP_GRID, 0x6b7187))
        })
        .collect();
    let count = if q.is_empty() { String::new() } else { tf!("{} из {}", "{} of {}", ja: "{} / {}", pt: "{} de {}", zh: "{} / {}", shown.len(), list.len()) };
    let total: u64 = list.iter().map(|a| a.size_kb).sum();
    let mut head = Group::new(tf!("Приложений: {}", "{} apps", list.len())).extra(Extra::Search(count)).rows(vec![Line::new(Row::Cycle(t!("Сортировать по", "Sort by", ja: "並べ替え", pt: "Ordenar por", zh: "排序方式").into(), String::new, Op::AppSort)).key("app-sort")]);
    if total > 0 {
        head = head.note(tf!("{} всего", "{} in total", size_text(total)));
    }
    let mut g = Group::new("").rows(rows);
    if shown.is_empty() && !list.is_empty() {
        g = g.empty(tf!("Нет приложений по запросу «{}». Попробуйте часть названия или издателя.", "No apps match “{}”. Try part of the name or the publisher.", ja: "「{}」に一致するアプリはありません。名前または発行元の一部をお試しください。", pt: "Nenhum app corresponde a “{}”. Tente parte do nome ou do editor.", zh: "没有与“{}”匹配的应用。请尝试名称或发布者的一部分。", q));
    }
    vec![head, g]
}

/// The walls the window offers: only the demo has any.
fn wall_tiles() -> Vec<Wall> {
    os().wallpapers()
}

pub(crate) fn personal_rows() -> Vec<Group> {
    let o = os();
    vec![
        Group::new(t!("Фон рабочего стола", "Desktop background", ja: "デスクトップの背景", pt: "Plano de fundo", zh: "桌面背景")).note(o.wallpaper_name()).extra(Extra::Walls(wall_tiles())),
        Group::new(t!("Оформление", "Appearance", ja: "外観", pt: "Aparência", zh: "外观")).rows(vec![
            Line::new(toggle_row(t!("Тёмная тема для приложений", "Dark theme for apps", ja: "アプリのダーク テーマ", pt: "Tema escuro para apps", zh: "应用深色主题"), PERSONALIZE, "AppsUseLightTheme", 0, 1)).subtitle(t!("Это окно, файловый менеджер, диспетчер задач", "This window, the file manager, Task Manager")),
            Line::new(toggle_row(t!("Тёмная тема для системы", "Dark theme for the system", ja: "システムのダーク テーマ", pt: "Tema escuro para o sistema", zh: "系统深色主题"), PERSONALIZE, "SystemUsesLightTheme", 0, 1)).subtitle(t!("Панель, Пуск и уведомления", "The bar, Start and notifications")),
            Line::new(toggle_row(t!("Эффекты прозрачности", "Transparency effects", ja: "透明効果", pt: "Efeitos de transparência", zh: "透明效果"), PERSONALIZE, "EnableTransparency", 1, 1)),
            Line::new(toggle_row(t!("Акцентный цвет на заголовках окон", "Accent colour on title bars", ja: "タイトル バーにアクセント カラーを表示", pt: "Cor de destaque nas barras de título", zh: "标题栏上的强调色"), r"Software\Microsoft\Windows\DWM", "ColorPrevalence", 1, 0)),
            {
                let mut l = Line::new(Row::Cycle(t!("Акцентный цвет", "Accent colour", ja: "アクセント カラー", pt: "Cor de destaque", zh: "强调色").into(), String::new, Op::Accent)).key("accent");
                l.h = Some(48.0);
                l
            },
        ]),
        Group::new(t!("Язык", "Language", ja: "言語", pt: "Idioma", zh: "语言")).rows(vec![Line::new(Row::Cycle(t!("Язык интерфейса", "Interface language", ja: "表示言語", pt: "Idioma da interface", zh: "界面语言").into(), lang_text, Op::UiLang))]),
        Group::new(t!("Видеообои", "Video wallpaper", ja: "動画の壁紙", pt: "Plano de fundo em vídeo", zh: "视频壁纸")).rows(vec![
            Line::new(Row::Flag(t!("Видеообои на рабочем столе", "Video on the desktop", ja: "デスクトップで動画を再生", pt: "Vídeo na área de trabalho", zh: "在桌面上播放视频").into(), more::Flag::VideoWall)).key("video-wall").subtitle(t!("Останавливаются при полноэкранной программе, окне во весь экран, блокировке и экономии заряда", "Stops for a full-screen program, a maximized window, the lock screen and Battery Saver")),
            Line::new(Row::Item(t!("Видеофайл", "Video file", ja: "動画ファイル", pt: "Arquivo de vídeo", zh: "视频文件").into(), match o.video_file() { v if v.is_empty() => t!("Не выбран", "None chosen").to_string(), v => v }, Cmd::VideoFile)).key("video-file").subtitle(t!("MP4, MKV, WebM… короткий ролик в цикле; аппаратное декодирование, если есть", "MP4, MKV, WebM… a short loop; decoded by the graphics card when it can")),
            Line::new(Row::Item(t!("Обрезка и просмотр", "Trim and preview", ja: "トリミングとプレビュー", pt: "Cortar e visualizar", zh: "裁剪和预览").into(), String::new(), Cmd::VideoTrim)).key("video-trim").subtitle(t!("Выберите отрезок для цикла и посмотрите его; здесь же видно, если файл не воспроизводится", "Pick the part that loops and watch it; it also says why a file cannot be played")),
            Line::new(Row::Cycle(more::opt_label(more::Opt::VideoFps).into(), String::new, Op::Opt(more::Opt::VideoFps))).key("video-fps"),
        ]),
    ]
}

pub(crate) fn about_rows() -> Vec<Group> {
    let o = os();
    let reg = |n: &str| o.windows_value(n);
    let build: u32 = reg("CurrentBuild").parse().unwrap_or(0);
    let a = o.about_info();
    let info = |l: &str, v: String| Line::new(Row::Info(l.into(), v));
    let name = o.computer_name();
    let mut pc = Line::new(Row::Item(t!("Имя компьютера", "Computer name", ja: "コンピューター名", pt: "Nome do computador", zh: "计算机名").into(), t!("Переименовать", "Rename").into(), Cmd::Rename)).key("pcname");
    pc.sub = match &a.pc_pending {
        Some(n) => tf!("{} · после перезагрузки: {}", "{} \u{b7} after a restart: {}", name, n),
        None => name,
    };
    if a.pc_pending.is_some() {
        pc.tone = Tone::Warn;
    }
    let mut device = vec![pc];
    let mut push = |label: &str, v: String| {
        if !v.is_empty() {
            device.push(info(label, v));
        }
    };
    push(t!("Процессор", "Processor", ja: "プロセッサ", pt: "Processador", zh: "处理器"), a.cpu.clone());
    push(t!("Установленная память", "Installed memory", ja: "実装メモリ", pt: "Memória instalada", zh: "已安装的内存"), if a.ram.is_empty() { o.ram_text() } else { a.ram.clone() });
    for (i, g) in a.gpus.iter().enumerate() {
        let label = t!("Графика", "Graphics", ja: "グラフィックス", pt: "Gráficos", zh: "显卡");
        push(&if i == 0 { label.to_string() } else { format!("{label} {}", i + 1) }, g.clone());
    }
    push(t!("Тип системы", "System type", ja: "システムの種類", pt: "Tipo de sistema", zh: "系统类型"), a.sys_type.clone());
    let mut windows = vec![
        info(t!("Выпуск", "Edition", ja: "エディション", pt: "Edição", zh: "发行版"), os_name(&reg("ProductName"), build)),
        info(t!("Версия", "Version", ja: "バージョン", pt: "Versão", zh: "版本"), reg("DisplayVersion")),
        info(t!("Сборка", "Build", ja: "ビルド", pt: "Compilação", zh: "内部版本"), if a.build.is_empty() { reg("CurrentBuild") } else { a.build.clone() }),
    ];
    if !a.winrust.is_empty() {
        windows.push(info("WinRust", a.winrust.clone()));
    }
    // only where WinRust is installed: the installer keeps the choice, and is what changes it
    if o.flag(&more::Flag::AutoUpdate).is_some() {
        windows.push(Line::new(Row::Flag(t!("Обновлять автоматически", "Update automatically", ja: "自動的に更新する", pt: "Atualizar automaticamente", zh: "自动更新").into(), more::Flag::AutoUpdate)));
    }
    windows.push(Line::new(Row::Item("Font viewer".into(),String::new(),Cmd::Fonts)).key("font-viewer").subtitle("Every installed font family, set in itself, at several sizes"));
    windows.push(Line::new(Row::Item("Administration".into(),String::new(),Cmd::Administration)).key("admin-tools").subtitle("Services, scheduled tasks, resources, performance, computer, firewall and credentials"));
    windows.push(Line::new(Row::Flag(t!("Файловый диалог WinRust вместо встроенного", "WinRust file picker instead of the built-in one", ja: "既定のファイル選択の代わりに WinRust を使う", pt: "Seletor de arquivos do WinRust em vez do padrão", zh: "使用 WinRust 文件选择器替代系统自带").into(), more::Flag::FilePicker)).key("file-picker-override").subtitle(t!("Открывает запрос Windows (UAC); ничего не меняет в Защитнике Windows", "Shows Windows' own permission prompt (UAC); never touches Windows Security", ja: "Windows の確認(UAC)が表示されます。Windows セキュリティは変更しません", pt: "Mostra o próprio aviso do Windows (UAC); não altera a Segurança do Windows", zh: "将显示 Windows 自身的授权提示(UAC),不会更改 Windows 安全中心")));
    vec![Group::new(t!("Устройство", "Device", ja: "デバイス", pt: "Dispositivo", zh: "设备")).act(t!("Копировать", "Copy"), false, GAct::Copy).rows(device), Group::new("Windows").rows(windows)]
}
