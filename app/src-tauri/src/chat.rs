//! Nur ein ausgewählter Kontakt darf seinen Verlauf in das App-Fenster laden.
//! Änderungen melden wir grundsätzlich ohne Nachrichtentexte.

use gametunnel_core::app::GameTunnel;
use gametunnel_core::chat::{Chat, ChatError, ChatView};
use iroh::EndpointId;
use tauri::{AppHandle, Emitter, State};
use tokio::sync::broadcast::error::RecvError;

use crate::commands::{CommandError, endpoint_id};
use crate::state::AppState;

impl From<ChatError> for CommandError {
    fn from(error: ChatError) -> Self {
        match error {
            ChatError::Invalid | ChatError::Unavailable | ChatError::PasswordLength => {
                Self::invalid(error.to_string())
            }
            _ => Self::failed(error.to_string()),
        }
    }
}

fn known(app: &GameTunnel, id: EndpointId) -> bool {
    let id = id.to_string();
    app.host.snapshot().friends.iter().any(|f| f.id == id)
        || app.friend.snapshot().hosts.iter().any(|h| h.id == id)
}

fn contact(state: &AppState, id: &str) -> Result<(Chat, EndpointId), CommandError> {
    let id = endpoint_id(id)?;
    let app = state.tunnel()?;
    if !known(app, id) {
        return Err(CommandError::invalid(
            "Dieser Kontakt ist nicht mehr gespeichert.",
        ));
    }
    Ok((app.chat.clone(), id))
}

/// Eine Person kann in beiden Reitern stehen. Der Verlauf gehört der ID.
pub async fn forget_if_removed(app: &GameTunnel, id: EndpointId) -> Result<(), CommandError> {
    if !known(app, id) {
        app.chat.forget(id).await?;
    }
    Ok(())
}

pub fn forward_changes(app: &AppHandle, chat: &Chat) {
    let mut events = chat.subscribe();
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        loop {
            match events.recv().await {
                Ok(event) => {
                    let _ = app.emit("chat-changed", event);
                }
                Err(RecvError::Lagged(_)) => continue,
                Err(RecvError::Closed) => break,
            }
        }
    });
}

#[tauri::command]
pub async fn chat_status(state: State<'_, AppState>, id: String) -> Result<ChatView, CommandError> {
    let (chat, id) = contact(&state, &id)?;
    Ok(chat.view(id).await?)
}

#[tauri::command]
pub async fn chat_protect(
    state: State<'_, AppState>,
    id: String,
    password: String,
) -> Result<ChatView, CommandError> {
    let (chat, id) = contact(&state, &id)?;
    Ok(chat.protect(id, password).await?)
}

#[tauri::command]
pub async fn chat_unlock(
    state: State<'_, AppState>,
    id: String,
    password: String,
) -> Result<ChatView, CommandError> {
    let (chat, id) = contact(&state, &id)?;
    Ok(chat.unlock(id, password).await?)
}

#[tauri::command]
pub async fn chat_lock(state: State<'_, AppState>, id: String) -> Result<ChatView, CommandError> {
    let (chat, id) = contact(&state, &id)?;
    Ok(chat.lock(id).await?)
}

#[tauri::command]
pub async fn chat_send(
    state: State<'_, AppState>,
    id: String,
    text: String,
) -> Result<ChatView, CommandError> {
    let (chat, id) = contact(&state, &id)?;
    Ok(chat.send(id, text).await?)
}

#[tauri::command]
pub async fn chat_delete(
    state: State<'_, AppState>,
    id: String,
    message_id: String,
) -> Result<ChatView, CommandError> {
    let (chat, id) = contact(&state, &id)?;
    Ok(chat.delete(id, &message_id).await?)
}

#[tauri::command]
pub async fn chat_clear(state: State<'_, AppState>, id: String) -> Result<ChatView, CommandError> {
    let (chat, id) = contact(&state, &id)?;
    Ok(chat.clear(id).await?)
}
