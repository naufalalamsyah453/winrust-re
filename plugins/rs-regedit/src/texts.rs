//! Every text of the window, in the five languages. They go through `l`, which takes exactly five, so a missing one does not compile.
//! The type names in the Type column (REG_SZ ..), the roots and the keyboard keys are the same everywhere, as in the design.
use crate::model::{REG_BINARY, REG_DWORD, REG_EXPAND_SZ, REG_MULTI_SZ, REG_QWORD, REG_SZ};
use crate::ops::Refused;

fn l(ru: &'static str, en: &'static str, ja: &'static str, pt: &'static str, zh: &'static str) -> &'static str {
    t!(ru, en, ja: ja, pt: pt, zh: zh)
}

pub fn app() -> &'static str {
    l("Редактор реестра", "Registry Editor", "レジストリ エディター", "Editor do Registro", "注册表编辑器")
}
pub fn admin() -> &'static str {
    l("Запустить от имени администратора", "Run as administrator", "管理者として実行", "Executar como administrador", "以管理员身份运行")
}
pub fn admin_short() -> &'static str {
    l("Запустить от администратора", "Run as administrator", "管理者として実行", "Executar como administrador", "以管理员身份运行")
}
pub fn admin_tip() -> &'static str {
    l(
        "Без прав администратора менять можно только HKEY_CURRENT_USER",
        "Without administrator rights only HKEY_CURRENT_USER can be changed",
        "管理者権限がないと変更できるのは HKEY_CURRENT_USER だけです",
        "Sem direitos de administrador só é possível alterar HKEY_CURRENT_USER",
        "没有管理员权限时只能更改 HKEY_CURRENT_USER",
    )
}
pub fn key_path() -> &'static str {
    l("Путь раздела", "Key path", "キーのパス", "Caminho da chave", "项路径")
}
pub fn find() -> &'static str {
    l("Найти", "Find", "検索", "Localizar", "查找")
}
pub fn find_what() -> &'static str {
    l("Что искать", "Find what", "検索する文字列", "Localizar", "查找内容")
}
pub fn find_next() -> &'static str {
    l("Найти далее", "Find next", "次を検索", "Localizar próxima", "查找下一个")
}
pub fn stop() -> &'static str {
    l("Остановить", "Stop", "停止", "Parar", "停止")
}
pub fn close() -> &'static str {
    l("Закрыть", "Close", "閉じる", "Fechar", "关闭")
}
pub fn read_only() -> &'static str {
    l("Только чтение", "Read-only", "読み取り専用", "Somente leitura", "只读")
}
pub fn col_name() -> &'static str {
    l("Имя", "Name", "名前", "Nome", "名称")
}
pub fn col_type() -> &'static str {
    l("Тип", "Type", "種類", "Tipo", "类型")
}
pub fn col_data() -> &'static str {
    l("Данные", "Data", "データ", "Dados", "数据")
}
pub fn cancel() -> &'static str {
    l("Отмена", "Cancel", "キャンセル", "Cancelar", "取消")
}
pub fn new() -> &'static str {
    l("Создать", "New", "新規", "Novo", "新建")
}
pub fn who() -> &'static str {
    l("Кто", "Who", "ユーザー", "Quem", "用户")
}
pub fn full_control() -> &'static str {
    l("Полный доступ", "Full control", "フル コントロール", "Controle total", "完全控制")
}
pub fn read() -> &'static str {
    l("Чтение", "Read", "読み取り", "Leitura", "读取")
}
pub fn perm_note() -> &'static str {
    l(
        "В этой версии разрешения можно только смотреть: ошибка здесь может отнять доступ у самой системы.",
        "This version only shows permissions: a mistake here can lock Windows itself out.",
        "このバージョンではアクセス許可の表示のみです。ここでの誤りは Windows 自体を締め出すことがあります。",
        "Esta versão só mostra as permissões: um erro aqui pode deixar o próprio Windows sem acesso.",
        "此版本仅显示权限：此处出错可能会把 Windows 自身锁在外面。",
    )
}
pub fn restore() -> &'static str {
    l("Восстановить", "Restore", "復元", "Restaurar", "还原")
}
pub fn remove_string() -> &'static str {
    l("Убрать строку", "Remove string", "文字列を削除", "Remover cadeia", "删除字符串")
}
pub fn add_string() -> &'static str {
    l("Добавить строку", "Add string", "文字列を追加", "Adicionar cadeia", "添加字符串")
}
pub fn no_backups() -> &'static str {
    l("Копий пока нет", "No backups yet", "バックアップはまだありません", "Ainda não há cópias", "还没有备份")
}
pub fn backups_note() -> &'static str {
    l(
        "Копия создаётся перед каждым удалением и переименованием. Хранятся 20 последних.",
        "A copy is made before every delete and rename. The latest 20 are kept.",
        "削除や名前の変更の前に毎回コピーが作成されます。最新の 20 件が保持されます。",
        "Uma cópia é feita antes de cada exclusão e renomeação. As 20 mais recentes são mantidas.",
        "每次删除和重命名前都会创建副本。保留最近 20 个。",
    )
}
pub fn backups() -> &'static str {
    l("Резервные копии", "Backups", "バックアップ", "Cópias de segurança", "备份")
}
pub fn default_name() -> &'static str {
    l("(По умолчанию)", "(Default)", "(既定)", "(Padrão)", "(默认)")
}
pub fn not_set() -> &'static str {
    l("(значение не задано)", "(value not set)", "(値の設定なし)", "(valor não definido)", "(数值未设置)")
}

/// The editor's label for a type.
pub fn kind(k: u32) -> &'static str {
    match k {
        REG_SZ => l("Строка", "String", "文字列", "Cadeia de caracteres", "字符串"),
        REG_EXPAND_SZ => l("Расширяемая строка", "Expandable string", "展開可能な文字列", "Cadeia expansível", "可扩充字符串"),
        REG_DWORD => l("DWORD · 32 бита", "DWORD · 32 bit", "DWORD · 32 ビット", "DWORD · 32 bits", "DWORD · 32 位"),
        REG_QWORD => l("QWORD · 64 бита", "QWORD · 64 bit", "QWORD · 64 ビット", "QWORD · 64 bits", "QWORD · 64 位"),
        REG_MULTI_SZ => l("Мультистрока", "Multi-string", "複数行文字列", "Cadeia múltipla", "多字符串"),
        REG_BINARY => l("Двоичные данные", "Binary", "バイナリ", "Binário", "二进制"),
        _ => l("Байты", "Bytes", "バイト", "Bytes", "字节"),
    }
}

/// The rows of the New menu: the key, then the six types.
pub fn new_items() -> [&'static str; 7] {
    [
        l("Раздел", "Key", "キー", "Chave", "项"),
        l("Строка", "String", "文字列", "Cadeia de caracteres", "字符串"),
        l("DWORD (32 бита)", "DWORD (32 bit)", "DWORD (32 ビット)", "DWORD (32 bits)", "DWORD (32 位)"),
        l("QWORD (64 бита)", "QWORD (64 bit)", "QWORD (64 ビット)", "QWORD (64 bits)", "QWORD (64 位)"),
        l("Мультистрока", "Multi-string", "複数行文字列", "Cadeia múltipla", "多字符串"),
        l("Расширяемая строка", "Expandable string", "展開可能な文字列", "Cadeia expansível", "可扩充字符串"),
        l("Двоичные данные", "Binary", "バイナリ", "Binário", "二进制"),
    ]
}

pub fn menus() -> [&'static str; 3] {
    [l("Файл", "File", "ファイル", "Arquivo", "文件"), l("Правка", "Edit", "編集", "Editar", "编辑"), l("Избранное", "Favorites", "お気に入り", "Favoritos", "收藏夹")]
}
pub fn refresh() -> &'static str {
    l("Обновить", "Refresh", "最新の情報に更新", "Atualizar", "刷新")
}
pub fn import() -> &'static str {
    l("Импорт .reg…", "Import .reg…", ".reg のインポート…", "Importar .reg…", "导入 .reg…")
}
pub fn export() -> &'static str {
    l("Экспорт раздела…", "Export key…", "キーのエクスポート…", "Exportar chave…", "导出项…")
}
pub fn backups_menu() -> &'static str {
    l("Резервные копии…", "Backups…", "バックアップ…", "Cópias de segurança…", "备份…")
}
pub fn modify() -> &'static str {
    l("Изменить…", "Modify…", "修正…", "Modificar…", "修改…")
}
pub fn rename() -> &'static str {
    l("Переименовать…", "Rename…", "名前の変更…", "Renomear…", "重命名…")
}
pub fn delete() -> &'static str {
    l("Удалить…", "Delete…", "削除…", "Excluir…", "删除…")
}
pub fn permissions() -> &'static str {
    l("Разрешения…", "Permissions…", "アクセス許可…", "Permissões…", "权限…")
}
pub fn copy_path() -> &'static str {
    l("Копировать путь раздела", "Copy key path", "キー名のコピー", "Copiar caminho da chave", "复制项路径")
}
pub fn fav_this(on: bool) -> &'static str {
    if on { l("Убрать этот раздел", "Remove this key", "このキーを削除", "Remover esta chave", "移除此项") } else { l("Добавить этот раздел", "Add this key", "このキーを追加", "Adicionar esta chave", "添加此项") }
}
pub fn fav_toggle(on: bool) -> &'static str {
    if on {
        l("Убрать из избранного", "Remove from favorites", "お気に入りから削除", "Remover dos favoritos", "从收藏夹中移除")
    } else {
        l("Добавить в избранное", "Add to favorites", "お気に入りに追加", "Adicionar aos favoritos", "添加到收藏夹")
    }
}
pub fn fav_short(on: bool) -> &'static str {
    if on { fav_toggle(true) } else { l("В избранное", "Add to favorites", "お気に入りに追加", "Adicionar aos favoritos", "添加到收藏夹") }
}
pub fn nothing_yet() -> &'static str {
    l("Пока пусто", "Nothing here yet", "まだ何もありません", "Nada aqui ainda", "暂无内容")
}
pub fn new_key_menu() -> &'static str {
    l("Создать раздел", "New key", "新しいキー", "Nova chave", "新建项")
}
pub fn copy_name() -> &'static str {
    l("Копировать имя", "Copy name", "名前をコピー", "Copiar nome", "复制名称")
}
pub fn copy_data() -> &'static str {
    l("Копировать данные", "Copy data", "データをコピー", "Copiar dados", "复制数据")
}
pub fn find_opts() -> [&'static str; 3] {
    [l("Разделы", "Keys", "キー", "Chaves", "项"), l("Имена", "Names", "名前", "Nomes", "名称"), l("Данные", "Data", "データ", "Dados", "数据")]
}
pub fn searching(at: &str) -> String {
    tf!("Поиск в {}…", "Searching {}…", ja: "{} を検索中…", pt: "Pesquisando {}…", zh: "正在搜索 {}…", at)
}
pub fn hit_of(i: usize, n: usize, more: bool) -> String {
    let n = if more { format!("{n}+") } else { n.to_string() };
    tf!("{} из {}", "{} of {}", ja: "{1} 件中 {0} 件目", pt: "{} de {}", zh: "第 {} 个，共 {} 个", i, n)
}
pub fn no_more() -> &'static str {
    l("Больше совпадений нет", "No more matches", "これ以上見つかりません", "Não há mais correspondências", "没有更多匹配项")
}
pub fn nothing_found() -> &'static str {
    l("Ничего не найдено", "Nothing found", "見つかりませんでした", "Nada encontrado", "未找到")
}
pub fn search_stopped() -> &'static str {
    l("Поиск остановлен", "Search stopped", "検索を停止しました", "Pesquisa interrompida", "已停止搜索")
}

fn ru_form(n: usize, forms: [&'static str; 3]) -> &'static str {
    let (a, b) = (n % 10, n % 100);
    if a == 1 && b != 11 {
        forms[0]
    } else if (2..=4).contains(&a) && !(12..=14).contains(&b) {
        forms[1]
    } else {
        forms[2]
    }
}

pub fn values_n(n: usize) -> String {
    let one = n == 1;
    tf!("{} {}", "{} {}", ja: "値 {} 個{}", pt: "{} {}", zh: "{} 个值{}", n, match lang!() {
        winrust_common::Lang::Ru => ru_form(n, ["значение", "значения", "значений"]),
        winrust_common::Lang::Pt => if one { "valor" } else { "valores" },
        winrust_common::Lang::En => if one { "value" } else { "values" },
        _ => "",
    })
}
pub fn subkeys_n(n: usize) -> String {
    let one = n == 1;
    tf!("{} {}", "{} {}", ja: "サブキー {} 個{}", pt: "{} {}", zh: "{} 个子项{}", n, match lang!() {
        winrust_common::Lang::Ru => ru_form(n, ["подраздел", "подраздела", "подразделов"]),
        winrust_common::Lang::Pt => if one { "subchave" } else { "subchaves" },
        winrust_common::Lang::En => if one { "subkey" } else { "subkeys" },
        _ => "",
    })
}
pub fn bytes_n(n: usize) -> String {
    let one = n == 1;
    tf!("{} {}", "{} {}", ja: "{} バイト{}", pt: "{} {}", zh: "{} 字节{}", n, match lang!() {
        winrust_common::Lang::Ru => ru_form(n, ["байт", "байта", "байт"]),
        winrust_common::Lang::Pt => if one { "byte" } else { "bytes" },
        winrust_common::Lang::En => if one { "byte" } else { "bytes" },
        _ => "",
    })
}
/// "3 values · 1 subkey", under the key's name.
pub fn counts(v: usize, k: usize) -> String {
    format!("{} · {}", values_n(v), subkeys_n(k))
}
/// "3 values and 1 subkey", in a sentence.
pub fn counts_and(v: usize, k: usize) -> String {
    let and = l(" и ", " and ", "、", " e ", "和");
    format!("{}{and}{}", values_n(v), subkeys_n(k))
}

// ---- dialogs

pub fn rename_key() -> &'static str {
    l("Переименовать раздел", "Rename key", "キーの名前を変更", "Renomear chave", "重命名项")
}
pub fn rename_value() -> &'static str {
    l("Переименовать значение", "Rename value", "値の名前を変更", "Renomear valor", "重命名值")
}
pub fn new_key_title() -> &'static str {
    l("Новый раздел", "New key", "新しいキー", "Nova chave", "新建项")
}
pub fn new_value_title() -> &'static str {
    l("Новое значение", "New value", "新しい値", "Novo valor", "新建值")
}
pub fn rename_note() -> &'static str {
    l(
        "Перед переименованием раздел сохранится в резервные копии.",
        "The key is saved to backups before it is renamed.",
        "名前を変更する前に、キーはバックアップに保存されます。",
        "A chave é salva nas cópias antes de ser renomeada.",
        "重命名前，该项会保存到备份中。",
    )
}
pub fn name() -> &'static str {
    col_name()
}
pub fn create() -> &'static str {
    l("Создать", "Create", "作成", "Criar", "创建")
}
pub fn rename_button() -> &'static str {
    l("Переименовать", "Rename", "名前の変更", "Renomear", "重命名")
}
pub fn save() -> &'static str {
    l("Сохранить", "Save", "保存", "Salvar", "保存")
}
pub fn base_names() -> [&'static str; 2] {
    [l("Hex", "Hex", "16 進", "Hex", "十六进制"), l("Десятичное", "Decimal", "10 進", "Decimal", "十进制")]
}
pub fn other_base(hex_shown: bool, text: &str) -> String {
    if hex_shown {
        tf!("Десятичное: {}", "Decimal: {}", ja: "10 進数: {}", pt: "Decimal: {}", zh: "十进制：{}", text)
    } else {
        tf!("Шестнадцатеричное: {}", "Hexadecimal: {}", ja: "16 進数: {}", pt: "Hexadecimal: {}", zh: "十六进制：{}", text)
    }
}
pub fn enter_number() -> &'static str {
    l("Введите число", "Enter a number", "数値を入力してください", "Digite um número", "请输入数字")
}
pub fn hex_digits() -> &'static str {
    l("Только цифры 0–9 и буквы A–F", "Only digits 0–9 and letters A–F", "0–9 と A–F のみ使えます", "Somente dígitos 0–9 e letras A–F", "只能使用数字 0–9 和字母 A–F")
}
pub fn dec_digits() -> &'static str {
    l("Только цифры 0–9", "Only digits 0–9", "0–9 のみ使えます", "Somente dígitos 0–9", "只能使用数字 0–9")
}
pub fn above_max(max: &str) -> String {
    tf!("Больше максимума: {}", "Above the maximum: {}", ja: "最大値を超えています: {}", pt: "Acima do máximo: {}", zh: "超过最大值：{}", max)
}
pub fn bad_name() -> &'static str {
    l(
        "Имя не может быть пустым или содержать «\\»",
        "A name can’t be empty or contain “\\”",
        "名前を空にしたり “\\” を含めたりすることはできません",
        "Um nome não pode ficar vazio nem conter “\\”",
        "名称不能为空，也不能包含“\\”",
    )
}
pub fn value_exists() -> &'static str {
    l("Значение с таким именем уже есть", "A value with this name already exists", "同じ名前の値が既にあります", "Já existe um valor com este nome", "已存在同名的值")
}
pub fn key_exists() -> &'static str {
    l("Раздел с таким именем уже есть", "A key with this name already exists", "同じ名前のキーが既にあります", "Já existe uma chave com este nome", "已存在同名的项")
}
pub fn new_value_name() -> &'static str {
    l("Новое значение", "New Value", "新しい値", "Novo valor", "新值")
}
pub fn new_key_name() -> &'static str {
    l("Новый раздел", "New Key", "新しいキー", "Nova chave", "新项")
}
pub fn del_value_title(n: &str) -> String {
    tf!("Удалить значение «{}»?", "Delete the value “{}”?", ja: "値 “{}” を削除しますか?", pt: "Excluir o valor “{}”?", zh: "删除值“{}”?", n)
}
pub fn del_value_text(key: &str) -> String {
    tf!(
        "Оно будет удалено из раздела {}. Сначала раздел сохранится в копию; если сохранить не получится, ничего не удалится.",
        "It is removed from the key {}. The key is saved to a backup first; if saving fails, nothing is deleted.",
        ja: "キー {} から削除されます。先にキーがバックアップに保存され、保存できなかった場合は何も削除されません。",
        pt: "Ele é removido da chave {}. A chave é salva numa cópia primeiro; se não for possível salvar, nada é excluído.",
        zh: "它将从项 {} 中删除。会先将该项保存到备份；如果保存失败，则不删除任何内容。",
        key
    )
}
pub fn del_value_ok() -> &'static str {
    l("Удалить значение", "Delete value", "値を削除", "Excluir valor", "删除值")
}
pub fn del_key_title(n: &str) -> String {
    tf!("Удалить раздел «{}»?", "Delete the key “{}”?", ja: "キー “{}” を削除しますか?", pt: "Excluir a chave “{}”?", zh: "删除项“{}”?", n)
}
pub fn del_key_text(counts: &str) -> String {
    tf!(
        "Вместе с ним удалится всё внутри: {}. Сначала раздел сохранится в копию; если сохранить не получится, ничего не удалится.",
        "Everything inside goes with it: {}. The key is saved to a backup first; if saving fails, nothing is deleted.",
        ja: "中のものもすべて削除されます: {}。先にキーがバックアップに保存され、保存できなかった場合は何も削除されません。",
        pt: "Tudo o que está dentro vai junto: {}. A chave é salva numa cópia primeiro; se não for possível salvar, nada é excluído.",
        zh: "其中的所有内容都会一并删除：{}。会先将该项保存到备份；如果保存失败，则不删除任何内容。",
        counts
    )
}
pub fn del_key_ok() -> &'static str {
    l("Удалить раздел", "Delete key", "キーを削除", "Excluir chave", "删除项")
}
pub fn protected_title() -> &'static str {
    l("Этот раздел защищён", "This key is protected", "このキーは保護されています", "Esta chave está protegida", "此项受保护")
}
pub fn protected_text() -> &'static str {
    l(
        "Корневые разделы и их первый уровень, например HKEY_LOCAL_MACHINE\\SOFTWARE, нельзя удалять и переименовывать: без них Windows не запустится.",
        "Root keys and their first level, such as HKEY_LOCAL_MACHINE\\SOFTWARE, can’t be deleted or renamed: Windows doesn’t start without them.",
        "ルート キーとその直下のキー (HKEY_LOCAL_MACHINE\\SOFTWARE など) は削除も名前の変更もできません。これらがないと Windows は起動しません。",
        "Chaves raiz e o seu primeiro nível, como HKEY_LOCAL_MACHINE\\SOFTWARE, não podem ser excluídas nem renomeadas: o Windows não inicia sem elas.",
        "根项及其第一级（例如 HKEY_LOCAL_MACHINE\\SOFTWARE）不能删除或重命名：没有它们 Windows 无法启动。",
    )
}
pub fn got_it() -> &'static str {
    l("Понятно", "Got it", "了解", "Entendi", "知道了")
}
pub fn import_title() -> &'static str {
    l("Добавить этот файл в реестр?", "Add this file to the registry?", "このファイルをレジストリに追加しますか?", "Adicionar este arquivo ao Registro?", "将此文件添加到注册表?")
}
pub fn keys_n(n: usize) -> String {
    let one = n == 1;
    tf!("{} {}", "{} {}", ja: "キー {} 個{}", pt: "{} {}", zh: "{} 个项{}", n, match lang!() {
        winrust_common::Lang::Ru => ru_form(n, ["раздел", "раздела", "разделов"]),
        winrust_common::Lang::Pt => if one { "chave" } else { "chaves" },
        winrust_common::Lang::En => if one { "key" } else { "keys" },
        _ => "",
    })
}
pub fn import_text(keys: usize, values: usize, removes: usize, under: &str) -> String {
    let and = l(" и ", " and ", "と", " e ", "和");
    let (k, v) = (keys_n(keys), values_n(values));
    let mut s = tf!(
        "Он может изменить что угодно, в том числе настройки, без которых Windows не запустится. Импортируйте только файлы, которым доверяете. В файле: {}{}{} в {}.",
        "It can change anything, including settings Windows needs to start. Import only files you trust. The file holds {}{}{} under {}.",
        ja: "Windows の起動に必要な設定を含め、何でも変更できます。信頼できるファイルだけをインポートしてください。このファイルには {3} の下に {0}{1}{2}があります。",
        pt: "Ele pode alterar qualquer coisa, inclusive configurações de que o Windows precisa para iniciar. Importe somente arquivos confiáveis. O arquivo contém {}{}{} em {}.",
        zh: "它可以更改任何内容，包括 Windows 启动所需的设置。只导入你信任的文件。此文件在 {3} 下包含 {0}{1}{2}。",
        k, and, v, under
    );
    if removes > 0 {
        s += " ";
        s += &tf!("Ещё он удаляет разделов и значений: {}.", "It also deletes {} keys or values.", ja: "さらに {} 個のキーまたは値を削除します。", pt: "Também exclui {} chaves ou valores.", zh: "它还会删除 {} 个项或值。", removes);
    }
    s
}
pub fn import_ok() -> &'static str {
    l("Добавить в реестр", "Add to registry", "レジストリに追加", "Adicionar ao Registro", "添加到注册表")
}
pub fn import_bad_title() -> &'static str {
    l("Не удаётся импортировать файл", "Can’t import this file", "このファイルをインポートできません", "Não é possível importar este arquivo", "无法导入此文件")
}
pub fn import_bad_text(line: usize) -> String {
    tf!(
        "Строка {} не похожа на запись файла реестра. В реестре ничего не изменено.",
        "Line {} is not what a registry file holds. Nothing in the registry was changed.",
        ja: "{} 行目はレジストリ ファイルの内容ではありません。レジストリは変更されていません。",
        pt: "A linha {} não é o que um arquivo de registro contém. Nada no Registro foi alterado.",
        zh: "第 {} 行不是注册表文件的内容。注册表未做任何更改。",
        line
    )
}
pub fn perms_title(k: &str) -> String {
    tf!("Разрешения: {}", "Permissions: {}", ja: "アクセス許可: {}", pt: "Permissões: {}", zh: "权限：{}", k)
}
pub fn not_edited() -> &'static str {
    l(
        "Этот тип только показывается и сохраняется, не правится",
        "This type is shown and kept, not edited",
        "この種類は表示と保持のみで、編集はできません",
        "Este tipo é mostrado e mantido, não editado",
        "此类型仅显示和保留，不可编辑",
    )
}

// ---- toasts

pub fn saved() -> &'static str {
    l("Значение сохранено", "Value saved", "値を保存しました", "Valor salvo", "已保存值")
}
pub fn key_renamed() -> &'static str {
    l("Раздел переименован, копия сохранена", "Key renamed, a copy was saved", "キーの名前を変更し、コピーを保存しました", "Chave renomeada, uma cópia foi salva", "已重命名项，并保存了副本")
}
pub fn value_renamed() -> &'static str {
    l("Значение переименовано, копия раздела сохранена", "Value renamed, a copy of the key was saved", "値の名前を変更し、キーのコピーを保存しました", "Valor renomeado, uma cópia da chave foi salva", "已重命名值，并保存了该项的副本")
}
pub fn key_deleted() -> &'static str {
    l("Раздел удалён, копия сохранена", "Key deleted, a copy was saved", "キーを削除し、コピーを保存しました", "Chave excluída, uma cópia foi salva", "已删除项，并保存了副本")
}
pub fn value_deleted() -> &'static str {
    l("Значение удалено, копия раздела сохранена", "Value deleted, a copy of the key was saved", "値を削除し、キーのコピーを保存しました", "Valor excluído, uma cópia da chave foi salva", "已删除值，并保存了该项的副本")
}
pub fn restored() -> &'static str {
    l("Восстановлено из копии", "Restored from the backup", "バックアップから復元しました", "Restaurado da cópia", "已从备份还原")
}
pub fn path_copied() -> &'static str {
    l("Путь скопирован", "Path copied", "パスをコピーしました", "Caminho copiado", "已复制路径")
}
pub fn name_copied() -> &'static str {
    l("Имя скопировано", "Name copied", "名前をコピーしました", "Nome copiado", "已复制名称")
}
pub fn data_copied() -> &'static str {
    l("Данные скопированы", "Data copied", "データをコピーしました", "Dados copiados", "已复制数据")
}
pub fn refreshed() -> &'static str {
    l("Обновлено", "Refreshed", "最新の情報に更新しました", "Atualizado", "已刷新")
}
pub fn fav_done(added: bool) -> &'static str {
    if added {
        l("Добавлено в избранное", "Added to favorites", "お気に入りに追加しました", "Adicionado aos favoritos", "已添加到收藏夹")
    } else {
        l("Убрано из избранного", "Removed from favorites", "お気に入りから削除しました", "Removido dos favoritos", "已从收藏夹中移除")
    }
}
pub fn no_such_key() -> &'static str {
    l("Такого раздела нет", "There is no such key", "そのキーはありません", "Essa chave não existe", "没有这个项")
}
pub fn needs_admin() -> &'static str {
    l("Нужны права администратора", "This needs administrator rights", "管理者権限が必要です", "Isto requer direitos de administrador", "需要管理员权限")
}
pub fn default_no_rename() -> &'static str {
    l("Значение по умолчанию нельзя переименовать", "The default value can’t be renamed", "既定の値の名前は変更できません", "O valor padrão não pode ser renomeado", "默认值不能重命名")
}
pub fn exported(file: &str) -> String {
    tf!("Сохранено: {}", "Saved {}", ja: "{} を保存しました", pt: "Salvo: {}", zh: "已保存 {}", file)
}
pub fn imported(keys: usize, values: usize) -> String {
    let (k, v) = (keys_n(keys), values_n(values));
    tf!("Импортировано: {}, {}", "Imported {} and {}", ja: "{}と{}をインポートしました", pt: "Importados {} e {}", zh: "已导入 {} 和 {}", k, v)
}
pub fn not_elevated() -> &'static str {
    l(
        "Windows не перезапустил программу от имени администратора",
        "Windows did not restart it as administrator",
        "管理者として再起動できませんでした",
        "O Windows não o reiniciou como administrador",
        "Windows 未以管理员身份重新启动它",
    )
}
pub fn reg_files() -> &'static str {
    l("Файлы реестра", "Registration files", "登録ファイル", "Arquivos de registro", "注册文件")
}
pub fn all_files() -> &'static str {
    l("Все файлы", "All files", "すべてのファイル", "Todos os arquivos", "所有文件")
}

/// Why an action did nothing, for a toast.
pub fn refused(r: &Refused) -> String {
    match r {
        Refused::Protected => protected_title().into(),
        Refused::Exists => key_exists().into(),
        Refused::BadName => bad_name().into(),
        Refused::DefaultName => default_no_rename().into(),
        Refused::Missing => l("Этого уже нет", "It is no longer there", "もう存在しません", "Já não existe", "它已不存在").into(),
        Refused::Denied => needs_admin().into(),
        Refused::Backup(_) => l("Не удалось сохранить копию: ничего не изменено", "The backup could not be made: nothing was changed", "バックアップを作成できなかったため、何も変更していません", "Não foi possível fazer a cópia: nada foi alterado", "无法创建备份：未做任何更改").into(),
        Refused::Check => l("Копия не совпала с оригиналом: ничего не изменено", "The copy did not match: nothing was changed", "コピーが元と一致しなかったため、何も変更していません", "A cópia não corresponde ao original: nada foi alterado", "副本与原项不一致：未做任何更改").into(),
        Refused::Failed(e) => tf!("Не получилось: {}", "It didn’t work: {}", ja: "失敗しました: {}", pt: "Não funcionou: {}", zh: "操作失败：{}", e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn russian_counts_take_their_forms() {
        // the tests run in Russian (`lang!`)
        assert_eq!(counts(1, 2), "1 значение · 2 подраздела");
        assert_eq!(counts(11, 21), "11 значений · 21 подраздел");
        assert_eq!(bytes_n(22), "22 байта");
        assert_eq!(import_text(3, 11, 0, "HKEY_CURRENT_USER\\Software\\WinRust").rsplit(". ").next().unwrap(), "В файле: 3 раздела и 11 значений в HKEY_CURRENT_USER\\Software\\WinRust.");
    }
}

pub fn export_replace_title() -> &'static str {
    l("Заменить файл экспорта?", "Replace export file?", "エクスポートファイルを置き換えますか？", "Substituir arquivo exportado?", "替换导出文件？")
}
pub fn export_replace_note() -> &'static str {
    l("Будет заменён только выбранный файл. Если он изменится, запись будет отклонена.",
      "Only the selected file will be replaced. If it changes, the export will be refused.",
      "選択したファイルのみ置き換えます。ファイルが変更された場合はエクスポートを中止します。",
      "Somente o arquivo selecionado será substituído. Se ele mudar, a exportação será recusada.",
      "仅替换选中的文件。如果文件已更改，将拒绝导出。")
}
pub fn export_replace_ok() -> &'static str {
    l("Заменить", "Replace", "置き換える", "Substituir", "替换")
}
pub fn elevation_note() -> &'static str {
    l("Редактор запросит у Windows права администратора. Подтверждение или ввод учётных данных выполняется только в системном окне Windows.",
      "Registry Editor will request administrator access from Windows. Confirm or enter credentials only in the Windows security prompt.",
      "レジストリ エディターは Windows に管理者権限を要求します。確認や資格情報の入力は Windows のセキュリティ画面でのみ行ってください。",
      "O Editor do Registro solicitará acesso de administrador ao Windows. Confirme ou insira credenciais somente na janela de segurança do Windows.",
      "注册表编辑器将向 Windows 请求管理员权限。请仅在 Windows 安全提示中确认或输入凭据。")
}
pub fn elevation_continue() -> &'static str {
    l("Перейти к Windows", "Continue to Windows", "Windows へ進む", "Continuar no Windows", "继续前往 Windows")
}
pub fn elevation_cancelled() -> &'static str {
    l("Запрос прав отменён", "Administrator request cancelled", "管理者権限の要求がキャンセルされました", "Solicitação de administrador cancelada", "已取消管理员权限请求")
}
