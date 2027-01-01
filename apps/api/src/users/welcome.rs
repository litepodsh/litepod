//! The welcome email a new Litepod Cloud account gets once its address is confirmed.
//! Cloud only: callers must check `state.is_cloud`; self-hosted installs never send it.

use axum::http::{HeaderMap, header};

/// The browser's first preferred language decides the copy; anything but Spanish gets English.
pub fn prefers_spanish(headers: &HeaderMap) -> bool {
    headers
        .get(header::ACCEPT_LANGUAGE)
        .and_then(|value| value.to_str().ok())
        .is_some_and(|value| value.trim_start().to_ascii_lowercase().starts_with("es"))
}

pub(crate) fn escape(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

fn render(name: &str, email: &str, spanish: bool) -> (&'static str, String, String) {
    let html = if spanish {
        include_str!("welcome_email.es.html")
    } else {
        include_str!("welcome_email.en.html")
    }
    .replace("{{name}}", &escape(name))
    .replace("{{email}}", &escape(email));
    let (subject, text) = if spanish {
        (
            "Bienvenido a Litepod",
            format!(
                "Hola {name}, tu cuenta está lista.\n\nSoy Sebastian, quien está detrás de Litepod, y quería darte la bienvenida personalmente.\n\n1. Crea un proyecto.\n2. Conecta un repositorio o elige una plantilla.\n3. Despliega. Litepod se encarga del resto.\n\nAbrir Litepod: https://app.litepod.sh\n\n¿Algo no funciona o tienes una idea? Responde a este correo con lo que sea: errores, dudas o sugerencias. Lo leo yo. También puedes abrir un issue en GitHub: https://github.com/litepodsh/litepod/issues\nDocumentación: https://docs.litepod.sh\n\n— Sebastian\n\nRecibes este correo porque creaste una cuenta en litepod.sh con {email}."
            ),
        )
    } else {
        (
            "Welcome to Litepod",
            format!(
                "Hi {name}, your account is ready.\n\nI'm Sebastian, the person behind Litepod, and I wanted to welcome you personally.\n\n1. Create a project.\n2. Connect a repository or pick a template.\n3. Deploy. Litepod takes care of the rest.\n\nOpen Litepod: https://app.litepod.sh\n\nSomething broken, or have an idea? Reply to this email with anything: bugs, questions or suggestions. I read every one. You can also open an issue on GitHub: https://github.com/litepodsh/litepod/issues\nDocs: https://docs.litepod.sh\n\n— Sebastian\n\nYou're getting this email because you created a litepod.sh account with {email}."
            ),
        )
    };
    (subject, html, text)
}

/// Sent in the background: a welcome that fails to go out must not fail the signup.
pub fn send(email: String, name: String, spanish: bool) {
    tokio::spawn(async move {
        let (subject, html, text) = render(&name, &email, spanish);
        if crate::users::email_verification::deliver(&email, subject, html, Some(text))
            .await
            .is_err()
        {
            tracing::warn!("could not send the welcome email");
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fills_and_escapes_the_name() {
        for spanish in [true, false] {
            let (_, html, text) = render("<b>Ana</b>", "ana@example.com", spanish);
            assert!(html.contains("&lt;b&gt;Ana&lt;/b&gt;"));
            assert!(!html.contains("<b>Ana"));
            assert!(html.contains("ana@example.com"));
            assert!(!html.contains("{{"));
            assert!(text.contains("github.com/litepodsh/litepod/issues"));
        }
    }

    #[test]
    fn picks_spanish_from_accept_language() {
        let mut headers = HeaderMap::new();
        assert!(!prefers_spanish(&headers));
        headers.insert(header::ACCEPT_LANGUAGE, "es-MX,es;q=0.9".parse().unwrap());
        assert!(prefers_spanish(&headers));
        headers.insert(header::ACCEPT_LANGUAGE, "en-US,es;q=0.9".parse().unwrap());
        assert!(!prefers_spanish(&headers));
    }
}
