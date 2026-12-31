use super::*;

fn host(os: &str) -> Host<'_> {
    Host {
        os,
        hostname: Some(" devbox\n"),
        distro: None,
        cwd: Some(Path::new("/work/project")),
    }
}

fn output(code: i32, stdout: &str) -> Result<CommandOutput, ProcessError> {
    Ok(CommandOutput {
        code,
        stdout: stdout.to_owned(),
        stderr: String::new(),
    })
}

async fn label(
    host: Host<'_>,
    machine_info: Option<&str>,
    kernel_release: Option<&str>,
    probe: Option<Result<CommandOutput, ProcessError>>,
) -> String {
    host.label(
        async |path| {
            assert_eq!(host.os, "linux");
            match path {
                MACHINE_INFO => machine_info,
                KERNEL_RELEASE => kernel_release,
                other => panic!("unexpected file: {other}"),
            }
            .map(str::to_owned)
            .ok_or_else(|| io::ErrorKind::NotFound.into())
        },
        async |program, args, timeout| {
            let (expected, expected_args): (&str, &[&str]) = match host.os {
                "macos" => (process::SCUTIL, &["--get", "ComputerName"]),
                "linux" => (process::HOSTNAMECTL, &["--pretty"]),
                other => panic!("unexpected probe on {other}"),
            };
            assert_eq!(program, Path::new(expected));
            assert_eq!(args, expected_args);
            assert_eq!(timeout, Duration::from_secs(5));
            probe.expect("unexpected command")
        },
    )
    .await
}

#[tokio::test]
async fn macos_uses_the_configured_computer_name() {
    let name = label(host("macos"), None, None, Some(output(0, " Studio Mac\n"))).await;
    assert_eq!(name, "Studio Mac");
}

#[tokio::test]
async fn linux_prefers_the_machine_info_name_even_on_wsl() {
    for value in ["' Build Box '", "\"Build Box\"", "Build Box"] {
        let info =
            format!("# PRETTY_HOSTNAME=old\r\nICON_NAME=computer\r\n  PRETTY_HOSTNAME={value}");
        let name = label(host("linux"), Some(&info), Some("microsoft"), None).await;
        assert_eq!(name, "Build Box");
    }
}

#[tokio::test]
async fn linux_queries_the_pretty_hostname_when_machine_info_has_none() {
    for info in [
        None,
        Some("ICON_NAME=computer"),
        Some("PRETTY_HOSTNAME=' '"),
    ] {
        let name = label(
            host("linux"),
            info,
            Some("microsoft"),
            Some(output(0, " Workstation\n")),
        )
        .await;
        assert_eq!(name, "Workstation");
    }
}

#[tokio::test]
async fn failed_or_empty_probes_fall_back_to_the_os_hostname() {
    for os in ["linux", "macos"] {
        for probe in [
            Err(ProcessError::NotInstalled),
            Err(ProcessError::Timeout(Duration::from_secs(5))),
            output(1, "ignore this stdout"),
            output(0, "  \n"),
        ] {
            let name = label(host(os), None, Some("6.12-generic"), Some(probe)).await;
            assert_eq!(name, "devbox");
        }
    }
}

#[tokio::test]
async fn only_a_wsl_kernel_qualifies_the_inherited_hostname() {
    for (distro, expected) in [
        (Some(" Ubuntu "), "devbox WSL (Ubuntu)"),
        (Some(" "), "devbox WSL"),
        (None, "devbox WSL"),
    ] {
        let host = Host {
            distro,
            ..host("linux")
        };
        let name = label(host, None, Some("6.6-MiCrOsOfT-WSL2"), Some(output(0, ""))).await;
        assert_eq!(name, expected);
    }
    let host = Host {
        distro: Some("Ubuntu"),
        ..host("linux")
    };
    assert_eq!(label(host, None, None, Some(output(0, ""))).await, "devbox");
}

#[tokio::test]
async fn other_platforms_use_the_os_hostname_directly() {
    assert_eq!(label(host("freebsd"), None, None, None).await, "devbox");
}

#[tokio::test]
async fn an_unavailable_hostname_falls_back_to_the_cwd_then_the_default_label() {
    for (hostname, cwd, expected) in [
        (None, Some(Path::new("/work/ Project ")), "Project"),
        (Some("\n"), Some(Path::new("/")), "s1code environment"),
        (None, None, "s1code environment"),
    ] {
        let host = Host {
            hostname,
            cwd,
            ..host("linux")
        };
        let name = label(host, None, Some("microsoft"), Some(output(0, ""))).await;
        assert_eq!(name, expected);
    }
}
