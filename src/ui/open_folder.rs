//! "Open folder": the system's Explorer-style folder picker (its address bar also
//! takes a pasted path). Only if that dialog cannot be created does the small path
//! prompt below appear, with the old tree picker one button away.
use super::*;
use std::{ffi::c_void, path::Path};
use windows_sys::{
    Win32::{
        System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance},
        UI::Shell::SHCreateItemFromParsingName,
    },
    core::GUID,
};

const CLSID_FILE_OPEN_DIALOG: GUID = GUID::from_u128(0xdc1c5a9c_e88a_4dde_a5a1_60f82a20aef7);
const IID_IFILE_OPEN_DIALOG: GUID = GUID::from_u128(0xd57c7288_d4ad_4768_be02_9d969532d960);
const IID_ISHELL_ITEM: GUID = GUID::from_u128(0x43826d1e_e718_42ee_bc55_a1e261c37bfe);
/// FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM | FOS_PATHMUSTEXIST.
const FOLDER_OPTIONS: u32 = 0x20 | 0x40 | 0x800;
const SIGDN_FILESYSPATH: u32 = 0x8005_8000;
/// HRESULT_FROM_WIN32(ERROR_CANCELLED): the user closed the dialog.
const CANCELLED: i32 = 0x8007_04c7_u32 as i32;

/// Method `index` of a COM object's vtable (IUnknown is slots 0-2).
unsafe fn method(object: *mut c_void, index: usize) -> *const c_void {
    unsafe { *(*(object as *const *const *const c_void)).add(index) }
}

unsafe fn release(object: *mut c_void) {
    unsafe {
        let release: unsafe extern "system" fn(*mut c_void) -> u32 =
            std::mem::transmute(method(object, 2));
        release(object);
    }
}

/// The folder chosen in the system picker, opened at `start`: `Ok(None)` when the
/// user cancels, `Err` when the dialog could not be set up (the caller falls back).
unsafe fn pick_folder(owner: HWND, start: &Path) -> Result<Option<PathBuf>, ()> {
    unsafe {
        let mut dialog: *mut c_void = null_mut();
        if CoCreateInstance(
            &CLSID_FILE_OPEN_DIALOG,
            null_mut(),
            CLSCTX_INPROC_SERVER,
            &IID_IFILE_OPEN_DIALOG,
            &mut dialog,
        ) < 0
            || dialog.is_null()
        {
            return Err(());
        }
        type Hr = i32;
        let get_options: unsafe extern "system" fn(*mut c_void, *mut u32) -> Hr =
            std::mem::transmute(method(dialog, 10));
        let set_options: unsafe extern "system" fn(*mut c_void, u32) -> Hr =
            std::mem::transmute(method(dialog, 9));
        let set_folder: unsafe extern "system" fn(*mut c_void, *mut c_void) -> Hr =
            std::mem::transmute(method(dialog, 12));
        let set_title: unsafe extern "system" fn(*mut c_void, *const u16) -> Hr =
            std::mem::transmute(method(dialog, 17));
        let show: unsafe extern "system" fn(*mut c_void, HWND) -> Hr =
            std::mem::transmute(method(dialog, 3));
        let get_result: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> Hr =
            std::mem::transmute(method(dialog, 20));

        let mut options = 0u32;
        if get_options(dialog, &mut options) < 0
            || set_options(dialog, options | FOLDER_OPTIONS) < 0
        {
            release(dialog);
            return Err(());
        }
        set_title(dialog, w(tr("选择要浏览的文件夹")).as_ptr());
        if !start.as_os_str().is_empty() {
            let mut item: *mut c_void = null_mut();
            if SHCreateItemFromParsingName(
                w(&start.to_string_lossy()).as_ptr(),
                null_mut(),
                &IID_ISHELL_ITEM,
                &mut item,
            ) >= 0
                && !item.is_null()
            {
                set_folder(dialog, item);
                release(item);
            }
        }
        let shown = show(dialog, owner);
        if shown == CANCELLED {
            release(dialog);
            return Ok(None);
        }
        if shown < 0 {
            release(dialog);
            return Err(());
        }
        let mut item: *mut c_void = null_mut();
        if get_result(dialog, &mut item) < 0 || item.is_null() {
            release(dialog);
            return Err(());
        }
        let get_name: unsafe extern "system" fn(*mut c_void, u32, *mut *mut u16) -> Hr =
            std::mem::transmute(method(item, 5));
        let mut name: *mut u16 = null_mut();
        let found = get_name(item, SIGDN_FILESYSPATH, &mut name) >= 0 && !name.is_null();
        let path = found.then(|| {
            let mut len = 0;
            while *name.add(len) != 0 {
                len += 1;
            }
            PathBuf::from(OsString::from_wide(std::slice::from_raw_parts(name, len)))
        });
        if found {
            CoTaskMemFree(name.cast());
        }
        release(item);
        release(dialog);
        // A chosen item that is not a file-system folder (a library, "This PC") has no path.
        path.map(Some).ok_or(())
    }
}

const LABEL: i32 = 1301;
const EDIT: i32 = 1302;
const BROWSE: i32 = 1303;

struct Prompt {
    value: Option<PathBuf>,
    prefill: PathBuf,
    edit: HWND,
    font: HFONT,
    dpi: i32,
}

pub(super) unsafe fn show(owner: HWND, prefill: &Path) -> Option<PathBuf> {
    if let Ok(chosen) = pick_folder(owner, prefill) {
        return chosen;
    }
    let dpi = test_host::window_dpi(owner).max(96) as i32;
    let font = ui_font(dpi);
    let state = RefCell::new(Prompt {
        value: None,
        prefill: prefill.to_path_buf(),
        edit: null_mut(),
        font,
        dpi,
    });
    let template = EmptyDialog {
        template: DLGTEMPLATE {
            style: WS_POPUP | WS_CAPTION | WS_SYSMENU | DS_MODALFRAME as u32,
            dwExtendedStyle: WS_EX_DLGMODALFRAME,
            cdit: 0,
            x: 0,
            y: 0,
            cx: 300,
            cy: 110,
        },
        menu: 0,
        class: 0,
        title: 0,
    };
    let result = DialogBoxIndirectParamW(
        GetModuleHandleW(null()),
        &template.template,
        owner,
        Some(dialog_proc),
        &state as *const RefCell<Prompt> as isize,
    );
    let prompt = state.into_inner();
    DeleteObject(prompt.font);
    (result > 0).then_some(prompt.value).flatten()
}

/// The interface face at this DPI, for the prompt's own controls.
unsafe fn ui_font(dpi: i32) -> HFONT {
    let face = w(i18n::current().ui_font());
    CreateFontW(
        -scale(13, dpi),
        0,
        0,
        0,
        FW_NORMAL as i32,
        0,
        0,
        0,
        DEFAULT_CHARSET as u32,
        OUT_DEFAULT_PRECIS as u32,
        CLIP_DEFAULT_PRECIS as u32,
        CLEARTYPE_QUALITY as u32,
        DEFAULT_PITCH as u32,
        face.as_ptr(),
    )
}

/// Logical pixels at this DPI.
fn scale(value: i32, dpi: i32) -> i32 {
    ((i64::from(value) * i64::from(dpi) + 48) / 96) as i32
}

unsafe fn control(
    parent: HWND,
    class: &str,
    text: &str,
    style: u32,
    exstyle: u32,
    id: i32,
) -> HWND {
    CreateWindowExW(
        exstyle,
        w(class).as_ptr(),
        w(text).as_ptr(),
        style,
        0,
        0,
        0,
        0,
        parent,
        id as isize as HMENU,
        GetModuleHandleW(null()),
        null(),
    )
}

unsafe extern "system" fn dialog_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const RefCell<Prompt>;
    match msg {
        WM_INITDIALOG => {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, lp);
            let Ok(mut prompt) = (*(lp as *const RefCell<Prompt>)).try_borrow_mut() else {
                return 0;
            };
            let s = |value: i32| scale(value, prompt.dpi);
            let (width, height) = (s(560), s(196));
            let mut rect = RECT::default();
            GetWindowRect(GetParent(hwnd), &mut rect);
            let x = rect.left + ((rect.right - rect.left) - width) / 2;
            let y = rect.top + ((rect.bottom - rect.top) - height) / 3;
            SetWindowPos(
                hwnd,
                null_mut(),
                x.max(0),
                y.max(0),
                width,
                height,
                SWP_NOZORDER | SWP_NOACTIVATE,
            );
            SetWindowTextW(hwnd, w(tr("打开文件夹")).as_ptr());
            // Lay the controls out in the client area, below the title bar.
            let mut client = RECT::default();
            GetClientRect(hwnd, &mut client);
            let (width, height) = (client.right, client.bottom);
            let label = control(
                hwnd,
                "STATIC",
                tr("文件夹路径（可直接粘贴）"),
                WS_CHILD | WS_VISIBLE,
                0,
                LABEL,
            );
            let edit = control(
                hwnd,
                "EDIT",
                "",
                WS_CHILD | WS_VISIBLE | WS_TABSTOP | ES_AUTOHSCROLL as u32,
                WS_EX_CLIENTEDGE,
                EDIT,
            );
            let browse = control(
                hwnd,
                "BUTTON",
                tr("浏览(&B)…"),
                WS_CHILD | WS_VISIBLE | WS_TABSTOP | BS_PUSHBUTTON as u32,
                0,
                BROWSE,
            );
            let cancel = control(
                hwnd,
                "BUTTON",
                tr("取消"),
                WS_CHILD | WS_VISIBLE | WS_TABSTOP | BS_PUSHBUTTON as u32,
                0,
                IDCANCEL,
            );
            let open = control(
                hwnd,
                "BUTTON",
                tr("打开"),
                WS_CHILD | WS_VISIBLE | WS_TABSTOP | BS_DEFPUSHBUTTON as u32,
                0,
                IDOK,
            );
            for child in [label, edit, browse, cancel, open] {
                SendMessageW(child, WM_SETFONT, prompt.font as usize, 1);
            }
            let margin = s(18);
            MoveWindow(label, margin, s(14), width - 2 * margin, s(20), 1);
            MoveWindow(edit, margin, s(38), width - 2 * margin, s(28), 1);
            let button = s(92);
            let row = height - s(16) - s(30);
            MoveWindow(browse, margin, row, button, s(30), 1);
            MoveWindow(open, width - margin - button, row, button, s(30), 1);
            MoveWindow(
                cancel,
                width - margin - 2 * button - s(10),
                row,
                button,
                s(30),
                1,
            );
            if !prompt.prefill.as_os_str().is_empty() {
                let text: Vec<u16> = prompt
                    .prefill
                    .to_string_lossy()
                    .encode_utf16()
                    .chain(Some(0))
                    .collect();
                SetWindowTextW(edit, text.as_ptr());
            }
            prompt.edit = edit;
            SetFocus(edit);
            // Select the whole path so typing or pasting replaces it.
            SendMessageW(edit, 0x00b1, 0, -1); // EM_SETSEL
            drop(prompt);
            if system_uses_dark_theme() {
                let dark: i32 = 1;
                DwmSetWindowAttribute(
                    hwnd,
                    DWMWA_USE_IMMERSIVE_DARK_MODE as u32,
                    (&dark as *const i32).cast(),
                    size_of::<i32>() as u32,
                );
            }
            1
        }
        WM_COMMAND => {
            let id = wp & 0xffff;
            let Ok(mut prompt) = (*ptr).try_borrow_mut() else {
                return 0;
            };
            match id {
                value if value == IDOK as usize => {
                    let mut buffer = vec![0u16; 32768];
                    let len = GetWindowTextW(prompt.edit, buffer.as_mut_ptr(), buffer.len() as i32)
                        .max(0) as usize;
                    let text = String::from_utf16_lossy(&buffer[..len.min(buffer.len())]);
                    let text = text.trim().trim_matches('"').trim();
                    if text.is_empty() {
                        return 0;
                    }
                    let path = PathBuf::from(text);
                    if !path.exists() {
                        MessageBoxW(
                            hwnd,
                            w(tr("找不到这个文件夹")).as_ptr(),
                            w(tr("打开文件夹")).as_ptr(),
                            MB_OK | MB_ICONWARNING,
                        );
                        SetFocus(prompt.edit);
                        return 0;
                    }
                    prompt.value = Some(path);
                    EndDialog(hwnd, IDOK as isize);
                }
                value if value == BROWSE as usize => {
                    if let Some(folder) = browse(hwnd) {
                        let text: Vec<u16> = folder
                            .to_string_lossy()
                            .encode_utf16()
                            .chain(Some(0))
                            .collect();
                        SetWindowTextW(prompt.edit, text.as_ptr());
                    }
                }
                value if value == IDCANCEL as usize => {
                    EndDialog(hwnd, IDCANCEL as isize);
                }
                _ => return 0,
            }
            1
        }
        WM_CLOSE => {
            EndDialog(hwnd, IDCANCEL as isize);
            1
        }
        _ => 0,
    }
}

/// The system folder picker, for anyone who would rather click through it.
unsafe fn browse(owner: HWND) -> Option<PathBuf> {
    let mut display = [0u16; 260];
    let mut title = w(tr("选择要浏览的文件夹"));
    let mut info: BROWSEINFOW = zeroed();
    info.hwndOwner = owner;
    info.pszDisplayName = display.as_mut_ptr();
    info.lpszTitle = title.as_mut_ptr();
    info.ulFlags = BIF_RETURNONLYFSDIRS | BIF_NEWDIALOGSTYLE | BIF_EDITBOX;
    let item = SHBrowseForFolderW(&info);
    if item.is_null() {
        return None;
    }
    let mut path = [0u16; 32768];
    let found = SHGetPathFromIDListW(item, path.as_mut_ptr()) != 0;
    CoTaskMemFree(item.cast());
    if !found {
        return None;
    }
    let len = path.iter().position(|&c| c == 0).unwrap_or(0);
    (len > 0).then(|| PathBuf::from(OsString::from_wide(&path[..len])))
}

/// Dialog templates require DWORD alignment and three trailing empty UTF-16 fields.
#[repr(C, align(4))]
struct EmptyDialog {
    template: DLGTEMPLATE,
    menu: u16,
    class: u16,
    title: u16,
}
