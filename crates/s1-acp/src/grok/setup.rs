use std::path::Path;
use std::process::Stdio;

use s1_protocol::onboarding::Interaction;
use s1_provider::LaunchCommand;
use s1_provider::setup::{AuthContext, SetupChild, command, sign_in_url};
use tokio::io::BufReader;
use url::{Host, Url};

#[cfg(unix)]
pub const INSTALL: &str = "curl -fsSL https://x.ai/cli/unified/install.sh | bash";
#[cfg(windows)]
pub const INSTALL: &str = "irm https://x.ai/cli/unified/install.ps1 | iex";
pub const METHODS: &[&str] = &["grok"];

const SIGN_IN_HOSTS: [&str; 3] = ["x.ai", "grok.com", "cursor.com"];

fn valid_link(value: &str) -> bool {
    let Ok(url) = Url::parse(value) else {
        return false;
    };
    let Some(Host::Domain(host)) = url.host() else {
        return false;
    };
    url.scheme() == "https"
        && url.username().is_empty()
        && url.password().is_none()
        && SIGN_IN_HOSTS.iter().any(|known| {
            host.strip_suffix(known)
                .is_some_and(|rest| rest.is_empty() || rest.ends_with('.'))
        })
}

fn interaction(link: &str) -> Interaction {
    let code = Url::parse(link).ok().and_then(|url| {
        url.query_pairs()
            .find(|(key, value)| key == "user_code" && !value.is_empty())
            .map(|(_, value)| value.into_owned())
    });
    match code {
        Some(user_code) => Interaction::DeviceCode {
            id: "deviceCode".into(),
            url: link.into(),
            user_code,
        },
        None => Interaction::Browser {
            id: "browser".into(),
            url: link.into(),
            accepts_callback: false,
        },
    }
}

pub async fn authenticate(launch: &LaunchCommand, cwd: &Path, cx: &mut AuthContext) -> Option<()> {
    let mut login = command(launch, cwd);
    login
        .args(["login", "--device-auth"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped());
    let mut child = SetupChild::spawn(&mut login).ok()?;
    let mut stdout = BufReader::new(child.0.stdout.take()?);
    let link = sign_in_url(&mut stdout, valid_link).await?;
    cx.waiting(interaction(&link), Some(link));
    let drain = async { tokio::io::copy(&mut stdout, &mut tokio::io::sink()).await };
    let (status, _) = tokio::join!(child.0.wait(), drain);
    if !status.ok()?.success() {
        return None;
    }
    cx.verifying();
    let status = super::probe::check(&crate::AcpProfile::grok(), launch.clone()).await;
    (status.authenticated == Some(true)).then_some(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recorded_sign_in_links_choose_the_interaction() {
        let legacy = "https://accounts.x.ai/oauth2/device?user_code=G2RN-ZHSQ";
        let unified =
            "https://cursor.com/api/auth/login?redirect_uri=%2FloginDeepControl&force_authkit=1";
        assert!(valid_link(legacy) && valid_link(unified));
        assert!(matches!(
            interaction(legacy),
            Interaction::DeviceCode { user_code, .. } if user_code == "G2RN-ZHSQ"
        ));
        assert!(matches!(
            interaction(unified),
            Interaction::Browser {
                accepts_callback: false,
                ..
            }
        ));
        for link in [
            "Waiting for authorization...",
            "http://accounts.x.ai/oauth2/device",
            "https://evilx.ai/device",
            "https://user@x.ai/device",
        ] {
            assert!(!valid_link(link), "{link}");
        }
    }
}
