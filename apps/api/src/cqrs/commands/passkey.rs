//! Passkeys for accounts that already use TOTP: as the second factor after a
//! password, or alone to sign in (a passkey login always verifies the user, PIN
//! or biometric, so it is two factors by itself).
//!
//! One can only be registered while TOTP is on, and every check refuses them
//! while TOTP is off, without deleting them.

use sha2::{Digest, Sha256};
use webauthn_rs::prelude::{
    CreationChallengeResponse, DiscoverableAuthentication, Passkey, PasskeyAuthentication,
    PasskeyRegistration, PublicKeyCredential, RegisterPublicKeyCredential,
    RequestChallengeResponse, Url, Uuid, Webauthn, WebauthnBuilder,
};

use crate::dtos::account::PasskeyDto;
use crate::dtos::response::AppError;
use crate::git::repositories::account as account_repo;
use crate::state::state::SharedState;
use crate::utils::totp;

/// How long a started registration waits for the browser.
const REGISTRATION_TTL_SECS: u64 = 300;
const MAX_NAME_CHARS: usize = 64;

fn registration_key(user_id: &str) -> String {
    format!("passkey:v1:registration:{user_id}")
}

fn unavailable() -> AppError {
    AppError::ValidationError("Passkeys are not available on this address".into())
}

fn rejected() -> AppError {
    AppError::ValidationError("The passkey could not be verified".into())
}

/// WebAuthn for the page the browser is on. Only an origin this install already
/// trusts is accepted, and its host is the relying party id, so a passkey works
/// on the address it was registered on. An IP address has no domain and
/// browsers refuse passkeys there, so it is refused here too.
async fn webauthn_for(state: &SharedState, origin: Option<&str>) -> Result<Webauthn, AppError> {
    let origin = origin.ok_or_else(unavailable)?;
    if !crate::security::middleware::csrf::origin_allowed(state, origin).await {
        return Err(unavailable());
    }
    let url = Url::parse(origin).map_err(|_| unavailable())?;
    let rp_id = url.domain().ok_or_else(unavailable)?.to_string();
    WebauthnBuilder::new(&rp_id, &url)
        .and_then(|builder| builder.rp_name("Litepod").build())
        .map_err(|_| unavailable())
}

/// WebAuthn's user handle is 16 bytes. Account ids are UUIDs; anything else is
/// hashed down so it stays stable per account.
fn user_handle(user_id: &str) -> Uuid {
    Uuid::parse_str(user_id).unwrap_or_else(|_| {
        Uuid::from_slice(&Sha256::digest(user_id.as_bytes())[..16]).expect("16 bytes")
    })
}

/// Stored passkeys with their row ids. Rows that no longer parse are skipped
/// rather than locking the account out of the ones that do.
async fn stored(state: &SharedState, user_id: &str) -> Result<Vec<(String, Passkey)>, AppError> {
    Ok(account_repo::list_passkeys(state, user_id)
        .await?
        .into_iter()
        .filter_map(|(id, _, credential, _, _)| {
            serde_json::from_str(&credential).ok().map(|key| (id, key))
        })
        .collect())
}

pub async fn list(state: &SharedState, user_id: &str) -> Result<Vec<PasskeyDto>, AppError> {
    Ok(account_repo::list_passkeys(state, user_id)
        .await?
        .into_iter()
        .map(|(id, name, _, created_at, last_used_at)| PasskeyDto {
            id,
            name,
            created_at,
            last_used_at,
        })
        .collect())
}

/// Begin adding a passkey. Takes a live TOTP code, never a recovery code: a
/// stolen session must not be able to mint itself a lasting second factor.
pub async fn start_registration(
    state: &SharedState,
    user_id: &str,
    email: &str,
    code: &str,
    origin: Option<&str>,
) -> Result<CreationChallengeResponse, AppError> {
    if !account_repo::is_totp_enabled(state, user_id).await? {
        return Err(AppError::TotpNotEnabled);
    }
    let secret = crate::cqrs::commands::account::totp_secret_for(state, user_id).await?;
    if !totp::verify_code_once(state, user_id, &secret, code).await {
        return Err(AppError::TotpInvalidCode);
    }
    let webauthn = webauthn_for(state, origin).await?;
    let exclude = stored(state, user_id)
        .await?
        .iter()
        .map(|(_, key)| key.cred_id().clone())
        .collect();
    let (challenge, registration) = webauthn
        .start_passkey_registration(user_handle(user_id), email, email, Some(exclude))
        .map_err(|_| unavailable())?;
    state
        .ephemeral
        .set_json(
            &registration_key(user_id),
            &registration,
            REGISTRATION_TTL_SECS,
        )
        .await
        .map_err(AppError::InternalError)?;
    Ok(challenge)
}

pub async fn finish_registration(
    state: &SharedState,
    user_id: &str,
    name: &str,
    credential: &RegisterPublicKeyCredential,
    origin: Option<&str>,
) -> Result<PasskeyDto, AppError> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > MAX_NAME_CHARS {
        return Err(AppError::ValidationError(format!(
            "Name must be 1 to {MAX_NAME_CHARS} characters"
        )));
    }
    if !account_repo::is_totp_enabled(state, user_id).await? {
        return Err(AppError::TotpNotEnabled);
    }
    // Taken, not read: a registration ceremony finishes at most once.
    let registration: PasskeyRegistration = state
        .ephemeral
        .take_json(&registration_key(user_id))
        .await
        .map_err(AppError::InternalError)?
        .ok_or_else(|| AppError::ValidationError("Passkey setup expired, start again".into()))?;
    let passkey = webauthn_for(state, origin)
        .await?
        .finish_passkey_registration(credential, &registration)
        .map_err(|_| rejected())?;

    let id = Uuid::now_v7().to_string();
    let json =
        serde_json::to_string(&passkey).map_err(|e| AppError::InternalError(e.to_string()))?;
    account_repo::insert_passkey(state, &id, user_id, name, &json).await?;
    let mut all = list(state, user_id).await?;
    all.retain(|key| key.id == id);
    all.pop()
        .ok_or_else(|| AppError::InternalError("Passkey was not stored".into()))
}

pub async fn delete(state: &SharedState, user_id: &str, id: &str) -> Result<(), AppError> {
    if account_repo::delete_passkey(state, id, user_id).await? {
        Ok(())
    } else {
        Err(AppError::ResourceNotFound)
    }
}

/// Whether a login may offer the passkey step: TOTP on and at least one key.
pub async fn usable(state: &SharedState, user_id: &str) -> Result<bool, AppError> {
    Ok(account_repo::is_totp_enabled(state, user_id).await?
        && !account_repo::list_passkeys(state, user_id)
            .await?
            .is_empty())
}

/// The browser's half of a passkey login, and the state to check its answer.
pub async fn start_login(
    state: &SharedState,
    user_id: &str,
    origin: Option<&str>,
) -> Result<(RequestChallengeResponse, PasskeyAuthentication), AppError> {
    if !account_repo::is_totp_enabled(state, user_id).await? {
        return Err(unavailable());
    }
    let keys: Vec<Passkey> = stored(state, user_id)
        .await?
        .into_iter()
        .map(|(_, key)| key)
        .collect();
    if keys.is_empty() {
        return Err(unavailable());
    }
    webauthn_for(state, origin)
        .await?
        .start_passkey_authentication(&keys)
        .map_err(|_| unavailable())
}

/// Check the browser's signed answer, and store the key's moved counter.
pub async fn verify_login(
    state: &SharedState,
    user_id: &str,
    authentication: &PasskeyAuthentication,
    credential: &PublicKeyCredential,
    origin: Option<&str>,
) -> Result<(), AppError> {
    // TOTP switched off after the challenge was issued: passkeys are dormant now.
    if !account_repo::is_totp_enabled(state, user_id).await? {
        return Err(rejected());
    }
    let result = webauthn_for(state, origin)
        .await?
        .finish_passkey_authentication(credential, authentication)
        .map_err(|_| rejected())?;
    // The key must still be on the account: one deleted mid-login no longer counts.
    let (id, mut key) = stored(state, user_id)
        .await?
        .into_iter()
        .find(|(_, key)| key.cred_id() == result.cred_id())
        .ok_or_else(rejected)?;
    key.update_credential(&result);
    let json = serde_json::to_string(&key).map_err(|e| AppError::InternalError(e.to_string()))?;
    account_repo::touch_passkey(state, &id, user_id, &json).await?;
    Ok(())
}

/// Start a sign-in with no email: the browser offers whichever passkey it holds
/// for this site, so nothing here reveals which accounts have one.
pub async fn start_signin(
    state: &SharedState,
    origin: Option<&str>,
) -> Result<(RequestChallengeResponse, DiscoverableAuthentication), AppError> {
    webauthn_for(state, origin)
        .await?
        .start_discoverable_authentication()
        .map_err(|_| unavailable())
}

/// Check a passkey sign-in and return the account it belongs to.
pub async fn verify_signin(
    state: &SharedState,
    authentication: DiscoverableAuthentication,
    credential: &PublicKeyCredential,
    origin: Option<&str>,
) -> Result<String, AppError> {
    let webauthn = webauthn_for(state, origin).await?;
    let (handle, cred_id) = webauthn
        .identify_discoverable_authentication(credential)
        .map_err(|_| rejected())?;
    // shortcut: scans every passkey row, fine for one install's users; index the
    // credential id in its own column if this table grows large.
    let (id, user_id, mut key) = account_repo::all_passkeys(state)
        .await?
        .into_iter()
        .filter_map(|(id, user_id, json)| {
            serde_json::from_str::<Passkey>(&json)
                .ok()
                .map(|key| (id, user_id, key))
        })
        .find(|(_, _, key)| key.cred_id().as_slice() == cred_id)
        .ok_or_else(rejected)?;
    // The handle the authenticator signed must be this key's own account.
    if user_handle(&user_id) != handle || !account_repo::is_totp_enabled(state, &user_id).await? {
        return Err(rejected());
    }
    let result = webauthn
        .finish_discoverable_authentication_v2(credential, authentication, &key)
        .map_err(|_| rejected())?;
    key.update_credential(&result);
    let json = serde_json::to_string(&key).map_err(|e| AppError::InternalError(e.to_string()))?;
    account_repo::touch_passkey(state, &id, &user_id, &json).await?;
    Ok(user_id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn user_handle_is_the_uuid_or_a_stable_hash() {
        let id = Uuid::now_v7();
        assert_eq!(user_handle(&id.to_string()), id);
        assert_eq!(user_handle("viewer"), user_handle("viewer"));
        assert_ne!(user_handle("viewer"), user_handle("admin"));
    }

    #[tokio::test]
    async fn passkeys_are_dormant_while_totp_is_off() {
        let (state, path) = crate::testing::test_state().await;
        account_repo::insert_passkey(&state, "pk-1", "viewer", "laptop", "{}")
            .await
            .unwrap();
        account_repo::set_totp_enabled(&state, "viewer", false)
            .await
            .unwrap();
        assert!(!usable(&state, "viewer").await.unwrap());
        assert!(
            start_login(&state, "viewer", Some("https://example.com"))
                .await
                .is_err()
        );
        // A sign-in with no email still needs an address this install trusts.
        assert!(start_signin(&state, None).await.is_err());
        assert!(
            start_signin(&state, Some("https://evil.example"))
                .await
                .is_err()
        );

        account_repo::set_totp_enabled(&state, "viewer", true)
            .await
            .unwrap();
        assert!(usable(&state, "viewer").await.unwrap());
        // Registration needs a live TOTP code on top of TOTP being on.
        assert!(
            start_registration(&state, "viewer", "v@example.com", "000000", None)
                .await
                .is_err()
        );
        crate::testing::cleanup_database(&path);
    }
}
