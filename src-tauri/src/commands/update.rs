use crate::update;

/// Checks the release-published manifest and compares it with this build.
#[tauri::command]
pub(crate) async fn check_for_update() -> Result<update::UpdateCheck, String> {
    update::check().await
}
