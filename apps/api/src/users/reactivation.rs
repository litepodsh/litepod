//! What a user disabled by a SysAdmin sees when signing in, and their request
//! to be let back in, which the Admin portal lists.

use crate::dtos::response::AppError;
use crate::git::repositories::user::{self, UserRow};
use crate::state::state::SharedState;
use crate::users::welcome::escape;
use crate::utils::security;

/// Time to write the request after signing in.
const TOKEN_TTL_SECS: u64 = 1_800;
pub const MAX_MESSAGE_CHARS: usize = 1_000;

fn token_key(digest: &str) -> String {
    format!("reactivation:v1:token:{digest}")
}

/// The refusal for a disabled account. Build it only once the caller has proven
/// the account is theirs: it confirms that the account exists.
///
/// The token lets them send one request without a session. There is none on
/// self-hosted, which has no Admin portal to show it in, nor while the store is
/// down: the user still learns why they cannot get in.
pub async fn refusal(state: &SharedState, row: &UserRow) -> AppError {
    let requested = user::reactivation_requested(state, &row.id)
        .await
        .unwrap_or(false);
    let mut request_token = None;
    if state.is_cloud && !requested {
        let token = security::generate_token();
        let key = token_key(&security::digest_token(&token));
        match state
            .ephemeral
            .set_json(&key, &row.id, TOKEN_TTL_SECS)
            .await
        {
            Ok(()) => request_token = Some(token),
            Err(error) => tracing::warn!(%error, "could not issue a reactivation token"),
        }
    }
    AppError::AccountDisabled {
        request_token,
        requested,
    }
}

pub async fn request(
    state: &SharedState,
    token: &str,
    message: Option<&str>,
) -> Result<(), AppError> {
    let message = message.map(str::trim).filter(|text| !text.is_empty());
    if message.is_some_and(|text| text.chars().count() > MAX_MESSAGE_CHARS) {
        return Err(AppError::ValidationError(format!(
            "Message must be at most {MAX_MESSAGE_CHARS} characters"
        )));
    }
    let user_id: String = state
        .ephemeral
        .take_json(&token_key(&security::digest_token(token)))
        .await
        .map_err(AppError::InternalError)?
        .ok_or_else(expired)?;
    save(state, &user_id, message).await?;
    tokio::spawn(notify_sysadmin(
        state.clone(),
        user_id,
        message.map(str::to_owned),
    ));
    Ok(())
}

/// Runs in the background: the request is already saved and listed in the
/// portal, so an email that fails to go out must not fail it.
async fn notify_sysadmin(state: SharedState, user_id: String, message: Option<String>) {
    let Some(row) = user::get_user_by_id(&state, &user_id).await else {
        return;
    };
    let to = match user::sysadmin_email(&state).await {
        Ok(Some(to)) => to,
        Ok(None) => return,
        Err(error) => {
            tracing::warn!(%error, "could not find who to email about a reactivation request");
            return;
        }
    };
    let base = crate::handler::settings::public_base_url(&state).await;
    let link = format!("{base}/admin/users/{user_id}");
    let (subject, html, text) = render(&row.name, &row.email, message.as_deref(), &link);
    if crate::users::email_verification::deliver(&to, &subject, html, Some(text))
        .await
        .is_err()
    {
        tracing::warn!("could not email the SysAdmin about a reactivation request");
    }
}

fn render(name: &str, email: &str, message: Option<&str>, link: &str) -> (String, String, String) {
    let message = message.unwrap_or("They did not leave a message.");
    let html = format!(
        "<p>{} ({}) asked to have their disabled account reactivated.</p>\
         <blockquote style=\"white-space:pre-wrap\">{}</blockquote>\
         <p><a href=\"{}\">Review the account</a></p>",
        escape(name),
        escape(email),
        escape(message),
        escape(link)
    );
    let text = format!(
        "{name} ({email}) asked to have their disabled account reactivated.\n\n{message}\n\nReview the account: {link}"
    );
    (format!("Reactivation request from {email}"), html, text)
}

async fn save(state: &SharedState, user_id: &str, message: Option<&str>) -> Result<(), AppError> {
    // Re-enabled, or already asked from another tab: signing in again shows which.
    if !user::request_reactivation(state, user_id, message).await? {
        return Err(expired());
    }
    let _ = crate::security::security_events::record_about(
        state,
        user_id,
        "user.reactivation_requested",
        None,
    )
    .await;
    Ok(())
}

/// Tells a user their account works again. Runs in the background: the account is
/// already enabled, so an email that fails to go out must not fail that.
pub async fn notify_enabled(state: SharedState, user_id: String) {
    let Some(row) = user::get_user_by_id(&state, &user_id).await else {
        return;
    };
    let base = crate::handler::settings::public_base_url(&state).await;
    let (html, text) = render_enabled(&row.name, &format!("{base}/login"));
    let subject = "Your Litepod account was reactivated";
    if crate::users::email_verification::deliver(&row.email, subject, html, Some(text))
        .await
        .is_err()
    {
        tracing::warn!("could not email a user about their reactivated account");
    }
}

fn render_enabled(name: &str, link: &str) -> (String, String) {
    let html = format!(
        "<p>Hi {},</p>\
         <p>Your Litepod account was reactivated. You can sign in again.</p>\
         <p><a href=\"{}\">Sign in to Litepod</a></p>",
        escape(name),
        escape(link)
    );
    let text = format!(
        "Hi {name},\n\nYour Litepod account was reactivated. You can sign in again.\n\nSign in to Litepod: {link}"
    );
    (html, text)
}

fn expired() -> AppError {
    AppError::ValidationError("This request is no longer valid. Sign in again.".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cqrs::commands::auth;
    use crate::cqrs::queries::user::list_users;
    use crate::testing::{cleanup_database, test_state_for};

    #[test]
    fn the_emails_escape_what_the_user_wrote() {
        let (_, html, text) = render(
            "<b>Ana</b>",
            "ana@example.com",
            Some("<a href=x>hi</a>"),
            "https://app.test/admin/users/1",
        );
        assert!(html.contains("&lt;b&gt;Ana&lt;/b&gt;"));
        assert!(html.contains("&lt;a href=x&gt;hi"));
        assert!(html.contains("href=\"https://app.test/admin/users/1\""));
        assert!(text.contains("https://app.test/admin/users/1"));

        let (html, text) = render_enabled("<b>Ana</b>", "https://app.test/login");
        assert!(html.contains("&lt;b&gt;Ana&lt;/b&gt;"));
        assert!(html.contains("href=\"https://app.test/login\""));
        assert!(text.contains("https://app.test/login"));
    }

    #[tokio::test]
    async fn the_email_goes_to_the_sysadmin() {
        let (state, path) = test_state_for(true).await;
        assert_eq!(user::sysadmin_email(&state).await.unwrap(), None);
        user::make_sysadmin(&state, "editor").await.unwrap();
        let editor = user::get_user_by_id(&state, "editor").await.unwrap();
        assert_eq!(
            user::sysadmin_email(&state).await.unwrap(),
            Some(editor.email)
        );
        cleanup_database(&path);
    }

    #[tokio::test]
    async fn only_the_right_password_reveals_that_the_account_is_disabled() {
        let (state, path) = test_state_for(true).await;
        let (registered, _) = auth::register(&state, "off@example.com", "pw", "off", None)
            .await
            .unwrap();
        let id = registered.user.user_id;
        user::set_disabled(&state, &id, true).await.unwrap();

        assert!(matches!(
            auth::login(&state, "off@example.com", "wrong", None).await,
            Err(AppError::InvalidCredentials)
        ));
        assert!(matches!(
            auth::login(&state, "off@example.com", "pw", None).await,
            Err(AppError::AccountDisabled {
                requested: false,
                ..
            })
        ));

        // Self-deactivated accounts keep the generic answer.
        sqlx::query("UPDATE users SET status_id = 2 WHERE id = ?1")
            .bind(&id)
            .execute(&state.db)
            .await
            .unwrap();
        assert!(matches!(
            auth::login(&state, "off@example.com", "pw", None).await,
            Err(AppError::InvalidCredentials)
        ));
        cleanup_database(&path);
    }

    #[tokio::test]
    async fn a_request_reaches_the_admin_list_once_and_clears_on_enable() {
        let (state, path) = test_state_for(true).await;
        let listed = || async {
            let users = list_users(&state).await.unwrap();
            let user = users.into_iter().find(|user| user.id == "viewer").unwrap();
            (user.reactivation_requested_at, user.reactivation_message)
        };

        // An active account has nothing to ask for.
        assert!(save(&state, "viewer", None).await.is_err());

        user::set_disabled(&state, "viewer", true).await.unwrap();
        save(&state, "viewer", Some("It was a mistake"))
            .await
            .unwrap();
        assert!(save(&state, "viewer", Some("again")).await.is_err());
        let (at, message) = listed().await;
        assert!(at.is_some());
        assert_eq!(message.as_deref(), Some("It was a mistake"));
        let row = user::get_user_by_id(&state, "viewer").await.unwrap();
        assert!(matches!(
            refusal(&state, &row).await,
            AppError::AccountDisabled {
                request_token: None,
                requested: true
            }
        ));

        user::set_disabled(&state, "viewer", false).await.unwrap();
        assert_eq!(listed().await, (None, None));
        cleanup_database(&path);
    }
}
