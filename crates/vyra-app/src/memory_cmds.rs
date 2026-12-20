//! Hafıza, geçmiş ve makine özeti komutları (arayüzdeki ayarlar penceresi için).

use tauri::Emitter;

#[tauri::command]
pub(crate) fn history_list() -> Vec<vyra_core::history::Entry> {
    vyra_core::history::list()
}

#[tauri::command]
pub(crate) fn memory_get() -> vyra_core::memory::Memory {
    vyra_core::memory::Memory::load()
}

#[tauri::command]
pub(crate) fn memory_add(
    kind: String,
    key: String,
    value: String,
) -> Result<vyra_core::memory::Memory, String> {
    let mut m = vyra_core::memory::Memory::load();
    m.remember_fact(&kind, &key, &value)?;
    m.save()?;
    vyra_core::machine::invalidate_cache();
    Ok(m)
}

#[tauri::command]
pub(crate) fn memory_add_vocab(terms: String) -> Result<vyra_core::memory::Memory, String> {
    let mut m = vyra_core::memory::Memory::load();
    m.add_vocab_terms(&[&terms]);
    m.save()?;
    vyra_core::machine::invalidate_cache();
    Ok(m)
}

#[tauri::command]
pub(crate) fn memory_forget(query: String) -> Result<vyra_core::memory::Memory, String> {
    let mut m = vyra_core::memory::Memory::load();
    m.forget(&query);
    m.save()?;
    vyra_core::machine::invalidate_cache();
    Ok(m)
}

#[tauri::command]
pub(crate) fn memory_clear() -> Result<vyra_core::memory::Memory, String> {
    let m = vyra_core::memory::Memory::default();
    m.save()?;
    vyra_core::machine::invalidate_cache();
    Ok(m)
}

#[tauri::command]
pub(crate) fn machine_summary() -> String {
    vyra_core::machine::invalidate_cache();
    vyra_core::machine::prompt_summary()
}

#[tauri::command]
pub(crate) fn history_clear(app: tauri::AppHandle) -> Result<(), String> {
    vyra_core::history::clear().map_err(|e| e.to_string())?;
    let _ = app.emit("history-changed", ());
    Ok(())
}
