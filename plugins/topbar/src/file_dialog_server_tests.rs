use super::*;
use windows::Win32::{
    System::{Com::{COINIT_APARTMENTTHREADED, CoInitializeEx}, SystemServices::SFGAO_FILESYSTEM},
    UI::Shell::{IFileDialog, IShellItem},
};

const EXE: &str = r"C:\Program Files\WinRust\topbar.exe";

fn com() {
    unsafe { let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED); }
}

#[test]
fn only_the_exact_server_command_counts_as_the_override() {
    let on = format!("\"{EXE}\" {SERVER_ARG}");
    assert!(override_active(Some(&on), EXE));
    assert!(override_active(Some(&on.to_uppercase()), EXE), "paths are not case sensitive");
    assert!(!override_active(None, EXE));
    assert!(!override_active(Some(r#""C:\Other\topbar.exe" --file-dialog-server"#), EXE), "another exe's override is not ours");
    assert!(!override_active(Some(&format!("\"{EXE}\"")), EXE));
    assert!(!override_active(Some(r#""notepad.exe""#), EXE));
}

#[test]
fn the_registry_key_and_the_class_are_the_file_open_dialog() {
    assert_eq!(FileOpenDialog, GUID::from_u128(0xDC1C5A9C_E88A_4dde_A5A1_60F82A20AEF7));
    assert_eq!(FileSaveDialog, GUID::from_u128(0xC0B4E2F3_BA21_4773_8DBA_335EC946EB8B));
    for (key, clsid) in [(OPEN_KEY, FileOpenDialog), (SAVE_KEY, FileSaveDialog)] {
        assert!(key.to_uppercase().contains(&format!("{clsid:?}").to_uppercase()));
        assert!(key.ends_with("LocalServer32"));
    }
    assert_eq!(cancelled().code().0 as u32, 0x8007_04C7);
}

#[test]
fn options_pick_the_mode() {
    assert_eq!(mode_for(0, false), (Mode::Open, false));
    assert_eq!(mode_for(FOS_ALLOWMULTISELECT.0, false), (Mode::Open, true));
    assert_eq!(mode_for(FOS_PICKFOLDERS.0, false), (Mode::Folder, false));
    assert_eq!(mode_for((FOS_PICKFOLDERS | FOS_ALLOWMULTISELECT).0, false), (Mode::Folder, true));
    // a save dialog is one name, whatever the options say
    assert_eq!(mode_for((FOS_PICKFOLDERS | FOS_ALLOWMULTISELECT).0, true), (Mode::Save, false));
}

#[test]
fn a_file_type_becomes_a_filter_and_all_files_stays_unfiltered() {
    let f = filter_from("Text and notes", "*.txt;*.MD").unwrap();
    assert_eq!((f.label.as_str(), f.extensions.as_slice()), ("Text and notes", ["txt".to_owned(), "md".to_owned()].as_slice()));
    assert!(filter_from("All files", "*.*").is_none());
    assert!(filter_from("Nothing", "").is_none());
}

#[test]
fn the_choice_decides_between_paths_and_cancel() {
    let one = vec![PathBuf::from(r"C:\a.txt")];
    let two = vec![PathBuf::from(r"C:\a.txt"), PathBuf::from(r"C:\b.txt")];
    assert_eq!(outcome(Choice::Open(one.clone()), Mode::Open, false), Some(one.clone()));
    assert_eq!(outcome(Choice::Open(two.clone()), Mode::Open, true), Some(two.clone()));
    assert_eq!(outcome(Choice::Open(two), Mode::Open, false), None, "a single-file dialog never gets a list");
    assert_eq!(outcome(Choice::Open(vec![]), Mode::Open, true), None);
    assert_eq!(outcome(Choice::Folder(PathBuf::from(r"C:\x")), Mode::Folder, false), Some(vec![PathBuf::from(r"C:\x")]));
    assert_eq!(outcome(Choice::Folder(PathBuf::from(r"C:\x")), Mode::Open, false), None);
    assert_eq!(outcome(Choice::Save(PathBuf::from(r"C:\new.txt")), Mode::Save, false), Some(vec![PathBuf::from(r"C:\new.txt")]));
    assert_eq!(outcome(Choice::Save(PathBuf::from(r"C:\new.txt")), Mode::Open, false), None, "an open dialog is never given a save name");
    assert_eq!(outcome(Choice::Cancel, Mode::Open, true), None);
    assert_eq!(outcome(Choice::System, Mode::Open, true), None, "there is no original dialog to hand over to");
}

#[test]
fn a_save_dialog_starts_with_the_system_defaults() {
    assert_eq!(default_options(false), (FOS_PATHMUSTEXIST | FOS_FILEMUSTEXIST | FOS_NOCHANGEDIR).0);
    assert_eq!(default_options(true), (FOS_PATHMUSTEXIST | FOS_NOCHANGEDIR | FOS_OVERWRITEPROMPT | FOS_NOREADONLYRETURN).0);
}

#[test]
fn a_saved_name_gets_the_default_extension_only_when_it_has_none() {
    assert_eq!(with_default_extension(PathBuf::from(r"C:\d\notes"), "txt"), PathBuf::from(r"C:\d\notes.txt"));
    assert_eq!(with_default_extension(PathBuf::from(r"C:\d\notes"), ".md"), PathBuf::from(r"C:\d\notes.md"), "the dot is optional");
    assert_eq!(with_default_extension(PathBuf::from(r"C:\d\notes.log"), "txt"), PathBuf::from(r"C:\d\notes.log"));
    assert_eq!(with_default_extension(PathBuf::from(r"C:\d\notes"), ""), PathBuf::from(r"C:\d\notes"));
    assert_eq!(with_default_extension(PathBuf::from(r"C:\d\notes"), "a/b"), PathBuf::from(r"C:\d\notes"), "a path is no extension");
}

#[test]
fn the_name_box_never_brings_a_folder_along() {
    assert_eq!(file_name_only("report.docx"), Some(PathBuf::from("report.docx")));
    assert_eq!(file_name_only(r#""C:\Users\me\report.docx""#), Some(PathBuf::from("report.docx")));
    assert_eq!(file_name_only("  "), None);
    assert_eq!(file_name_only("a|b"), None);
    assert_eq!(file_name_only("folder\\"), None);
}

#[test]
fn replacing_is_asked_only_when_the_dialog_is_to_ask_and_the_file_is_there() {
    let ask = default_options(true);
    assert!(must_confirm(ask, true));
    assert!(!must_confirm(ask, false));
    assert!(!must_confirm(ask & !FOS_OVERWRITEPROMPT.0, true), "the application asked not to be asked");
    assert!(!must_confirm(default_options(false), true));
    let text = overwrite_question(Path::new(r"C:\d\notes.txt"));
    assert!(text.starts_with("notes.txt already exists.") && text.ends_with("replace it?"));
}

#[test]
fn enumeration_ranges_stop_at_the_end() {
    assert_eq!(take_range(0, 3, 2), 0..2);
    assert_eq!(take_range(2, 3, 5), 2..3);
    assert_eq!(take_range(3, 3, 1), 3..3);
    assert_eq!(take_range(9, 3, 1), 3..3);
    assert_eq!(take_range(0, 3, u32::MAX), 0..3);
}

#[test]
fn attributes_of_several_items_are_combined() {
    assert_eq!(combine_attributes(1, &[0b110, 0b011]), Some(0b010));
    assert_eq!(combine_attributes(2, &[0b100, 0b001]), Some(0b101));
    assert_eq!(combine_attributes(3, &[0b110, 0b011]), Some(0b010));
    assert_eq!(combine_attributes(0, &[1]), None);
    assert_eq!(combine_attributes(1, &[]), None);
}

#[test]
fn the_dialog_keeps_what_the_application_sets() {
    com();
    let dialog: IFileOpenDialog = OpenDialog::new().into();
    assert!(LIVE.load(Ordering::SeqCst) >= 1);
    unsafe {
        // the system dialog's defaults
        assert_eq!(dialog.GetOptions().unwrap(), FOS_PATHMUSTEXIST | FOS_FILEMUSTEXIST | FOS_NOCHANGEDIR);
        dialog.SetOptions(FOS_ALLOWMULTISELECT | FOS_FILEMUSTEXIST).unwrap();
        assert_eq!(dialog.GetOptions().unwrap(), FOS_ALLOWMULTISELECT | FOS_FILEMUSTEXIST);
        assert_eq!(dialog.GetFileTypeIndex().unwrap(), 1);
        dialog.SetFileTypeIndex(0).unwrap();
        assert_eq!(dialog.GetFileTypeIndex().unwrap(), 1, "the index counts from one");
        dialog.SetFileTypeIndex(2).unwrap();
        assert_eq!(dialog.GetFileTypeIndex().unwrap(), 2);
        // it is also an IFileDialog and a modal window to whoever asks
        let as_file_dialog: IFileDialog = dialog.cast().unwrap();
        as_file_dialog.SetFileName(&HSTRING::from("draft.txt")).unwrap();
        let name = as_file_dialog.GetFileName().unwrap();
        assert_eq!(name.to_string().unwrap(), "draft.txt");
        CoTaskMemFree(Some(name.0.cast::<c_void>().cast_const()));
        // nothing is chosen before Show succeeded
        assert!(dialog.GetResults().is_err() && dialog.GetResult().is_err() && dialog.GetCurrentSelection().is_err());
        assert!(dialog.Advise(None::<&IFileDialogEvents>).is_ok());
    }
}

#[test]
fn file_types_are_taken_over_from_the_application() {
    com();
    let dialog: IFileOpenDialog = OpenDialog::new().into();
    let (n1, s1, n2, s2) = (HSTRING::from("Pictures"), HSTRING::from("*.png;*.jpg"), HSTRING::from("All files"), HSTRING::from("*.*"));
    let specs = [COMDLG_FILTERSPEC { pszName: PCWSTR(n1.as_ptr()), pszSpec: PCWSTR(s1.as_ptr()) }, COMDLG_FILTERSPEC { pszName: PCWSTR(n2.as_ptr()), pszSpec: PCWSTR(s2.as_ptr()) }];
    unsafe {
        dialog.SetFileTypes(&specs).unwrap();
        assert!(dialog.SetFileTypes(&[]).is_ok(), "an empty list is accepted by the system dialog");
        dialog.SetFileTypes(&specs).unwrap();
    }
}

#[test]
fn the_result_array_hands_out_real_shell_items() {
    com();
    let exe = std::env::current_exe().unwrap();
    let folder = std::env::temp_dir();
    let array = items_array(&[exe.clone(), folder.clone()]).unwrap();
    unsafe {
        assert_eq!(array.GetCount().unwrap(), 2);
        // Windows returns long names where the environment may hold 8.3 ones (RUNNER~1): compare the last part, not the whole path
        let last = |p: &Path| p.file_name().map(|n| n.to_string_lossy().to_lowercase());
        assert_eq!(last(&item_path(&array.GetItemAt(0).unwrap()).unwrap()), last(&exe));
        assert_eq!(last(&item_path(&array.GetItemAt(1).unwrap()).unwrap()), last(&folder));
        assert!(array.GetItemAt(2).is_err());
        // AND of "is a file system item" over both
        let both = array.GetAttributes(SIATTRIBFLAGS(1), SFGAO_FILESYSTEM).unwrap();
        assert_eq!(both.0 & SFGAO_FILESYSTEM.0, SFGAO_FILESYSTEM.0);
        assert!(array.BindToHandler::<_, IShellItem>(None::<&IBindCtx>, &GUID::zeroed()).is_err());

        // the wrapper reports S_FALSE as success: how many came back says what happened
        let walk = array.EnumItems().unwrap();
        let mut one: [Option<IShellItem>; 1] = [None];
        let mut got = 0u32;
        walk.Next(&mut one, Some(&mut got)).unwrap();
        assert_eq!((got, one[0].is_some()), (1, true));
        let mut two: [Option<IShellItem>; 2] = [None, None];
        walk.Next(&mut two, Some(&mut got)).unwrap();
        assert_eq!((got, two[0].is_some(), two[1].is_some()), (1, true, false), "one item was left of two asked for");
        walk.Next(&mut one, Some(&mut got)).unwrap();
        assert_eq!(got, 0, "the end");
        walk.Reset().unwrap();
        let copy = walk.Clone().unwrap();
        walk.Skip(5).unwrap();
        walk.Next(&mut one, Some(&mut got)).unwrap();
        assert_eq!(got, 0, "skipped past the end");
        copy.Next(&mut one, Some(&mut got)).unwrap();
        assert_eq!(got, 1, "a clone has its own position");
    }
    assert!(items_array(&[PathBuf::from(r"C:\wr-no-such-folder\nothing.bin")]).is_err());
}

#[test]
fn the_class_factory_makes_dialogs_and_refuses_aggregation() {
    com();
    let factory: IClassFactory = Factory { save: false }.into();
    let save_factory: IClassFactory = Factory { save: true }.into();
    unsafe {
        let dialog: IFileOpenDialog = factory.CreateInstance(None::<&IUnknown>).unwrap();
        assert!(dialog.GetOptions().is_ok());
        // the other factory makes the other dialog
        let saving: IFileSaveDialog = save_factory.CreateInstance(None::<&IUnknown>).unwrap();
        assert_eq!(saving.GetOptions().unwrap().0, default_options(true));
        assert!(save_factory.CreateInstance::<_, IFileOpenDialog>(None::<&IUnknown>).is_err(), "a save dialog is not an open dialog");
        let outer: IUnknown = IFileOpenDialog::from(OpenDialog::new()).cast().unwrap();
        let err = factory.CreateInstance::<_, IFileOpenDialog>(&outer).unwrap_err();
        assert_eq!(err.code(), CLASS_E_NOAGGREGATION);
        let before = LOCKS.load(Ordering::SeqCst);
        factory.LockServer(true).unwrap();
        assert!(LOCKS.load(Ordering::SeqCst) > before - 1);
        factory.LockServer(false).unwrap();
    }
}

#[test]
fn the_save_dialog_keeps_its_name_and_extension() {
    com();
    let dialog: IFileSaveDialog = SaveDialog::new().into();
    unsafe {
        dialog.SetFileName(&HSTRING::from("draft")).unwrap();
        dialog.SetDefaultExtension(&HSTRING::from("txt")).unwrap();
        let name = dialog.GetFileName().unwrap();
        assert_eq!(name.to_string().unwrap(), "draft");
        CoTaskMemFree(Some(name.0.cast::<c_void>().cast_const()));
        // saved properties are accepted and ignored; nothing is chosen before Show succeeded
        assert!(dialog.GetProperties().is_err());
        assert!(dialog.SetCollectedProperties(None::<&IPropertyDescriptionList>, true).is_ok());
        assert!(dialog.GetResult().is_err());
        // it is an IFileDialog and a modal window to whoever asks, and not an open dialog
        assert!(dialog.cast::<IFileDialog>().is_ok());
        assert!(dialog.cast::<IFileOpenDialog>().is_err());
    }
}
