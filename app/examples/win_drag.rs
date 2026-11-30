//! Ajudante de teste (só Windows): arrasta um arquivo de verdade (OLE `DoDragDrop`) até a gaveta
//! da borda, movendo o mouse com `SendInput`. Usado por `scripts/e2e-gaveta-windows.py`.
//!
//! Uso: win_drag <arquivo> <cartao|fora|X,Y>
//! Saída (uma linha por marco): `SCREEN WxH`, `STAGE faixa|gaveta|alvo`, `DROPEFFECT <n>`.
//! Retorna 0 se o arraste terminou (qualquer efeito); o script decide se o efeito era o esperado.

#[cfg(not(windows))]
fn main() {
    eprintln!("win_drag só existe no Windows");
}

#[cfg(windows)]
fn main() {
    imp::run();
}

#[cfg(windows)]
mod imp {
    use std::os::windows::ffi::OsStrExt;
    use std::time::Duration;
    use windows::core::{implement, w, BOOL, HRESULT, PCWSTR};
    use windows::Win32::Foundation::{
        DRAGDROP_S_CANCEL, DRAGDROP_S_DROP, DRAGDROP_S_USEDEFAULTCURSORS, S_OK,
    };
    use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
    use windows::Win32::System::Com::{IDataObject, DVASPECT_CONTENT, FORMATETC, TYMED_HGLOBAL};
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::System::Ole::{
        DoDragDrop, IDropSource, IDropSource_Impl, OleInitialize, ReleaseStgMedium, CF_HDROP,
        DROPEFFECT, DROPEFFECT_COPY, DROPEFFECT_NONE,
    };
    use windows::Win32::System::SystemServices::{MK_LBUTTON, MODIFIERKEYS_FLAGS};
    use windows::Win32::UI::HiDpi::{
        SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
    };
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        SendInput, INPUT, INPUT_0, INPUT_MOUSE, MOUSEEVENTF_ABSOLUTE, MOUSEEVENTF_LEFTDOWN,
        MOUSEEVENTF_LEFTUP, MOUSEEVENTF_MOVE, MOUSEINPUT,
    };
    use windows::Win32::UI::Shell::Common::ITEMIDLIST;
    use windows::Win32::UI::Shell::{
        DragQueryFileW, ILFindLastID, SHCreateDataObject, SHParseDisplayName, HDROP,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DispatchMessageW, GetClassNameW, GetCursorPos,
        GetSystemMetrics, PeekMessageW, RegisterClassW, WindowFromPoint, MSG, PM_REMOVE,
        SM_CXSCREEN, SM_CYSCREEN, WNDCLASSW, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP, WS_VISIBLE,
    };

    /// Origem do arraste: solta quando o botão esquerdo sobe, cancela com Esc.
    #[implement(IDropSource)]
    struct Source;

    impl IDropSource_Impl for Source_Impl {
        fn QueryContinueDrag(&self, esc: BOOL, keys: MODIFIERKEYS_FLAGS) -> HRESULT {
            if keys.0 & MK_LBUTTON.0 == 0 {
                println!("QUERY botao solto (esc={})", esc.as_bool());
            }
            if esc.as_bool() {
                DRAGDROP_S_CANCEL
            } else if keys.0 & MK_LBUTTON.0 == 0 {
                DRAGDROP_S_DROP
            } else {
                S_OK
            }
        }
        fn GiveFeedback(&self, _: DROPEFFECT) -> HRESULT {
            DRAGDROP_S_USEDEFAULTCURSORS
        }
    }

    fn mouse(
        flags: windows::Win32::UI::Input::KeyboardAndMouse::MOUSE_EVENT_FLAGS,
        x: i32,
        y: i32,
    ) {
        let (w, h) = screen();
        let norm = |v: i32, max: i32| (v as i64 * 65535 / (max - 1).max(1) as i64) as i32;
        let input = INPUT {
            r#type: INPUT_MOUSE,
            Anonymous: INPUT_0 {
                mi: MOUSEINPUT {
                    dx: norm(x, w),
                    dy: norm(y, h),
                    dwFlags: flags,
                    ..Default::default()
                },
            },
        };
        // SAFETY: estrutura local válida; um único evento.
        unsafe { SendInput(&[input], size_of::<INPUT>() as i32) };
    }

    fn screen() -> (i32, i32) {
        // SAFETY: só leitura de métricas.
        unsafe { (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN)) }
    }

    fn move_to(x: i32, y: i32) {
        mouse(MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE, x, y);
    }

    /// Anda em passos curtos, como a mão: o gancho e o OLE precisam ver o caminho, não um salto.
    fn glide(from: (i32, i32), to: (i32, i32), steps: i32) {
        for i in 1..=steps {
            move_to(
                from.0 + (to.0 - from.0) * i / steps,
                from.1 + (to.1 - from.1) * i / steps,
            );
            std::thread::sleep(Duration::from_millis(15));
        }
    }

    unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
        // SAFETY: repassa a mensagem recebida tal como veio.
        unsafe { DefWindowProcW(hwnd, msg, wp, lp) }
    }

    /// Atende a fila de mensagens desta thread por `ms` milissegundos.
    fn pump(ms: u64) {
        let fim = std::time::Instant::now() + Duration::from_millis(ms);
        let mut msg = MSG::default();
        while std::time::Instant::now() < fim {
            // SAFETY: fila desta thread, mensagem local.
            unsafe {
                while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                    DispatchMessageW(&msg);
                }
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    fn stage(name: &str) {
        // SAFETY: consultas ao sistema com estruturas locais.
        let janela = unsafe {
            let mut pt = POINT::default();
            let _ = GetCursorPos(&mut pt);
            let mut cls = [0u16; 64];
            let n = GetClassNameW(WindowFromPoint(pt), &mut cls) as usize;
            format!(
                "cursor=({},{}) janela={}",
                pt.x,
                pt.y,
                String::from_utf16_lossy(&cls[..n])
            )
        };
        println!("STAGE {name} {janela}");
        // Tempo para o script tirar o print antes do próximo movimento.
        std::thread::sleep(Duration::from_millis(2500));
    }

    pub fn run() {
        let args: Vec<String> = std::env::args().skip(1).collect();
        let [file, target] = args.as_slice() else {
            eprintln!("uso: win_drag <arquivo> <cartao|fora|X,Y>");
            std::process::exit(2);
        };
        // Pixels reais, os mesmos que o gancho da gaveta enxerga.
        // SAFETY: chamada de processo, antes de qualquer janela.
        unsafe {
            let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        }
        let (w, h) = screen();
        println!("SCREEN {w}x{h}");
        // O painel tem 320 px e fica a 12 px da borda (escala 100%): o centro está em w - 172. O
        // primeiro (único) cartão fica centrado na vertical; "fora" cai num vazio do painel (um
        // quarto da altura), onde não há cartão.
        let drop = match target.as_str() {
            "cartao" => (w - 172, h / 2),
            "fora" => (w - 172, h / 4),
            xy => match xy
                .split_once(',')
                .and_then(|(a, b)| Some((a.parse().ok()?, b.parse().ok()?)))
            {
                Some(p) => p,
                None => {
                    eprintln!("alvo inválido: {xy}");
                    std::process::exit(2);
                }
            },
        };

        // SAFETY: COM/OLE iniciados nesta thread, que também roda o laço do arraste.
        let effect = unsafe {
            OleInitialize(None).expect("OleInitialize");
            // Como o Explorer: pasta pai + item relativo (com PIDL absoluto e pasta nula o objeto
            // do shell não oferece CF_HDROP).
            let path = std::path::Path::new(file);
            let parse = |p: &std::path::Path| -> *mut ITEMIDLIST {
                let w: Vec<u16> = p.as_os_str().encode_wide().chain([0]).collect();
                let mut pidl: *mut ITEMIDLIST = std::ptr::null_mut();
                SHParseDisplayName(PCWSTR(w.as_ptr()), None, &mut pidl, 0, None)
                    .expect("SHParseDisplayName");
                pidl
            };
            let parent = parse(path.parent().expect("arquivo sem pasta"));
            let full = parse(path);
            let child = ILFindLastID(full) as *const ITEMIDLIST;
            let data: IDataObject = SHCreateDataObject(
                Some(parent as *const ITEMIDLIST),
                Some(&[child]),
                None::<&IDataObject>,
            )
            .expect("SHCreateDataObject");
            // Diagnóstico: o que o próprio objeto de dados entrega como CF_HDROP.
            let fmt = FORMATETC {
                cfFormat: CF_HDROP.0,
                ptd: std::ptr::null_mut(),
                dwAspect: DVASPECT_CONTENT.0,
                lindex: -1,
                tymed: TYMED_HGLOBAL.0 as u32,
            };
            match data.GetData(&fmt) {
                Ok(mut m) => {
                    let n = DragQueryFileW(HDROP(m.u.hGlobal.0), u32::MAX, None);
                    println!("LOCAL CF_HDROP com {n} arquivos");
                    ReleaseStgMedium(&mut m);
                }
                Err(e) => {
                    // Teste mal montado, não bug da gaveta: aborta cedo.
                    println!("LOCAL CF_HDROP erro {e}");
                    std::process::exit(4);
                }
            }
            let source: IDropSource = Source.into();

            // Quem não terminar em 40 s trava o teste: sai com erro.
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_secs(40));
                eprintln!("tempo esgotado");
                mouse(MOUSEEVENTF_LEFTUP | MOUSEEVENTF_ABSOLUTE, w / 2, h / 2);
                std::process::exit(3);
            });

            // O clique que inicia o arraste precisa cair numa janela deste processo (como o Explorer
            // faz): em qualquer outra, ela captura o mouse e o DoDragDrop nunca assume o laço.
            let start = (w / 2, h / 2);
            let inst = GetModuleHandleW(None).expect("GetModuleHandleW");
            let class = w!("WinDragOrigem");
            RegisterClassW(&WNDCLASSW {
                lpfnWndProc: Some(wndproc),
                hInstance: inst.into(),
                lpszClassName: class,
                ..Default::default()
            });
            let _origem = CreateWindowExW(
                WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
                class,
                w!("origem do arraste"),
                WS_POPUP | WS_VISIBLE,
                start.0 - 60,
                start.1 - 60,
                120,
                120,
                None,
                None,
                Some(inst.into()),
                None,
            )
            .expect("CreateWindowExW");
            pump(400);
            move_to(start.0, start.1);
            pump(300);
            // Botão apertado antes do DoDragDrop; o resto do caminho vai em outra thread.
            mouse(
                MOUSEEVENTF_LEFTDOWN | MOUSEEVENTF_ABSOLUTE,
                start.0,
                start.1,
            );
            pump(300);
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(700));
                glide(start, (w - 60, h / 2), 40);
                glide((w - 60, h / 2), (w - 30, h / 2), 10);
                stage("faixa");
                glide((w - 30, h / 2), (w - 3, h / 2), 10);
                std::thread::sleep(Duration::from_millis(300));
                stage("gaveta");
                glide((w - 3, h / 2), drop, 30);
                stage("alvo");
                mouse(MOUSEEVENTF_LEFTUP | MOUSEEVENTF_ABSOLUTE, drop.0, drop.1);
            });
            let mut effect = DROPEFFECT_NONE;
            let hr = DoDragDrop(&data, &source, DROPEFFECT_COPY, &mut effect);
            println!("HRESULT {:#x}", hr.0);
            effect
        };
        println!("DROPEFFECT {}", effect.0);
    }
}
