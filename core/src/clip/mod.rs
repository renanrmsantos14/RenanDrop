//! Área de transferência compartilhada: histórico local, quem recebe e o canal duradouro sobre a
//! sessão cifrada do RenanDrop. Abre à parte (`Engine::open_clip`): se falhar, o envio de arquivos segue.

pub mod devices;
pub mod engine;
pub mod legacy;
pub mod proto;
pub mod settings;
pub mod store;

pub use engine::{Clip, DeviceView, Status};
pub use legacy::Imported;
pub use proto::{Event, LocalCopy, Payload};
pub use settings::Settings;
pub use store::Item;

use std::sync::{Mutex, MutexGuard};

/// Trava recuperada mesmo se envenenada: nada aqui pode derrubar o app.
pub(crate) fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}
