//! Email domains that may not open an account on Litepod Cloud.

use crate::dtos::response::AppError;

/// Test inboxes and other throwaway mail. Subdomains are blocked too.
const BLOCKED_DOMAINS: &[&str] = &["mailosaur.net"];

fn is_blocked(email: &str) -> bool {
    let Some((_, domain)) = email.trim().rsplit_once('@') else {
        return false;
    };
    let domain = domain.trim_end_matches('.').to_ascii_lowercase();
    BLOCKED_DOMAINS.iter().any(|blocked| {
        domain
            .strip_suffix(blocked)
            .is_some_and(|rest| rest.is_empty() || rest.ends_with('.'))
    })
}

/// Self-hosted installs decide for themselves who gets an account.
pub fn refuse_blocked(is_cloud: bool, email: &str) -> Result<(), AppError> {
    if is_cloud && is_blocked(email) {
        return Err(AppError::EmailNotAllowed);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blocks_the_domain_and_its_subdomains_only() {
        for email in [
            "a@mailosaur.net",
            "9itpaf@pnqsmtnz.mailosaur.net",
            " A@PNQSMTNZ.Mailosaur.NET. ",
        ] {
            assert!(refuse_blocked(true, email).is_err(), "{email}");
            assert!(refuse_blocked(false, email).is_ok(), "{email}");
        }
        for email in [
            "a@notmailosaur.net",
            "a@mailosaur.net.example.com",
            "mailosaur.net@example.com",
            "mailosaur.net",
        ] {
            assert!(refuse_blocked(true, email).is_ok(), "{email}");
        }
    }
}
