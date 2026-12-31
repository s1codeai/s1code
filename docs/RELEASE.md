# Releasing

| Channel | Trigger | Version |
| :--- | :--- | :--- |
| Stable | Push a tag `vX.Y.Z` that equals the version in `Cargo.toml` and `app/nsh.json` | `X.Y.Z` |
| Nightly | `nightly.yml`, after CI passes on `main` and at most every three hours, or a manual run of `release.yml` | `X.Y.Z-nightly.YYYYMMDD.N` |
| Interface update | A manual run of `release-ota.yml` | TSX only, on top of an existing release |

- The message of a stable tag is the release notes, in the app and on GitHub: `git tag -a vX.Y.Z -F notes.md`, one title line, an empty line, then a list. The update manifest is signed, so they cannot be changed later. A tag without a message gets the list of pull requests.
- `main` always holds the next stable version. Raise it right after a stable release. A nightly that is not newer than the latest stable release fails.
- `release.yml` does not run the tests. It waits for CI on the same commit and stops if CI did not pass.
- GitHub often has no macOS machine and cancels the job after 15 minutes. `release-retry.yml` then runs only the unassigned jobs again, up to 12 times. A job that ran and failed needs a fix.
- A failed nightly is retried after the next CI run. The schedule only covers commits that nothing else picked up. The eight newest nightlies are kept.
- Releases never contain the Fake agent, the Web client or a development S1 Connect endpoint. Packaging checks this.

## What a release contains

| File | For |
| :--- | :--- |
| `s1code-macos-{arm64,x64}.dmg` | Signed and notarized installers |
| `s1code-windows-x64-setup.exe`, `s1code-<version>-windows-x86_64.zip` | Windows installer and update archive |
| `s1code-<version>-macos-{aarch64,x86_64}.tar.gz`, `*.patch` | App updates |
| `s1-daemon-{linux,macos}-{x64,arm64}.tar.gz` | Headless daemon, statically linked on Linux |
| `latest.json`, `latest.json.sig` | Update manifest |
| `SHA256SUMS`, `SHA256SUMS.sig` | Checksums over everything, signed with Ed25519 |

## Signing keys

| GitHub setting | Holds |
| :--- | :--- |
| Secret `S1_RELEASE_SIGNING_KEY`, variable `S1_RELEASE_PUBLIC_KEY` | Checksums. PKCS#8 PEM, and the public key as 64 hex characters |
| Secret `S1_UPDATER_SIGNING_KEY`, variable `S1_UPDATER_PUBLIC_KEY` | Update manifest |
| Secrets `S1_NSHPKG_SIGNING_KEY`, `S1_NSHPKG_CERT`, variable `S1_NSHPKG_ROOT_PUBLIC_KEY` | Interface updates. The root key must be set before the release that will receive them |
| Secrets `APPLE_DEVELOPER_ID_P12`, `APPLE_DEVELOPER_ID_P12_PASSWORD`, `APPLE_SIGNING_IDENTITY`, `APPLE_ID`, `APPLE_TEAM_ID`, `APPLE_APP_PASSWORD` | Developer ID signature and notarization. A missing one fails the release |
| Secrets `S1_WINDOWS_SIGNING_PFX`, `S1_WINDOWS_SIGNING_PASSWORD`, variable `S1_WINDOWS_REQUIRE_SIGNATURE` | Windows signature. Without them the installer is unsigned and the run warns |

- Installed copies trust the key they were built with. To rotate one, first ship a release that trusts the new key.
- The root key for interface updates stays offline. Create the keys with the `nsh` version in `NSH_VERSION`:

```sh
nsh keygen keys/update
nsh keygen keys/root
nsh keygen keys/release
nsh certify --root keys/root.secret --key keys/release.pub --apps dev.s1code.app -o keys/release.cert
```

## Interface updates

Run `release-ota.yml` from the branch with the TSX change. `base_tag` is the full release people have now, `version` is a new version and `build` is a number above both the base release and every interface update on it. Full releases use `GITHUB_RUN_NUMBER` as their build, so check that the next one will be higher.

The workflow refuses a change to Rust, the native extension, a lockfile or `NSH_VERSION`.

## Trying a release locally

Only when the developer asks.

```sh
./scripts/package-macos.sh --dmg
./scripts/package-macos.sh --dmg --notarize
```

`--notarize` uses the Developer ID in the keychain and the notary profile in `S1_NOTARY_PROFILE`. The result uses `~/.s1code`. `--with-fake` builds a separate demo app with its own data directory.
