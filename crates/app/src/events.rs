//! Mensagens vindas do sistema (Java) e dos workers para a thread da UI.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

use crate::shared::SHARED;

#[derive(Debug, Clone)]
pub enum SysMsg {
    BookPicked { fd: i32, uri: String, name: String },
    Battery { level: i32, charging: bool },
}

/// Mensagens dos workers para a UI.
#[derive(Debug, Clone)]
pub enum UiMsg {
    PageReady { book: i64, page: u32 },
    Translated { book: i64, page: u32 },
    Progress,
    BookAdded { id: i64, existed: bool },
    Toast(String),
    AssetsReady,
}

static PENDING: Mutex<Vec<SysMsg>> = Mutex::new(Vec::new());
static UI_READY: AtomicBool = AtomicBool::new(false);

pub fn post(m: SysMsg) {
    if let SysMsg::Battery { level, charging } = &m {
        if let Some(s) = SHARED.get() {
            s.set_battery(*level, *charging);
        }
        crate::shared::set_initial_battery(*level, *charging);
    }
    if !UI_READY.load(Ordering::SeqCst) {
        PENDING.lock().unwrap().push(m);
        return;
    }
    let _ = slint::invoke_from_event_loop(move || crate::controller::on_sys(m));
}

/// Chamado pela UI quando o controlador está pronto: entrega o que ficou pendente.
pub fn ui_ready() {
    UI_READY.store(true, Ordering::SeqCst);
    let v: Vec<SysMsg> = std::mem::take(&mut *PENDING.lock().unwrap());
    for m in v {
        crate::controller::on_sys(m);
    }
}

pub fn to_ui(m: UiMsg) {
    let _ = slint::invoke_from_event_loop(move || crate::controller::on_msg(m));
}
