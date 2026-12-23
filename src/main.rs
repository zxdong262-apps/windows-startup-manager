#![windows_subsystem = "windows"]
mod startup;
use startup::Item;
use std::ptr::{null, null_mut};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::Gdi::*,
    System::LibraryLoader::GetModuleHandleW,
    UI::{Controls::*, HiDpi::*, Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
};

const EVENT: u32 = WM_APP + 1;
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
unsafe fn title(h: HWND, s: &str) {
    SetWindowTextW(h, wide(s).as_ptr());
}
unsafe fn control(
    parent: HWND,
    id: usize,
    class: &str,
    text: &str,
    style: u32,
    font: HFONT,
) -> HWND {
    let h = CreateWindowExW(
        0,
        wide(class).as_ptr(),
        wide(text).as_ptr(),
        WS_CHILD | WS_VISIBLE | style,
        0,
        0,
        1,
        1,
        parent,
        id as _,
        GetModuleHandleW(null()),
        null(),
    );
    assert!(!h.is_null());
    SendMessageW(h, WM_SETFONT, font as usize, 1);
    h
}
unsafe extern "system" fn window(h: HWND, msg: u32, w: usize, l: isize) -> isize {
    match msg {
        WM_DESTROY => {
            PostQuitMessage(0);
            0
        }
        WM_GETMINMAXINFO => {
            let info = &mut *(l as *mut MINMAXINFO);
            let dpi = GetDpiForWindow(h) as i32;
            info.ptMinTrackSize = POINT {
                x: 720 * dpi / 96,
                y: 420 * dpi / 96,
            };
            0
        }
        WM_SIZE => {
            PostMessageW(h, EVENT, 10, 0);
            0
        }
        WM_COMMAND => {
            let id = w & 65535;
            if (id == 1 && w >> 16 == EN_CHANGE as usize) || ((id == 2 || id == 3) && w >> 16 == 0)
            {
                PostMessageW(h, EVENT, id, 0);
            }
            0
        }
        WM_NOTIFY if l != 0 => {
            let n = &*(l as *const NMHDR);
            if n.idFrom == 4 && n.code == LVN_ITEMCHANGED {
                PostMessageW(h, EVENT, 4, 0);
            }
            0
        }
        _ => DefWindowProcW(h, msg, w, l),
    }
}
struct App {
    h: HWND,
    search: HWND,
    list: HWND,
    action: HWND,
    status: HWND,
    details: HWND,
    items: Vec<Item>,
    visible: Vec<usize>,
    warnings: Vec<String>,
    dpi: i32,
}
impl App {
    fn px(&self, n: i32) -> i32 {
        n * self.dpi / 96
    }
    unsafe fn layout(&self) {
        let mut r = std::mem::zeroed::<RECT>();
        GetClientRect(self.h, &mut r);
        let w = r.right * 96 / self.dpi;
        let h = r.bottom * 96 / self.dpi;
        for (id, x, y, width, height) in [
            (6, 20, 16, w - 40, 26),
            (1, 20, 52, w - 278, 32),
            (2, w - 246, 51, 92, 34),
            (3, w - 144, 51, 124, 34),
            (4, 20, 98, w - 40, h - 218),
            (7, 20, h - 110, w - 40, 22),
            (5, 20, h - 86, w - 40, 48),
            (8, 20, h - 30, w - 40, 24),
        ] {
            MoveWindow(
                GetDlgItem(self.h, id),
                self.px(x),
                self.px(y),
                self.px(width),
                self.px(height),
                1,
            );
        }
        for (i, width) in [((w - 60) * 32 / 100).max(165), 82, 105, 112, 0]
            .into_iter()
            .enumerate()
        {
            let width = if i == 4 {
                w - 60 - ((w - 60) * 32 / 100).max(165) - 299
            } else {
                width
            };
            SendMessageW(self.list, LVM_SETCOLUMNWIDTH, i, self.px(width) as isize);
        }
    }
    unsafe fn selected(&self) -> Option<&Item> {
        let row = SendMessageW(
            self.list,
            LVM_GETNEXTITEM,
            usize::MAX,
            LVNI_SELECTED as isize,
        );
        self.visible.get(row as usize).map(|&i| &self.items[i])
    }
    unsafe fn selection(&self) {
        let item = self.selected();
        title(self.details, item.map_or("", |i| &i.command));
        let enabled = item.and_then(Item::enabled);
        title(
            self.action,
            match enabled {
                Some(true) => "禁用所选项",
                Some(false) => "启用所选项",
                None if item.is_some() => "状态未知（只读）",
                None if self.visible.is_empty() => "无匹配项",
                None => "请先选择一项",
            },
        );
        EnableWindow(self.action, enabled.is_some() as i32);
    }
    unsafe fn filter(&mut self) {
        let mut buf = vec![0; GetWindowTextLengthW(self.search) as usize + 1];
        let n = GetWindowTextW(self.search, buf.as_mut_ptr(), buf.len() as i32);
        let q = String::from_utf16_lossy(&buf[..n as usize])
            .trim()
            .to_lowercase();
        SendMessageW(self.list, WM_SETREDRAW, 0, 0);
        SendMessageW(self.list, LVM_DELETEALLITEMS, 0, 0);
        self.visible.clear();
        for (i, item) in self.items.iter().enumerate() {
            if !item.matches(&q) {
                continue;
            }
            let row = self.visible.len();
            self.visible.push(i);
            for (col, s) in [
                item.name.as_str(),
                item.label(),
                if item.system {
                    "所有用户"
                } else {
                    "当前用户"
                },
                if item.source == "StartupFolder" {
                    "启动文件夹"
                } else {
                    item.source
                },
                &item.command,
            ]
            .into_iter()
            .enumerate()
            {
                let mut text = wide(s);
                let cell = LVITEMW {
                    mask: LVIF_TEXT,
                    iItem: row as i32,
                    iSubItem: col as i32,
                    pszText: text.as_mut_ptr(),
                    ..std::mem::zeroed()
                };
                SendMessageW(
                    self.list,
                    if col == 0 {
                        LVM_INSERTITEMW
                    } else {
                        LVM_SETITEMTEXTW
                    },
                    row,
                    &cell as *const _ as isize,
                );
            }
        }
        if self.visible.len() == 1 {
            let selection = LVITEMW {
                stateMask: LVIS_SELECTED | LVIS_FOCUSED,
                state: LVIS_SELECTED | LVIS_FOCUSED,
                ..std::mem::zeroed()
            };
            SendMessageW(
                self.list,
                LVM_SETITEMSTATE,
                0,
                &selection as *const _ as isize,
            );
        }
        SendMessageW(self.list, WM_SETREDRAW, 1, 0);
        InvalidateRect(self.list, null(), 1);
        self.selection();
        let on = self
            .items
            .iter()
            .filter(|i| i.enabled() == Some(true))
            .count();
        let off = self
            .items
            .iter()
            .filter(|i| i.enabled() == Some(false))
            .count();
        title(
            self.status,
            &format!(
                "显示 {} / {} 项     已启用 {}     已禁用 {}     未知 {}    {}",
                self.visible.len(),
                self.items.len(),
                on,
                off,
                self.items.len() - on - off,
                self.warnings.join("  ")
            ),
        );
    }
    unsafe fn refresh(&mut self) {
        (self.items, self.warnings) = startup::scan();
        self.filter()
    }
    unsafe fn toggle(&mut self) {
        let Some(item) = self.selected() else { return };
        let Some(enabled) = item.enabled() else {
            return;
        };
        let verb = if enabled { "禁用" } else { "启用" };
        let msg = format!(
            "确定要{}「{}」吗？\n{}\n\n{}",
            verb,
            item.name,
            if item.system {
                "此操作影响所有用户，需要管理员权限。"
            } else {
                "仅影响当前用户。"
            },
            item.command
        );
        if MessageBoxW(
            self.h,
            wide(&msg).as_ptr(),
            wide("确认更改启动项").as_ptr(),
            MB_YESNO | MB_DEFBUTTON2 | MB_ICONQUESTION,
        ) == IDYES
        {
            if let Err(e) = item.toggle() {
                MessageBoxW(
                    self.h,
                    wide(&e.to_string()).as_ptr(),
                    wide("更改失败").as_ptr(),
                    MB_ICONERROR,
                );
            }
            self.refresh();
        }
    }
}
fn main() {
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_SYSTEM_AWARE);
        let dpi = GetDpiForSystem() as i32;
        InitCommonControlsEx(&INITCOMMONCONTROLSEX {
            dwSize: std::mem::size_of::<INITCOMMONCONTROLSEX>() as u32,
            dwICC: ICC_LISTVIEW_CLASSES,
        });
        let instance = GetModuleHandleW(null());
        let class = wide("RustStartupManager");
        let wc = WNDCLASSW {
            lpfnWndProc: Some(window),
            hInstance: instance,
            lpszClassName: class.as_ptr(),
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            hbrBackground: (COLOR_BTNFACE + 1) as _,
            ..std::mem::zeroed()
        };
        assert_ne!(RegisterClassW(&wc), 0);
        let h = CreateWindowExW(
            0,
            class.as_ptr(),
            wide("开机启动管理器  ·  Windows Startup Manager").as_ptr(),
            WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            1000 * dpi / 96,
            620 * dpi / 96,
            null_mut(),
            null_mut(),
            instance,
            null(),
        );
        assert!(!h.is_null());
        let font = CreateFontW(
            -15 * dpi / 96,
            0,
            0,
            0,
            400,
            0,
            0,
            0,
            1,
            0,
            0,
            5,
            0,
            wide("Microsoft YaHei UI").as_ptr(),
        );
        control(
            h,
            6,
            "STATIC",
            "登录启动项     /     搜索程序名称或路径",
            0,
            font,
        );
        let search = control(
            h,
            1,
            "EDIT",
            "",
            WS_TABSTOP | WS_BORDER | ES_AUTOHSCROLL as u32,
            font,
        );
        control(h, 2, "BUTTON", "刷新 (F5)", WS_TABSTOP, font);
        let action = control(h, 3, "BUTTON", "", WS_TABSTOP, font);
        let list = control(
            h,
            4,
            "SysListView32",
            "",
            WS_BORDER
                | WS_TABSTOP
                | LVS_REPORT
                | LVS_SINGLESEL
                | LVS_SHOWSELALWAYS
                | LVS_NOSORTHEADER,
            font,
        );
        SendMessageW(
            list,
            LVM_SETEXTENDEDLISTVIEWSTYLE,
            0,
            (LVS_EX_FULLROWSELECT | LVS_EX_DOUBLEBUFFER | LVS_EX_LABELTIP) as isize,
        );
        for (idx, s) in ["程序名称", "状态", "适用范围", "来源", "启动命令或文件"]
            .iter()
            .enumerate()
        {
            let mut text = wide(s);
            let col = LVCOLUMNW {
                mask: LVCF_TEXT | LVCF_WIDTH,
                cx: 120,
                pszText: text.as_mut_ptr(),
                ..std::mem::zeroed()
            };
            SendMessageW(list, LVM_INSERTCOLUMNW, idx, &col as *const _ as isize);
        }
        control(h, 7, "STATIC", "启动命令或文件路径（可复制）", 0, font);
        let details = control(
            h,
            5,
            "EDIT",
            "",
            WS_BORDER
                | WS_TABSTOP
                | WS_VSCROLL
                | (ES_READONLY | ES_MULTILINE | ES_AUTOVSCROLL) as u32,
            font,
        );
        let status = control(h, 8, "STATIC", "", 0, font);
        let mut app = App {
            h,
            search,
            list,
            action,
            status,
            details,
            items: vec![],
            visible: vec![],
            warnings: vec![],
            dpi,
        };
        app.layout();
        app.refresh();
        ShowWindow(h, SW_SHOW);
        SetFocus(search);
        let mut msg = std::mem::zeroed::<MSG>();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            if msg.message == EVENT && msg.hwnd == h {
                match msg.wParam {
                    1 => app.filter(),
                    2 => app.refresh(),
                    3 => app.toggle(),
                    4 => app.selection(),
                    10 => app.layout(),
                    _ => {}
                }
            } else if msg.message == WM_KEYDOWN && msg.wParam == VK_F5 as usize {
                app.refresh()
            } else if IsDialogMessageW(h, &msg) == 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        DeleteObject(font);
    }
}
